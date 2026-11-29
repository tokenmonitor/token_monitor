"""Tests for the pure parts of release.py (asset expectations and version reading)."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release  # noqa: E402


class ExpectedAssets(unittest.TestCase):
    def test_tags_use_the_two_prefixes(self):
        """The macOS release is v<version> and the Windows one windows-v<version>."""
        self.assertEqual(release.tags("1.14.0"), ("v1.14.0", "windows-v1.14.0"))

    def test_expected_files_match_what_the_website_picks(self):
        """Names are exactly the ones pick-asset.js on the website matches."""
        got = release.expected_assets("1.14.0")
        self.assertIn("TokenMon-1.14.0.pkg", got["v1.14.0"])
        self.assertIn("TokenMon-RustBeta-1.14.0.pkg", got["v1.14.0"])
        self.assertEqual(got["windows-v1.14.0"], ["tokenmon-windows-1.14.0-x64.msi"])

    def test_the_updater_zip_is_required(self):
        """The Swift in-app updater reads TokenMon-<version>.zip, so the release must have it."""
        self.assertIn("TokenMon-1.14.0.zip", release.expected_assets("1.14.0")["v1.14.0"])


class MissingAssets(unittest.TestCase):
    def test_nothing_missing_when_every_file_is_present(self):
        """A complete pair of releases reports no gaps."""
        have = {t: set(f) for t, f in release.expected_assets("1.14.0").items()}
        self.assertEqual(release.missing_assets("1.14.0", have), [])

    def test_a_missing_release_lists_all_its_files(self):
        """No Windows release at all means its MSI is reported missing."""
        have = {"v1.14.0": set(release.expected_assets("1.14.0")["v1.14.0"])}
        self.assertEqual(
            release.missing_assets("1.14.0", have),
            ["windows-v1.14.0/tokenmon-windows-1.14.0-x64.msi"],
        )

    def test_one_missing_file_is_named_with_its_tag(self):
        """Only the absent file is listed, prefixed by its release tag."""
        files = set(release.expected_assets("1.14.0")["v1.14.0"]) - {"TokenMon-RustBeta-1.14.0.pkg"}
        have = {"v1.14.0": files, "windows-v1.14.0": {"tokenmon-windows-1.14.0-x64.msi"}}
        self.assertEqual(release.missing_assets("1.14.0", have), ["v1.14.0/TokenMon-RustBeta-1.14.0.pkg"])


class WorkspaceVersion(unittest.TestCase):
    def test_reads_the_workspace_package_version(self):
        """The release version is [workspace.package] version in Cargo.toml."""
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "Cargo.toml").write_text('[workspace.package]\nversion = "9.8.7"\n')
            self.assertEqual(release.workspace_version(Path(d)), "9.8.7")


if __name__ == "__main__":
    unittest.main()
