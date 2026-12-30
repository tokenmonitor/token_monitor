"""Tests for release.py. No test starts a process, uses the network or sleeps."""

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release  # noqa: E402


HEAD = "a" * 40
OTHER = "b" * 40
OK = (0, "", "")
API_DOWN = (1, "", "error connecting to api.github.com\ncheck your internet connection or https://githubstatus.com")
SSH_DOWN = (128, "", "ssh: connect to host github.com port 22: Undefined error: 0\n"
                     "fatal: Could not read from remote repository.")


class Clock:
    """Stands in for the time module; sleeping moves it forward at once."""

    def __init__(self):
        self.now = 1000.0
        self.slept = 0.0

    def time(self):
        return self.now

    def sleep(self, seconds):
        self.slept += seconds
        self.now += seconds


class Commands:
    """Stands in for subprocess.run. Each rule takes the command and returns
    (exit code, stdout, stderr), or None to leave it to the next rule."""

    def __init__(self, rules):
        self.rules = rules
        self.calls = []
        self.timeouts = []
        self.clock = Clock()

    def __call__(self, cmd, **kwargs):
        cmd = tuple(cmd)
        self.calls.append(cmd)
        self.timeouts.append(kwargs.get("timeout"))
        for rule in self.rules:
            answer = rule(cmd)
            if answer is not None:
                return subprocess.CompletedProcess(cmd, *answer)
        return subprocess.CompletedProcess(cmd, *OK)

    def count(self, *start):
        return sum(c[: len(start)] == start for c in self.calls)


@contextlib.contextmanager
def faked(*rules):
    """No real process, network or sleep inside the block."""
    fake = Commands(rules)
    with patch.object(release.subprocess, "run", fake), patch.object(release, "time", fake.clock), \
            contextlib.redirect_stdout(io.StringIO()):
        yield fake


def when(*start, then):
    """Answer commands that begin with `start`; a list of answers is used in order, its last one repeating."""
    queue = list(then) if isinstance(then, list) else [then]

    def rule(cmd):
        if cmd[: len(start)] != start:
            return None
        return queue.pop(0) if len(queue) > 1 else queue[0]

    return rule


def rev_parse(cmd):
    """HEAD is HEAD, and there is no local tag."""
    if cmd[:2] == ("git", "rev-parse"):
        return (0, HEAD + "\n", "") if cmd[-1] == "HEAD" else (1, "", "")
    return None


