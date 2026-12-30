---
name: tokenmon-release
description: >
  One-step TokenMon release. Pushes the three release tags, lets CI build the
  macOS pkg, the Windows MSI and the Linux tarballs/deb/rpm, publishes the
  Windows and Linux drafts without stealing "latest", and runs the website's live check so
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

Everything is driven from the root `Makefile` (`make release VERSION=1.15.0`),
which wraps `common/scripts/release/release.py` (standard library, tested;
needs `git` and an authenticated `gh` with push access here and workflow
rights on `tokenmonitor/token_monitor_website`). `make help` lists the tasks:
`release`, `release-bump`, `release-preflight`, `release-tag`, `release-wait`,
`release-publish`, `release-verify`, `installers` (the dry run).

## What happens

| Step | What it does |
| --- | --- |
| `bump --version X.Y.Z` | Updates the root and both Linux sign-in helper manifests, refreshes all four release lockfiles, runs the gate (clippy, translation catalogs), commits, pushes and waits for CI. |
| `preflight` | Refuses unless: on `master`, clean, equal to `origin/master`; none of the tags exists; `CI` and `Translations` are green on HEAD (`Windows CI` and `Linux CI` too when they ran). |
| `tag` | Pushes `v<version>`, `windows-v<version>`, then `linux-v<version>` (the Linux tag only while `.github/workflows/linux-release.yml` exists). A tag already at HEAD, here or on origin, is kept; a tag on another commit stops the step. |
| `wait` | Waits for the tag-triggered workflows and fails on any failure: **Release** (`release.yml`: gates, the macOS app's pkg and zip from `macos`, published to the `v` release), **Windows release** (`windows-release.yml`: gates, MSI and portable zip, install/upgrade/uninstall test, **draft** release) and **Linux release** (`linux-release.yml`: Linux CI gates, x86_64 and aarch64 tarballs, `.deb`, `.rpm`, `SHA256SUMS`, **draft** release). |
| `publish` | Publishes the Windows and Linux drafts with `--latest=false` and marks the `v` release latest. |
| `verify` | Checks every expected file is on its release, none is a draft, then runs the website's **Release check** workflow with the version (it runs the page's own picker against the real GitHub API and HEADs each installer URL). |
| `all [--version X.Y.Z]` | `bump` when the version is new, then the rest in order. |

Files that must exist: `TokenMon-<v>.pkg` and `TokenMon-<v>.zip` on `v<v>`, `tokenmon-windows-<v>-x64.msi` on
`windows-v<v>`, and on `linux-v<v>`: `tokenmon-linux-<v>-x86_64.tar.gz`,
`tokenmon-linux-<v>-aarch64.tar.gz`, `tokenmon_<v>_amd64.deb`, `tokenmon_<v>_arm64.deb`,
`tokenmon-<v>-1.x86_64.rpm`, `tokenmon-<v>-1.aarch64.rpm` and `SHA256SUMS`. The website matches all three platforms’
package names, including the Windows portable ZIP (`pick-asset.js`). Renaming one means changing both repos. The Linux installer
(`linux/packaging/install.sh --update`) reads the tarball and `SHA256SUMS` by these names, so renaming them
breaks updates of installed copies.

## Procedure

The user says **"release 1.15.0"** (or just "release" for the version already
in the tree).

1. **Confirm before tagging.** Tags publish the macOS release; state the
   version and that the Windows and Linux drafts will be published too, then wait for a
   yes. Do not tag on your own initiative. A yes to "release 1.15.0" counts.
2. Run `make release VERSION=1.15.0`.
   It bumps and pushes the version commit when 1.15.0 is new (the version
   lives in the root and both Linux sign-in helper manifests, plus four
   lockfiles), waits for CI, then preflights, tags, waits for the builds,
   publishes and verifies. Run the steps one at a time when something needs a
   look. The script refuses a version that is not newer than the current one.
3. Report: the three release URLs, the website check result, and
   `https://tokenmon.xyz/download.html?platform=mac|windows|linux` with the appropriate platform selected.

## A lost connection

A command that needs GitHub is tried again every 15 seconds for up to 5 minutes,
never past the step's own time limit. Only a connection fault or a GitHub 5xx is
tried again: bad credentials, a missing release and a failed build stop at once.
A push or a website check that already reached GitHub is not repeated.

When the script gives up, it names what to run next:

| Lost during | Run |
| --- | --- |
| `bump`, before the commit | the same command |
| `bump`, pushing the version commit | `git push origin HEAD:master`, then `make release` |
| `bump`, waiting for CI | `make release` once CI is green on master |
| `preflight` | the same command |
| `tag` | `make release-tag`, then `release-wait`, `release-publish`, `release-verify` |
| `wait` | `make release-wait`, then `release-publish`, `release-verify` |
| `publish` | `make release-publish`, then `release-verify` |
| `verify` | `make release-verify` |

Once a tag is on origin, `make release` stops at `preflight`, so continue with
the single steps.

## No website deploy

`download.html` reads the GitHub releases when the page loads, so a release
needs no website commit or deploy. The website side of a release is the
**Release check** workflow (`tokenmonitor/token_monitor_website`,
`.github/workflows/release-check.yml`): `verify` triggers it, and it also runs
daily to catch a deleted asset or a draft left unpublished.

## Dry run

`make installers` (`gh workflow run build-installers.yml --ref master`) builds both
installers without tagging or publishing and gathers just the `.pkg` and
`.msi` files into one `installers` artifact (see `build-installers.yml`).
Use it before a release when the installer pipeline changed. The Linux
equivalent is `gh workflow run linux-release.yml --ref master` (builds both
architectures, no release) or `make -C linux package` locally.

## Traps

- **"Latest" matters.** The macOS in-app updater reads `releases/latest` for
  `TokenMon-*.zip`. If the Windows or Linux release becomes latest, Mac update checks
  find no file. `publish` sets `--latest=false` on both; never publish those
  drafts from the web UI without unchecking "Set as the latest release". The
  Mac workflow triggers on `v*` tags only, so `linux-v*` and `windows-v*` tags
  never start it.
- Tags pushed by `GITHUB_TOKEN` do not start workflows, which is why the tags
  are pushed from here with the user's own credentials, not from a workflow.
- Windows tag must equal the crate version (`package.py check-tag`), the
  macOS tag the workspace version (`release.yml`'s first job) and the Linux tag
  the workspace version (`linux-release.yml`'s version job).
- The Linux release needs the sign-in helper crate (`linux/crates/tokenmon-signin`,
  its own workspace and lockfile) and builds on `ubuntu-24.04-arm` for aarch64;
  a missing crate fails the build rather than shipping a tarball without it.
- Re-running the Release workflow replaces published assets; the first run
  refuses to. A failed `wait` is fixed by re-running the failed run, then
  `wait` again, not by deleting tags.
- Installers are unsigned until the signing secrets exist (see the headers of
  `macos-installer.yml` and `windows-release.yml`); Gatekeeper and SmartScreen
  warn on first run. The download page says so.
- Never write a secret into a release note, log or this repo.
