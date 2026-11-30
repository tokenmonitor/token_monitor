# macOS: one folder, then a complete Rust port

Status: approved 2026-11-29; phases 1 to 8 done on PR #90 (not merged); phase 9 open.

## Goal

The Rust client becomes the only macOS app. Until then, both apps live under `macos/`:

```
macos/
  swift/   the Swift app (today's macos/)
  rust/    the Rust client (today's macos-rust/)
```

The Swift app is archived once the Rust app has every feature it has and has shipped as the default for one release.

## Where things stand

The shared Rust crates define one interface per platform service. Windows implements all four; the macOS Rust client implements none of them yet:

| Service | Interface | Windows | macOS Rust today |
|---|---|---|---|
| Session encryption | `Encryptor` | `DpapiEncryptor` | `EphemeralEncryptor`, a new random key every launch |
| Sign-in | `WebAuthHost` | WebView2 host | none |
| Launch at login | `LoginItemService` | `RunKeyLoginItem` | `BetaLoginItem`, reports unavailable |
| Install updates | `UpdateInstaller` | MSI and zip installer | `BetaInstaller`, logs only |

The Rust client reads the Swift app's Keychain item (`com.modelmonitor.app.credentials` / `vault`, a plain generic password, `CredentialStore.swift`) on every launch, and imports the Swift usage history once. Its bundle id is `com.modelmonitor.app.rust`; the Swift app's is `com.modelmonitor.app`. Both target macOS 14. The Swift release job already signs with a Developer ID and notarizes (`.github/workflows/macos-installers.yml`); the Rust bundle is signed ad hoc (`bundle-rust-beta.sh`).

## Phase 1: one macOS folder

One PR that only moves files and fixes paths; no behaviour change.

- `git mv macos macos/swift` (through a temporary name) and `git mv macos-rust macos/rust`, so `git log --follow` keeps history.
- Update every path reference: root `Cargo.toml` (members and the sign-in probe exclude), root `Makefile`, `macos/rust/Makefile`, `macos/swift/project.yml` and the regenerated `TokenMon.xcodeproj`, `codecov.yml`, the workflows (`ci.yml`, `macos-installers.yml`, `macos-rust-installer.yml`, `build-installers.yml`, `release.yml`, `windows-parity.yml`), the actions (`macos-build-app`, `macos-pkg`, `macos-notarize`, `actions/README.md`), the parity and release scripts and their tests under `common/scripts/`, `README.md`, `CONTRIBUTING.md`, `docs/AUTH_AND_ENDPOINTS.md`, `windows/docs/spec/`, `skills/`, the PR template, and the Rust sources that name the folder.
- A new `macos/README.md` says which app is which and how to build each.
- Acceptance: `grep -rn "macos-rust"` finds nothing outside the changelog; the full local gate passes; the Swift tests pass with `xcodebuild`; every CI job passes; both installers build in CI.

## Phase 2: sessions the Rust app owns

- A `KeychainEncryptor` implements `Encryptor`. Its 32-byte key is in a generic password the Rust app creates (service `com.modelmonitor.app.rust.vault-key`, accessible after first unlock, this device only). It is created on first launch and reused afterwards.
- The Swift item is read only to seed an empty vault, once. A marker in the Rust app's support folder records that the seed ran. The Rust app never writes or deletes the Swift item, so the Swift app keeps working beside it.
- Signing out in the Rust app clears only its own vault.
- Tests: the key is created once and reused; sessions survive a restart; a missing or unreadable key clears the vault and asks for sign-in instead of failing; the Swift item is read at most once.

## Phase 3: signing and notarization

- The Rust bundle is signed in CI with the same Developer ID and Team ID as the Swift app, with the hardened runtime, and its pkg is notarized and stapled through the existing `macos-notarize` action.
- Local builds stay ad hoc; a Keychain prompt after each local rebuild is expected.
- Acceptance: `spctl --assess` accepts the installed app; after installing a signed build and choosing Always Allow once, an update to the next signed build shows no Keychain prompt.

## Phase 4: sign-in

- A WKWebView window implements `WebAuthHost` and is driven by the shared `SignInMachine`, as the WebView2 host is on Windows.
- Navigation follows only provider and identity hosts that match exactly or by domain suffix, as both other apps do.
- Every sign-in entry point works: the Settings provider rows, the Overview cards and the panel's sign-in buttons. OpenRouter keeps its API key field; Grokbot uses the Cursor sign-in.
- Tests: the shared sign-in tests run against the macOS host's navigation policy; a manual sign-in to each provider is recorded in the PR.

## Phase 5: launch at login

- `SMAppService.mainApp` implements `LoginItemService`: status, register, unregister, and the "needs approval in System Settings" state.
- Tests: the status mapping is unit tested; turning it on and off is checked by hand on an installed, signed build.

## Phase 6: updates

- A macOS `UpdateInstaller` does what `AppInstaller.swift` does: download the release zip with a size cap, match its SHA-256 to the release asset, check the code signature for the bundle id and Team ID, require a newer version, stage next to the installed app, swap in one replace, relaunch. It reuses the shared update checker and `tokenmon-platform::install::swap`.
- The release workflow publishes a Rust app zip beside the pkg.
- Tests: every refusal path (wrong hash, wrong signature, older version, too large, folder not writable) leaves the installed app untouched.

## Phase 7: feature audit

- A table of every Swift feature against the Rust client, from the Swift sources and tests, committed in `macos/rust/docs/`. Each gap is fixed or recorded as a decision.
- Checked by hand: light mode, clicks on the menu bar graph, every Settings control, a multi-day run, sleep and wake, a second display.
- The Settings restyle is checked on Windows.

## Phase 8: Rust becomes the default

- The release ships the Rust app as `TokenMon.pkg` and the website's macOS download points to it. The Swift pkg stays downloadable for that release.
- Upgraders keep their sign-ins, history, settings, provider order and launch at login setting. The first launch migrates any of these the Rust app does not already read.
- Acceptance: a Mac with the Swift app installed and signed in upgrades and sees the same providers, sign-ins and history with no new sign-in.

## Phase 9: archive the Swift app

After one release with Rust as the default and no regression that needs the Swift app:

- Tag the last Swift commit `swift-final`.
- Delete `macos/swift/`; the tag keeps it reachable.
- Remove the Swift CI jobs, coverage upload and release steps.
- Move the Windows parity check from the Swift tests to the Rust macOS tests.
- Move `macos/rust/` up to `macos/`.

## Decisions

1. **Bundle id.** The Rust app takes `com.modelmonitor.app` when it becomes the default. With the same Team ID, the Keychain item, preferences and login item carry over without prompts, and the Swift in-app updater accepts it, so Swift users update straight to Rust.
2. **Archive form.** The last Swift commit is tagged `swift-final` and `macos/swift/` is deleted; git keeps the history.
3. **Parity ledger.** When the Swift app is archived, the Windows parity check moves from the Swift tests to the Rust macOS tests (Phase 9).
4. **Data folder.** The Rust app keeps its own data folder, `~/Library/Application Support/com.modelmonitor.app`, and imports the Swift history and preferences once; some Swift history files are renamed on import, so the two apps do not share one folder.

## Order and size

Phases 1 to 8 land in PR #90, one commit per concern; the feature audit is `macos/rust/docs/SWIFT_FEATURE_AUDIT.md`. Phase 9, with the parity ledger change, is a separate PR after one release with Rust as the default.
