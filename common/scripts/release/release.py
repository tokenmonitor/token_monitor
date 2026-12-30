#!/usr/bin/env python3
"""One-step TokenMon release: the macOS installer, the Windows MSI and the
Linux tarballs/packages on GitHub, then a check that the website's download
buttons resolve them.

    python3 -I common/scripts/release/release.py preflight [--version X.Y.Z]
    python3 -I common/scripts/release/release.py tag
    python3 -I common/scripts/release/release.py wait
    python3 -I common/scripts/release/release.py publish
    python3 -I common/scripts/release/release.py verify
    python3 -I common/scripts/release/release.py bump --version X.Y.Z
    python3 -I common/scripts/release/release.py all [--version X.Y.Z]   # bump (if new), then the rest

`all --version 1.15.0` on a tree still at 1.14.0 bumps every version file,
runs the gate, commits, pushes and waits for CI before tagging.

The version is [workspace.package] version in the root Cargo.toml, shared by the
macOS, Windows and Linux apps. Needs `git` and an
authenticated `gh` that can push tags here and run workflows on the website
repo. Standard library only. Exit 0 on success, 1 on a failed check.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
import tomllib
from pathlib import Path

REPO = "tokenmonitor/token_monitor"
SITE = "tokenmonitor/token_monitor_website"
ROOT = Path(__file__).resolve().parents[3]


class ReleaseError(Exception):
    """A release step cannot continue."""


LINUX_WORKFLOW = ".github/workflows/linux-release.yml"


def linux_enabled(root: Path = ROOT) -> bool:
    """True once the Linux release workflow exists; until then no linux-v tag is
    pushed, waited for or published (a tag with no workflow builds nothing)."""
    return (root / LINUX_WORKFLOW).is_file()


def tags(version: str, linux: bool | None = None) -> tuple[str, ...]:
    """(macOS tag, Windows tag[, Linux tag]) for a version. The Linux tag is
    included when `linux` is true (default: when its workflow exists)."""
    base = (f"v{version}", f"windows-v{version}")
    if linux is None:
        linux = linux_enabled()
    return base + (f"linux-v{version}",) if linux else base


def linux_assets(version: str) -> list[str]:
    """Files the Linux release carries: a tarball, .deb and .rpm per CPU, and
    SHA256SUMS. install.sh --update reads the tarball and SHA256SUMS by name."""
    return [
        f"tokenmon-linux-{version}-x86_64.tar.gz",
        f"tokenmon-linux-{version}-aarch64.tar.gz",
        f"tokenmon_{version}_amd64.deb",
        f"tokenmon_{version}_arm64.deb",
        f"tokenmon-{version}-1.x86_64.rpm",
        f"tokenmon-{version}-1.aarch64.rpm",
        "SHA256SUMS",
    ]


def expected_assets(version: str, linux: bool | None = None) -> dict[str, list[str]]:
    """Files each tag's release must carry. The zip is what the macOS in-app
    updater reads."""
    all_tags = tags(version, linux)
    out = {
        all_tags[0]: [
            f"TokenMon-{version}.pkg",
            f"TokenMon-{version}.zip",
        ],
        all_tags[1]: [f"tokenmon-windows-{version}-x64.msi"],
    }
    if len(all_tags) > 2:
        out[all_tags[2]] = linux_assets(version)
    return out


def missing_assets(version: str, releases: dict[str, set[str]], linux: bool | None = None) -> list[str]:
    """`tag/file` for every expected file not on its release (a missing release lists all)."""
    out = []
    for tag, files in expected_assets(version, linux).items():
        have = releases.get(tag, set())
        out += [f"{tag}/{f}" for f in files if f not in have]
    return out


def workspace_version(root: Path = ROOT) -> str:
    data = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    return data["workspace"]["package"]["version"]


def sh(*cmd: str, check: bool = True) -> str:
    p = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if check and p.returncode != 0:
        raise ReleaseError(f"{' '.join(cmd)} failed: {(p.stderr or p.stdout).strip()}")
    return p.stdout.strip()


def gh_json(*args: str):
    return json.loads(sh("gh", *args) or "null")


def release_assets(tag: str) -> set[str] | None:
    """Asset names of a release (draft included), or None when it does not exist."""
    p = subprocess.run(
        ["gh", "release", "view", tag, "-R", REPO, "--json", "assets", "-q", ".assets[].name"],
        capture_output=True, text=True,
    )
    return set(p.stdout.split()) if p.returncode == 0 else None


def runs_for(sha: str) -> list[dict]:
    return gh_json(
        "run", "list", "-R", REPO, "--commit", sha, "--limit", "30",
        "--json", "workflowName,status,conclusion,databaseId,headBranch,event",
    ) or []


SEMVER = re.compile(r"^\d+\.\d+\.\d+$")


def newer(version: str, current: str) -> bool:
    """True when `version` is a strictly higher X.Y.Z than `current`."""
    if not SEMVER.match(version):
        raise ReleaseError(f"{version!r} is not X.Y.Z")
    return tuple(map(int, version.split("."))) > tuple(map(int, current.split(".")))


def bump_text(kind: str, text: str, current: str, version: str) -> str:
    """Return `text` with the app version changed; raise if the expected line is absent.

    kind: "cargo" ([workspace.package] version).
    """
    patterns = {
        "cargo": (rf'^version = "{re.escape(current)}"', f'version = "{version}"'),
    }
    pattern, repl = patterns[kind]
    new, n = re.subn(pattern, repl, text, flags=re.MULTILINE)
    if n == 0:
        raise ReleaseError(f"no version {current} found for {kind}")
    return new


VERSION_FILES = [
    ("cargo", "Cargo.toml"),
    ("cargo", "linux/crates/tokenmon-signin/Cargo.toml"),
    ("cargo", "linux/crates/tokenmon-signin/webkit40/Cargo.toml"),
]


def wait_for_ci(sha: str, timeout: int = 3600) -> None:
    """Block until CI and Translations (and Windows CI and Linux CI, if they ran) on `sha` are green."""
    deadline = time.time() + timeout
    while True:
        runs = [r for r in runs_for(sha) if r["event"] == "push"]
        names = {r["workflowName"]: r for r in runs}
        wanted = [names[n] for n in ("CI", "Translations", "Windows CI", "Linux CI") if n in names]
        if all(n in names for n in ("CI", "Translations")) and all(r["status"] == "completed" for r in wanted):
            bad = [r["workflowName"] for r in wanted if r["conclusion"] != "success"]
            if bad:
                raise ReleaseError(f"CI failed on {sha[:8]}: {', '.join(bad)}")
            print(f"CI green on {sha[:8]}")
            return
        if time.time() > deadline:
            raise ReleaseError(f"timed out waiting for CI on {sha[:8]}")
        time.sleep(30)


def bump(version: str) -> None:
    """Change every version file to `version`, run the gate, commit, push, wait for CI."""
    current = workspace_version()
    if not newer(version, current):
        raise ReleaseError(f"{version} is not newer than {current}")
    if sh("git", "branch", "--show-current") != "master" or sh("git", "status", "--porcelain"):
        raise ReleaseError("bump needs a clean tree on master")
    sh("git", "fetch", "-q", "origin")
    sh("git", "rebase", "-q", "origin/master")
    for kind, rel in VERSION_FILES:
        path = ROOT / rel
        path.write_text(bump_text(kind, path.read_text(encoding="utf-8"), current, version), encoding="utf-8")
    # Each helper has a separate lockfile referencing the shared protocol crate.
    for manifest in [rel for _, rel in VERSION_FILES] + ["common/fuzz/Cargo.toml"]:
        sh("cargo", "update", "--workspace", "--offline", "--manifest-path", manifest)
    sh("make", "-C", "common", "clippy")
    sh(sys.executable, "-I", "common/scripts/i18n/check.py", "--complete")
    sh("git", "add", "-A")
    sh("git", "commit", "-q", "-m",
       f"chore(release): bump every app to {version}\n\n"
       "The macOS, Windows and Linux apps share one version.")
    sh("git", "push", "origin", "HEAD:master")
    print(f"bumped {current} -> {version} and pushed")
    wait_for_ci(sh("git", "rev-parse", "HEAD"))


def preflight(version: str | None) -> str:
    """Refuse to release unless the tree, versions, tags and CI are all in order."""
    wanted = workspace_version()
    if version and version != wanted:
        raise ReleaseError(f"asked for {version} but Cargo.toml says {wanted}; bump first")
    version = wanted
    problems = []
    if sh("git", "branch", "--show-current") != "master":
        problems.append("not on master")
    if sh("git", "status", "--porcelain"):
        problems.append("working tree not clean")
    sh("git", "fetch", "-q", "origin")
    head = sh("git", "rev-parse", "HEAD")
    if head != sh("git", "rev-parse", "origin/master"):
        problems.append("HEAD is not origin/master (pull or push first)")
    for tag in tags(version):
        if sh("git", "ls-remote", "--tags", "origin", tag):
            problems.append(f"tag {tag} already exists on origin")
    by_name = {r["workflowName"]: r for r in runs_for(head) if r["event"] == "push"}
    # "Windows CI" and "Linux CI" are path-filtered, so they may not exist on HEAD; when they do they must pass.
    for name, required in (("CI", True), ("Translations", True), ("Windows CI", False), ("Linux CI", False)):
        r = by_name.get(name)
        if r is None:
            if required:
                problems.append(f"no '{name}' run on HEAD yet")
        elif r["status"] != "completed" or r["conclusion"] != "success":
            problems.append(f"'{name}' on HEAD is {r['status']}/{r['conclusion'] or '-'}")
    if problems:
        raise ReleaseError("preflight failed:\n  - " + "\n  - ".join(problems))
    print(f"preflight ok: releasing {version} from {head[:8]}")
    return version


def push_tags(version: str) -> None:
    for tag in tags(version):
        sh("git", "tag", tag)
        sh("git", "push", "origin", tag)
        print(f"pushed {tag}")


def wait_for_builds(version: str, timeout: int = 7200) -> None:
    """Block until the Release, Windows release and Linux release runs for the tags finish; fail on any failure."""
    deadline = time.time() + timeout
    all_tags = tags(version)
    pending = {"Release": all_tags[0], "Windows release": all_tags[1]}
    if len(all_tags) > 2:
        pending["Linux release"] = all_tags[2]
    while pending:
        if time.time() > deadline:
            raise ReleaseError(f"timed out waiting for {sorted(pending)}")
        for workflow, tag in list(pending.items()):
            runs = gh_json(
                "run", "list", "-R", REPO, "--workflow", workflow, "--branch", tag,
                "--limit", "1", "--json", "status,conclusion,url",
            )
            if not runs or runs[0]["status"] != "completed":
                continue
            if runs[0]["conclusion"] != "success":
                raise ReleaseError(f"{workflow} for {tag} ended {runs[0]['conclusion']}: {runs[0]['url']}")
            print(f"{workflow} for {tag}: success")
            del pending[workflow]
        if pending:
            time.sleep(60)


def publish_drafts(version: str) -> None:
    """Publish the Windows (and Linux) drafts without making them 'latest'.

    The macOS in-app updater reads releases/latest for TokenMon-*.zip; if the
    Windows or Linux release became latest the Mac update check would find no file.
    """
    all_tags = tags(version)
    mac = all_tags[0]
    for tag in all_tags[1:]:
        sh("gh", "release", "edit", tag, "-R", REPO, "--draft=false", "--latest=false")
    sh("gh", "release", "edit", mac, "-R", REPO, "--latest")
    print(f"published {', '.join(all_tags[1:])} (not latest); {mac} is latest")


def verify(version: str) -> None:
    """Check every expected asset is on its release, then run the website's live check."""
    releases = {t: release_assets(t) or set() for t in expected_assets(version)}
    gone = missing_assets(version, releases)
    if gone:
        raise ReleaseError("missing release files:\n  - " + "\n  - ".join(gone))
    for tag in tags(version):
        draft = sh("gh", "release", "view", tag, "-R", REPO, "--json", "isDraft", "-q", ".isDraft")
        if draft == "true":
            raise ReleaseError(f"{tag} is still a draft")
    print("all release files are on GitHub")
    sh("gh", "workflow", "run", "release-check.yml", "-R", SITE, "-f", f"version={version}")
    time.sleep(10)
    run = gh_json("run", "list", "-R", SITE, "--workflow", "release-check.yml", "--limit", "1",
                  "--json", "databaseId")[0]["databaseId"]
    sh("gh", "run", "watch", str(run), "-R", SITE, "--exit-status")
    print(f"website check passed for {version}: https://tokenmon.xyz/download.html?platform=mac")


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("step", choices=["bump", "preflight", "tag", "wait", "publish", "verify", "all"])
    p.add_argument("--version")
    args = p.parse_args(argv)
    # A release log in a file must show each line as it is printed.
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(line_buffering=True)
    try:
        version = workspace_version() if args.step not in ("preflight", "all") else None
        if args.step == "bump":
            if not args.version:
                raise ReleaseError("bump needs --version X.Y.Z")
            bump(args.version)
            return 0
        if args.step == "all" and args.version and args.version != workspace_version():
            bump(args.version)
        if args.step in ("preflight", "all"):
            version = preflight(args.version)
        if args.step in ("tag", "all"):
            push_tags(version)
        if args.step in ("wait", "all"):
            wait_for_builds(version)
        if args.step in ("publish", "all"):
            publish_drafts(version)
        if args.step in ("verify", "all"):
            verify(version)
    except ReleaseError as e:
        print(f"release: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
