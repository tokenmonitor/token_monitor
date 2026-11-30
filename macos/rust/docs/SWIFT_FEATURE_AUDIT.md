# Swift feature audit

Every feature of the Swift app (`macos/swift/`) and where the Rust app (`macos/rust/`) provides it. Panels, providers, polling, history, alerts logic, Settings and the update checks are shared Rust code in `common/`, covered test for test by the parity ledger (`windows/docs/PARITY.md`); the rows below are the macOS integrations around them.

| Swift app | Rust app | Status |
|---|---|---|
| Menu bar status item, modes and provider bars (`MenuBarController`, `MenuBarStatusRenderer`) | `shell/status_item.rs`, `shell/appkit_status.rs`, `status_layout.rs` | Done; click rules unit tested |
| Dropdown panel under the status item (`MenuBarPanel`) | `shell/panel.rs`, `placement.rs` | Done; top edge pinned across resizes |
| Settings window (`PreferencesView`) | Shared Slint Settings, `panel_style::apply_settings` | Done |
| Dock icon while a window is open (`AppDelegate.revealWindow`) | `shell/dock.rs` | Done |
| Sessions in the login Keychain (`KeychainVault`) | `shell/keychain_mac.rs` over the shared `Vault` | Done; same item, attributes and JSON |
| Provider sign-in in WebKit (`UI/SignIn`) | `shell/webauth_mac.rs` with the shared `SignInMachine` | Done; needs a sign-in per provider by hand |
| Launch at login (`SMAppService.mainApp`) | `shell/login_item_mac.rs` | Done; status call checked live |
| Usage alerts (`ThresholdNotifier`) | `shell/notify_mac.rs` | Done; delivery needs a check by hand in a bundled build |
| Pause polling across sleep (`SystemWakeGate`) | `shell/power_mac.rs` with the shared gate | Done; needs a sleep and wake by hand |
| In-app updates (`AppInstaller`, `UpdateChecker`) | `update.rs` with the shared checker | Done; a built zip installs through the real `codesign` check |
| CSV and history export (`NSSavePanel`) | Shared `NativeSaveDialog` (`rfd`, `NSSavePanel`) | Done |
| Light and dark appearance | `chrome()` and `app_theme()` | Done; light mode needs a check by hand |
| Identity, icon, signing, notarization | `bundle.rs`, `scripts/bundle.sh`, `macos-rust-installer.yml` | Done; Developer ID signing runs only where the certificates are |
| Swift history and preferences on first run | `history_import.rs`, `prefs.rs` | Done; read only on the Swift side |

The Rust app adds a right-click menu on the status item (Settings, Check for Updates, Quit), shared with the Windows tray.

## Checks by hand before the Swift app is archived

- Sign in and out of each provider in the WebKit window.
- An alert notification appears once per threshold.
- Sleep and wake: polling pauses and resumes.
- Light mode, Settings on Windows after the restyle.
- A signed and notarized release: install the pkg, update from the previous release with both apps' updaters, launch at login.
