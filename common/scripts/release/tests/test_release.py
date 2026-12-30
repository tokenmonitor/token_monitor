"""Tests for the pure parts of release.py (asset expectations and version reading)."""

import contextlib
import io
import sys
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release  # noqa: E402


class ExpectedAssets(unittest.TestCase):
    def test_tags_use_the_two_prefixes(self):
        """The macOS release is v<version> and the Windows one windows-v<version>."""
        self.assertEqual(release.tags("1.14.0", linux=False), ("v1.14.0", "windows-v1.14.0"))

    def test_linux_adds_a_third_tag(self):
        """The Linux release is linux-v<version>; Mac and Windows tags are unchanged."""
        self.assertEqual(
            release.tags("1.14.0", linux=True),
            ("v1.14.0", "windows-v1.14.0", "linux-v1.14.0"),
        )

    def test_linux_tag_is_off_until_its_workflow_exists(self):
        """No linux-release.yml means no linux-v tag is pushed, waited for or published."""
        with tempfile.TemporaryDirectory() as d:
            self.assertFalse(release.linux_enabled(Path(d)))
            wf = Path(d) / release.LINUX_WORKFLOW
            wf.parent.mkdir(parents=True)
            wf.write_text("name: Linux release\n")
            self.assertTrue(release.linux_enabled(Path(d)))

    def test_the_linux_workflow_exists_in_this_repo(self):
        """The repo ships the workflow, so `make release` tags linux-v too."""
        self.assertTrue(release.linux_enabled())
        self.assertEqual(len(release.tags("1.14.0")), 3)

    def test_tag_prefixes_never_overlap(self):
        """The Mac release workflow triggers on v*; linux-v and windows-v tags must not start with v."""
        mac, win, lin = release.tags("1.14.0", linux=True)
        self.assertTrue(mac.startswith("v"))
        self.assertFalse(win.startswith("v") or lin.startswith("v"))

    def test_expected_files_match_what_the_website_picks(self):
        """Names are exactly the ones pick-asset.js on the website matches."""
        got = release.expected_assets("1.14.0", linux=True)
        self.assertIn("TokenMon-1.14.0.pkg", got["v1.14.0"])
        self.assertNotIn("TokenMon-Swift-1.14.0.pkg", got["v1.14.0"])
        self.assertEqual(got["windows-v1.14.0"], ["tokenmon-windows-1.14.0-x64.msi"])

    def test_linux_release_files(self):
        """The installer reads the arch tarball and SHA256SUMS by name; .deb and .rpm ship for both CPUs."""
        got = release.expected_assets("1.14.0", linux=True)["linux-v1.14.0"]
        self.assertEqual(
            got,
            [
                "tokenmon-linux-1.14.0-x86_64.tar.gz",
                "tokenmon-linux-1.14.0-aarch64.tar.gz",
                "tokenmon_1.14.0_amd64.deb",
                "tokenmon_1.14.0_arm64.deb",
                "tokenmon-1.14.0-1.x86_64.rpm",
                "tokenmon-1.14.0-1.aarch64.rpm",
                "SHA256SUMS",
            ],
        )

    def test_linux_assets_are_absent_without_the_workflow(self):
        """With the Linux workflow off, only the Mac and Windows releases are expected."""
        self.assertEqual(set(release.expected_assets("1.14.0", linux=False)), {"v1.14.0", "windows-v1.14.0"})

    def test_linux_names_do_not_look_like_mac_or_windows_assets(self):
        """The updaters match TokenMon-<v>.zip and tokenmon-windows-; no Linux file starts with either."""
        for name in release.linux_assets("1.14.0"):
            self.assertFalse(name.startswith("TokenMon-"))
            self.assertFalse(name.startswith("tokenmon-windows-"))

    def test_the_updater_zip_is_required(self):
        """The macOS in-app updater reads TokenMon-<version>.zip, so the release must have it."""
        self.assertIn("TokenMon-1.14.0.zip", release.expected_assets("1.14.0")["v1.14.0"])


class MissingAssets(unittest.TestCase):
    def test_nothing_missing_when_every_file_is_present(self):
        """A complete pair of releases reports no gaps."""
        have = {t: set(f) for t, f in release.expected_assets("1.14.0", linux=True).items()}
        self.assertEqual(release.missing_assets("1.14.0", have, linux=True), [])

    def test_a_missing_release_lists_all_its_files(self):
        """No Windows release at all means its MSI is reported missing."""
        have = {"v1.14.0": set(release.expected_assets("1.14.0", linux=False)["v1.14.0"])}
        self.assertEqual(
            release.missing_assets("1.14.0", have, linux=False),
            ["windows-v1.14.0/tokenmon-windows-1.14.0-x64.msi"],
        )

    def test_a_missing_linux_release_lists_all_its_files(self):
        """Mac and Windows present but no Linux release: every Linux file is reported, with its tag."""
        have = {t: set(f) for t, f in release.expected_assets("1.14.0", linux=False).items()}
        gone = release.missing_assets("1.14.0", have, linux=True)
        self.assertEqual(len(gone), 7)
        self.assertIn("linux-v1.14.0/SHA256SUMS", gone)
        self.assertIn("linux-v1.14.0/tokenmon-linux-1.14.0-aarch64.tar.gz", gone)

    def test_one_missing_file_is_named_with_its_tag(self):
        """Only the absent file is listed, prefixed by its release tag."""
        files = set(release.expected_assets("1.14.0", linux=False)["v1.14.0"]) - {"TokenMon-1.14.0.pkg"}
        have = {"v1.14.0": files, "windows-v1.14.0": {"tokenmon-windows-1.14.0-x64.msi"}}
        self.assertEqual(release.missing_assets("1.14.0", have, linux=False), ["v1.14.0/TokenMon-1.14.0.pkg"])


