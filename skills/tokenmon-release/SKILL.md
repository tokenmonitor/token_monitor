---
name: tokenmon-release
description: >
  One-step TokenMon release. Pushes the two release tags, lets CI build the
  Swift pkg, the Rust macOS pkg and the Windows MSI, publishes the Windows
  draft without stealing "latest", and runs the website's live check so
  tokenmon.xyz/download.html serves the new installers. Use when asked to
  "release", "cut 1.x.y", "ship a new version" or "publish the installers".
triggers:
  - release tokenmon
  - cut a release
  - ship a new version
  - publish the installers
  - new release
---

# Releasing TokenMon

Everything is driven by `common/scripts/release/release.py` (standard library,
needs `git` and an authenticated `gh` with push access here and workflow
rights on `tokenmonitor/token_monitor_website`). Run it from the repo root with
`python3 -I common/scripts/release/release.py <step>`.

## What happens

| Step | What it does |
| --- | --- |
| `preflight` | Refuses unless: on `master`, clean, equal to `origin/master`; Cargo.toml version equals the Swift `MARKETING_VERSION` (`check_versions.py`); neither tag exists; `CI` and `Windows parity` are green on HEAD (`Windows CI` too when it ran). |
| `tag` | Pushes `v<version>` then `windows-v<version>`. |
| `wait` | Waits for the two tag-triggered workflows and fails on any failure: **Release** (`release.yml`: gates, Swift pkg, zip and dSYMs, Rust pkg, published to the `v` release) and **Windows release** (`windows-release.yml`: gates, MSI and portable zip, install/upgrade/uninstall test, **draft** release). |
| `publish` | Publishes the Windows draft with `--latest=false` and marks the `v` release latest. |
| `verify` | Checks every expected file is on its release, none is a draft, then runs the website's **Release check** workflow with the version (it runs the page's own picker against the real GitHub API and HEADs each installer URL). |
| `all` | The five above, in order. |

Files that must exist: `TokenMon-<v>.pkg`, `TokenMon-<v>.zip`,
`TokenMon-RustBeta-<v>.pkg` on `v<v>`, and `tokenmon-windows-<v>-x64.msi` on
`windows-v<v>`. The website matches these names (`pick-asset.js`); renaming one
means changing both repos.

## Procedure

1. **Bump first, if needed.** The version lives in the root `Cargo.toml`
   (`[workspace.package]`), `macos/project.yml` (`MARKETING_VERSION`) and
   `macos/TokenMon.xcodeproj/project.pbxproj` (two places); refresh
   `Cargo.lock` and `common/fuzz/Cargo.lock`. Commit, run the gate (`make -C
   common clippy`, `check_parity.py`), push to master and wait for CI.
2. **Confirm with the user before tagging.** Tags publish the macOS release;
   state the version, the commit SHA and that the Windows draft will be
   published too. Do not tag on your own initiative.
3. `python3 -I common/scripts/release/release.py preflight`, then `all`
   (or the steps one at a time when something needs a look).
4. Report: both release URLs, the website check result, and
   `https://tokenmon.xyz/download.html?platform=mac-swift|mac-rust|windows`.

## No website deploy

`download.html` reads the GitHub releases when the page loads, so a release
needs no website commit or deploy. The website side of a release is the
**Release check** workflow (`tokenmonitor/token_monitor_website`,
`.github/workflows/release-check.yml`): `verify` triggers it, and it also runs
daily to catch a deleted asset or a draft left unpublished.

## Dry run

`gh workflow run build-installers.yml --ref master` builds all three
installers without tagging or publishing and gathers just the `.pkg` and
`.msi` files into one `installers` artifact (see `build-installers.yml`).
Use it before a release when the installer pipeline changed.

## Traps

- **"Latest" matters.** The Swift in-app updater reads `releases/latest` for
  `TokenMon-*.zip`. If the Windows release becomes latest, Mac update checks
  find no file. `publish` sets `--latest=false` on Windows; never publish that
  draft from the web UI without unchecking "Set as the latest release".
- Tags pushed by `GITHUB_TOKEN` do not start workflows, which is why the tags
  are pushed from here with the user's own credentials, not from a workflow.
- Windows tag must equal the crate version (`package.py check-tag`) and the
  Swift tag must equal `MARKETING_VERSION` (`release.yml`'s first job).
- Re-running the Release workflow replaces published assets; the first run
  refuses to. A failed `wait` is fixed by re-running the failed run, then
  `wait` again, not by deleting tags.
- Installers are unsigned until the signing secrets exist (see the headers of
  `macos-installers.yml` and `windows-release.yml`); Gatekeeper and SmartScreen
  warn on first run. The download page says so.
- Never write a secret into a release note, log or this repo.