class Online(unittest.TestCase):
    def test_a_dropped_connection_is_tried_again(self):
        """One drop costs one pause, then the output comes back."""
        with faked(when("gh", then=[API_DOWN, (0, "ok\n", "")])) as fake:
            self.assertEqual(release.online("gh", "run", "list"), "ok")
        self.assertEqual((len(fake.calls), fake.clock.slept), (2, release.RETRY_PAUSE))

    def test_each_form_of_a_lost_connection_is_recognised(self):
        """Messages from gh, ssh and git when the network fails."""
        for message in [
            API_DOWN[2],
            SSH_DOWN[2],
            "Connection to github.com closed by remote host.",
            "client_loop: send disconnect: Broken pipe",
            "ssh: Could not resolve hostname github.com: nodename nor servname provided",
            'Get "https://api.github.com/x": dial tcp 127.0.0.1:1: connect: connection refused',
            "fatal: unable to access 'https://github.com/x': The requested URL returned error: 503",
        ]:
            with self.subTest(message=message):
                self.assertTrue(release.CONNECTION_FAULT.search(message))

    def test_a_github_server_error_is_tried_again(self):
        """A 5xx is a fault on GitHub, like a drop."""
        bad_gateway = (1, "", "HTTP 502: Bad Gateway (https://api.github.com/graphql)")
        with faked(when("gh", then=[bad_gateway, OK])) as fake:
            release.online("gh", "run", "list")
        self.assertEqual(len(fake.calls), 2)

    def test_a_long_outage_stops_and_says_the_connection_was_lost(self):
        """The retries end after RETRY_SECONDS."""
        with faked(when("gh", then=API_DOWN)) as fake, self.assertRaises(release.ConnectionLost) as caught:
            release.online("gh", "run", "list")
        self.assertIn("lost the connection", str(caught.exception))
        self.assertGreater(len(fake.calls), 2)
        self.assertLessEqual(fake.clock.slept, release.RETRY_SECONDS)

    def test_retrying_never_passes_the_deadline_of_the_step(self):
        """Neither a pause nor a call runs past the deadline."""
        with faked(when("gh", then=API_DOWN)) as fake, self.assertRaises(release.ConnectionLost):
            release.online("gh", "run", "list", deadline=fake.clock.now + 40)
        self.assertLessEqual(fake.clock.slept, 40)
        self.assertLessEqual(max(fake.timeouts), 40)

    def test_a_hung_call_is_cut_off_and_tried_again(self):
        """Every call carries a timeout."""
        hung = []

        def hang_once(cmd):
            if not hung:
                hung.append(cmd)
                raise subprocess.TimeoutExpired(cmd, release.CALL_TIMEOUT)

        with faked(hang_once) as fake:
            release.online("git", "fetch")
        self.assertEqual(fake.timeouts, [release.CALL_TIMEOUT] * 2)

    def test_refusals_are_not_tried_again(self):
        """Bad credentials, a refused key and a missing thing stop at once."""
        for answer in [
            (1, "", "HTTP 401: Bad credentials"),
            (128, "", "git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository."),
            (1, "", "release not found"),
        ]:
            with self.subTest(answer=answer[2]), faked(when("gh", then=answer)) as fake:
                with self.assertRaises(release.ReleaseError) as caught:
                    release.online("gh", "release", "view")
                self.assertNotIsInstance(caught.exception, release.ConnectionLost)
                self.assertEqual(len(fake.calls), 1)

    def test_a_failed_build_is_not_tried_again(self):
        failed = json.dumps([{"status": "completed", "conclusion": "failure", "url": "u"}])
        with faked(when("gh", "run", "list", then=(0, failed, ""))) as fake:
            with self.assertRaises(release.ReleaseError):
                release.wait_for_builds("1.14.0")
        self.assertEqual(len(fake.calls), 1)


class SafeRepeats(unittest.TestCase):
    def test_a_push_that_reached_github_is_not_made_again(self):
        """The tag is read on origin before a second push."""
        ref = "refs/tags/v1.14.0"
        seen = when("git", "ls-remote", "origin", ref, then=[OK, (0, f"{HEAD}\t{ref}\n", "")])
        with faked(rev_parse, seen, when("git", "push", "origin", "v1.14.0", then=SSH_DOWN)) as fake:
            release.push_tags("1.14.0")
        self.assertEqual(fake.count("git", "push", "origin", "v1.14.0"), 1)
        self.assertEqual(fake.count("git", "push"), 3)

    def test_a_push_that_did_not_reach_github_is_made_again(self):
        """A tag still absent from origin is pushed again."""
        with faked(rev_parse, when("git", "push", "origin", "v1.14.0", then=[SSH_DOWN, OK])) as fake:
            release.push_tags("1.14.0")
        self.assertEqual(fake.count("git", "push", "origin", "v1.14.0"), 2)

    def test_tags_already_on_origin_at_head_are_skipped(self):
        """A second `tag` run pushes only what is left."""
        def there(cmd):
            if cmd[:3] == ("git", "ls-remote", "origin") and cmd[3] != "refs/tags/linux-v1.14.0":
                return (0, f"{HEAD}\t{cmd[3]}\n", "")
            return None

        with faked(rev_parse, there) as fake:
            release.push_tags("1.14.0")
        self.assertEqual([c[-1] for c in fake.calls if c[:2] == ("git", "push")], ["linux-v1.14.0"])
        self.assertEqual(fake.count("git", "tag"), 1)

    def test_a_local_tag_left_at_head_is_pushed(self):
        """A tag left by a failed push is not created again."""
        def left_over(cmd):
            return (0, HEAD + "\n", "") if cmd[:2] == ("git", "rev-parse") else None

        with faked(left_over) as fake:
            release.push_tags("1.14.0")
        self.assertEqual(fake.count("git", "tag"), 0)
        self.assertEqual(fake.count("git", "push"), 3)

    def test_a_tag_on_another_commit_stops_the_release(self):
        """A tag is never moved."""
        remote = when("git", "ls-remote", then=(0, f"{OTHER}\trefs/tags/v1.14.0\n", ""))
        local = when("git", "rev-parse", "-q", then=(0, OTHER + "\n", ""))
        for place, rules in [("origin", (remote, rev_parse)), ("local", (local, rev_parse))]:
            with self.subTest(place), faked(*rules) as fake:
                with self.assertRaisesRegex(release.ReleaseError, "not HEAD"):
                    release.push_tags("1.14.0")
                self.assertEqual(fake.count("git", "push"), 0)


