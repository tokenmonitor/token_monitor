# macOS

The macOS app is Rust + Slint, built on the shared code in [`common/`](../common/) like the Windows app. It is `TokenMon.app` and keeps the bundle identifier of earlier releases, so it updates in place and keeps its Keychain sign-ins and login item.

| Folder | What |
|---|---|
| [`crates/`](crates/) | The macOS crates (`tokenmon-macos`: AppKit and WebKit adapters, status item, bundle, updater) |
| [`scripts/`](scripts/) | App bundle, signing, notarization and benchmark scripts |
| [`docs/`](docs/) | Notarization and in-app updates, the original spike report |

Build and run with `make -C macos help`. The client follows the repository's Rust rules in [skills/tokenmon-rust-desktop](../skills/tokenmon-rust-desktop/SKILL.md).