class PublishDrafts(unittest.TestCase):
    def test_windows_and_linux_are_published_not_latest_and_mac_is_latest(self):
        """Only the v release becomes latest, or the Mac updater would find no TokenMon-*.zip."""
        calls = []
        original = release.sh
        release.sh = lambda *cmd, check=True: calls.append(cmd) or ""
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                release.publish_drafts("1.14.0")
        finally:
            release.sh = original
        edits = {c[3]: c for c in calls if c[:3] == ("gh", "release", "edit")}
        self.assertIn("--latest=false", edits["windows-v1.14.0"])
        self.assertIn("--draft=false", edits["windows-v1.14.0"])
        self.assertIn("--latest=false", edits["linux-v1.14.0"])
        self.assertIn("--draft=false", edits["linux-v1.14.0"])
        self.assertIn("--latest", edits["v1.14.0"])
        self.assertNotIn("--latest=false", edits["v1.14.0"])


class PushTags(unittest.TestCase):
    def test_linux_tag_is_pushed_after_mac_and_windows(self):
        """The three tags go out in order, each starting its own workflow."""
        calls = []
        original = release.sh
        release.sh = lambda *cmd, check=True: calls.append(cmd) or ""
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                release.push_tags("1.14.0")
        finally:
            release.sh = original
        pushed = [c[-1] for c in calls if c[1] == "push"]
        self.assertEqual(pushed, ["v1.14.0", "windows-v1.14.0", "linux-v1.14.0"])


class Messages(unittest.TestCase):
    def test_lines_reach_a_log_file_at_once(self):
        """A redirected log is not held back until exit."""
        written = io.BytesIO()
        log = io.TextIOWrapper(written, encoding="utf-8")
        with patch.object(release, "workspace_version", return_value="1.14.0"), \
                patch.object(release, "publish_drafts", lambda version: print("published")), \
                contextlib.redirect_stdout(log):
            release.main(["publish"])
            self.assertEqual(written.getvalue(), b"published\n")


class WorkspaceVersion(unittest.TestCase):
    def test_reads_the_workspace_package_version(self):
        """The release version is [workspace.package] version in Cargo.toml."""
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "Cargo.toml").write_text('[workspace.package]\nversion = "9.8.7"\n')
            self.assertEqual(release.workspace_version(Path(d)), "9.8.7")


class Bump(unittest.TestCase):
    def test_newer_compares_numerically(self):
        """1.15.0 and 1.14.10 are newer than 1.14.2; equal and older are not (no string compare)."""
        self.assertTrue(release.newer("1.15.0", "1.14.2"))
        self.assertTrue(release.newer("1.14.10", "1.14.2"))
        self.assertFalse(release.newer("1.14.2", "1.14.2"))
        self.assertFalse(release.newer("1.9.0", "1.14.2"))

    def test_newer_rejects_a_non_semver_version(self):
        """Anything that is not X.Y.Z is refused before a file is touched."""
        with self.assertRaises(release.ReleaseError):
            release.newer("1.15", "1.14.2")

    def test_bump_updates_both_standalone_linux_helpers_and_all_lockfiles(self):
        helpers = ["linux/crates/tokenmon-signin", "linux/crates/tokenmon-signin/webkit40"]
        with tempfile.TemporaryDirectory() as d, patch.object(release, "ROOT", Path(d)), \
                patch.object(release, "workspace_version", return_value="1.16.0"), \
                patch.object(release, "sh") as run:
            for directory in [".", *helpers]:
                path = Path(d, directory, "Cargo.toml")
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text('version = "1.16.0"\n')
            run.side_effect = lambda *cmd: "master" if cmd[:2] == ("git", "branch") else ""
            with patch.object(release, "wait_for_ci"), contextlib.redirect_stdout(io.StringIO()):
                release.bump("1.16.1")
            for directory in [".", *helpers, "common/fuzz"]:
                manifest = Path(directory, "Cargo.toml")
                if directory != "common/fuzz":
                    self.assertEqual((Path(d) / manifest).read_text(), 'version = "1.16.1"\n')
                run.assert_any_call("cargo", "update", "--workspace", "--offline",
                                    "--manifest-path", manifest.as_posix())

    def test_cargo_bump_changes_only_the_package_version(self):
        """A dependency pinned to the same number is left alone; only the line-start version moves."""
        text = '[workspace.package]\nversion = "1.14.0"\n[dependencies]\nfoo = { version = "1.14.0" }\n'
        out = release.bump_text("cargo", text, "1.14.0", "1.15.0")
        self.assertIn('version = "1.15.0"', out)
        self.assertIn('foo = { version = "1.14.0" }', out)

    def test_bump_fails_loudly_when_the_old_version_is_absent(self):
        """A file that does not hold the current version is an error, never a silent no-op."""
        with self.assertRaises(release.ReleaseError):
            release.bump_text("cargo", 'version = "1.0.0"', "1.14.0", "1.15.0")


if __name__ == "__main__":
    unittest.main()