class ReleaseAssets(unittest.TestCase):
    def test_a_release_that_does_not_exist_gives_none(self):
        """Only "release not found" means there is no release."""
        with faked(when("gh", then=(1, "", "release not found"))):
            self.assertIsNone(release.release_assets("v1.14.0"))

    def test_a_lost_connection_is_not_read_as_a_missing_release(self):
        """Offline is an error, not missing files."""
        with faked(when("gh", then=API_DOWN)), self.assertRaises(release.ConnectionLost):
            release.release_assets("v1.14.0")


class WebsiteCheck(unittest.TestCase):
    def run_verify(self, *rules):
        have = lambda tag: set(release.expected_assets("1.14.0")[tag])
        with patch.object(release, "release_assets", have), faked(*rules) as fake:
            release.verify("1.14.0")
        return fake

    def test_a_started_check_is_not_started_again(self):
        """A run that exists after the drop is the one watched."""
        runs = when("gh", "run", "list", then=[(0, '[{"databaseId": 1}]', ""), (0, '[{"databaseId": 2}]', "")])
        fake = self.run_verify(runs, when("gh", "workflow", "run", then=API_DOWN))
        self.assertEqual(fake.count("gh", "workflow", "run"), 1)
        self.assertEqual(fake.count("gh", "run", "watch", "2"), 1)
        self.assertEqual(fake.timeouts[-1], release.WATCH_TIMEOUT)

    def test_an_older_run_is_never_watched(self):
        """With no new run, verify stops."""
        with self.assertRaisesRegex(release.ReleaseError, "did not start"):
            self.run_verify(when("gh", "run", "list", then=(0, '[{"databaseId": 1}]', "")))


class Messages(unittest.TestCase):
    def test_a_lost_connection_names_the_next_step(self):
        """The message says which make target to run."""
        err = io.StringIO()
        with patch.object(release, "workspace_version", return_value="1.14.0"), \
                faked(when("gh", then=API_DOWN)), contextlib.redirect_stderr(err):
            self.assertEqual(release.main(["publish"]), 1)
        self.assertIn("lost the connection", err.getvalue())
        self.assertIn("make release-publish", err.getvalue())

    def test_lines_reach_a_log_file_at_once(self):
        """A redirected log is not held back until exit."""
        written = io.BytesIO()
        log = io.TextIOWrapper(written, encoding="utf-8")
        with patch.object(release, "workspace_version", return_value="1.14.0"), \
                patch.object(release, "publish_drafts", lambda version: print("published")), \
                contextlib.redirect_stdout(log):
            release.main(["publish"])
            self.assertEqual(written.getvalue(), b"published\n")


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
        with faked() as fake:
            release.publish_drafts("1.14.0")
        calls = fake.calls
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
        with faked(rev_parse) as fake:
            release.push_tags("1.14.0")
        pushed = [c[-1] for c in fake.calls if c[1] == "push"]
        self.assertEqual(pushed, ["v1.14.0", "windows-v1.14.0", "linux-v1.14.0"])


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
                patch.object(release, "online"), patch.object(release, "sh") as run:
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
