# Notarization and distribution

Requires an Apple Developer Program membership and a Developer ID Application certificate (plus a Developer ID Installer certificate for a signed pkg). Commands below run from the repository root.

## 1. Build and sign

```bash
make -C macos/rust build     # target/macos/TokenMon.app, Developer ID signed when a certificate is in the keychain, else ad hoc
make -C macos/rust dist      # also the .pkg and the .zip the in-app updater installs
```

`macos/rust/scripts/bundle.sh` assembles the bundle, signs it with the hardened runtime and picks the Developer ID identities from your keychain.

## 2. Notarize

```bash
# Create an app-specific password at appleid.apple.com and store it in Keychain:
# xcrun notarytool store-credentials "AC_PASSWORD" --apple-id YOU@email --team-id TEAMID

macos/rust/scripts/notarize.sh target/macos/TokenMon.app   # or a Developer ID Installer-signed .pkg
```

`macos/rust/scripts/notarize.sh` zips an app into a temporary folder (or submits a signed pkg as is), submits it with `notarytool --wait`, then staples and validates the ticket. On any verdict other than **Accepted** it prints the `notarytool log` for the submission and exits non-zero. Nothing is left behind next to the input.

## 3. Ship

Pushing a `vX.Y.Z` tag that matches `[workspace.package] version` in the root `Cargo.toml` runs `.github/workflows/release.yml`: it calls `ci.yml` against the tagged commit, then `macos-rust-installer.yml` builds the pkg and zip and attaches them to the GitHub release. Without the Apple secrets (see the header of `macos-rust-installer.yml`) the files are **ad-hoc signed and not notarized**; Gatekeeper warns on a first manual download.

## In-app updates

TokenMon updates itself from GitHub releases (`macos/rust/crates/tokenmon-macos/src/update.rs`).

**Check.** Every 6 hours while automatic checks are on (Settings), and on demand from the menu or Settings, the app GETs `https://api.github.com/repos/<owner>/<repo>/releases/latest`. A release is offered when its tag parses as a version newer than the running `CFBundleShortVersionString` and is not a prerelease. Only assets whose download URL is one of this repository's `github.com/<owner>/<repo>/releases/download/…` URLs are considered; the zip and pkg named `TokenMon-*` are preferred and dSYM archives are skipped.

**Download.** The zip is streamed over an ephemeral session whose redirects may only stay on this repository's release downloads or GitHub's asset hosts (`objects.githubusercontent.com`, `release-assets.githubusercontent.com`). It is capped at 80 MB while downloading and 256 MB extracted, and an archive containing a symbolic link is refused.

**Verify.** Before anything on disk changes:

1. **Digest** — the SHA-256 of the downloaded zip must equal the `sha256:` digest GitHub records for that asset. A release without a digest is not installed; the release page opens instead.
2. **Signature** — the app's code signature must validate (all architectures, strict, nested code) against the requirement `identifier "com.modelmonitor.app"`, plus `anchor apple generic` and the running app's Team ID when the running copy is Developer ID signed. Ad-hoc builds are checked against the identifier only.
3. **Bundle id** — `CFBundleIdentifier` must be `com.modelmonitor.app`.
4. **Version** — `CFBundleShortVersionString` must be strictly newer than the running version.
5. **Quarantine** — an ad-hoc build carrying `com.apple.quarantine` is refused, because Gatekeeper would block its relaunch. The download is written by TokenMon itself, which does not quarantine its files; the app never strips quarantine attributes.

The checks run on a staged copy (`.TokenMon-update-<uuid>.app`) placed next to the installed app.

**Swap.** The verified copy replaces the installed app with a single two renames (the old app is moved aside and put back if the second rename fails), so a failure at any step leaves the installed app untouched and running. TokenMon then relaunches the new copy once the old process has exited.

**Fallbacks.**

- The installed copy cannot replace itself (its folder is not writable, or macOS is running it from App Translocation): a translocated copy is asked to move into Applications; otherwise the release's `.pkg` is downloaded for the user to open, or the release page opens when there is none.
- The zip is missing, has no digest, or fails any check: the release page opens with the reason.

**Keychain prompt after an update.** Ad-hoc signed builds have no stable signing identity, so macOS treats each update as a new app and asks once whether it may read the TokenMon Keychain item. Choose **Always Allow**. Developer ID builds keep access across updates.

## Entitlements

The app is not App Sandbox-enabled (no entitlements), so the OpenCode local usage reader can read `~/.local/share/opencode/opencode.db` without a security-scoped file picker. It uses the hardened runtime, and ad-hoc signing for local builds without a Developer ID certificate.

## Gatekeeper check

```bash
spctl --assess --type execute -v "TokenMon.app"
stapler validate "TokenMon.app"
```
