#!/usr/bin/env python3
"""One-step TokenMon release: Swift + Rust macOS installers and the Windows MSI on
GitHub, then a check that the website's download buttons resolve them.

    python3 -I common/scripts/release/release.py preflight [--version X.Y.Z]
    python3 -I common/scripts/release/release.py tag
    python3 -I common/scripts/release/release.py wait
    python3 -I common/scripts/release/release.py publish
    python3 -I common/scripts/release/release.py verify
    python3 -I common/scripts/release/release.py all [--version X.Y.Z]   # the five, in order

The version is [workspace.package] version in the root Cargo.toml (kept equal to
the Swift MARKETING_VERSION by check_versions.py). Needs `git` and an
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


def tags(version: str) -> tuple[str, str]:
    """(macOS tag, Windows tag) for a version."""
    return f"v{version}", f"windows-v{version}"


def expected_assets(version: str) -> dict[str, list[str]]:
    """Files each tag's release must carry. The Swift zip is what the in-app updater reads."""
    mac, win = tags(version)
    return {
        mac: [
            f"TokenMon-{version}.pkg",
            f"TokenMon-{version}.zip",
            f"TokenMon-RustBeta-{version}.pkg",
        ],
        win: [f"tokenmon-windows-{version}-x64.msi"],
    }


def missing_assets(version: str, releases: dict[str, set[str]]) -> list[str]:
    """`tag/file` for every expected file not on its release (a missing release lists all)."""
    out = []
    for tag, files in expected_assets(version).items():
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
    out = subprocess.run(
        [sys.executable, "-I", "common/scripts/parity/check_versions.py"],
        cwd=ROOT, capture_output=True, text=True,
    )
    if out.returncode != 0:
        problems.append(out.stdout.strip() or out.stderr.strip())
    for tag in tags(version):
        if sh("git", "ls-remote", "--tags", "origin", tag):
            problems.append(f"tag {tag} already exists on origin")
    by_name = {r["workflowName"]: r for r in runs_for(head) if r["event"] == "push"}
    # "Windows CI" is path-filtered, so it may not exist on HEAD; when it does it must pass.
    for name, required in (("CI", True), ("Windows parity", True), ("Windows CI", False)):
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
    """Block until the Release and Windows release runs for the tags finish; fail on any failure."""
    deadline = time.time() + timeout
    pending = {"Release": tags(version)[0], "Windows release": tags(version)[1]}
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


def publish_windows(version: str) -> None:
    """Publish the Windows draft without making it 'latest'.

    The Swift in-app updater reads releases/latest for TokenMon-*.zip; if the
    Windows release became latest the Mac update check would find no file.
    """
    mac, win = tags(version)
    sh("gh", "release", "edit", win, "-R", REPO, "--draft=false", "--latest=false")
    sh("gh", "release", "edit", mac, "-R", REPO, "--latest")
    print(f"published {win} (not latest); {mac} is latest")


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
    print(f"website check passed for {version}: https://tokenmon.xyz/download.html?platform=mac-swift")


def main(argv: list[str]) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("step", choices=["preflight", "tag", "wait", "publish", "verify", "all"])
    p.add_argument("--version")
    args = p.parse_args(argv)
    try:
        version = workspace_version() if args.step != "preflight" and args.step != "all" else None
        if args.step in ("preflight", "all"):
            version = preflight(args.version)
        if args.step in ("tag", "all"):
            push_tags(version)
        if args.step in ("wait", "all"):
            wait_for_builds(version)
        if args.step in ("publish", "all"):
            publish_windows(version)
        if args.step in ("verify", "all"):
            verify(version)
    except ReleaseError as e:
        print(f"release: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
