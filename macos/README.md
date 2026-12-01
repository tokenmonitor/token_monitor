# macOS

The macOS app is Rust + Slint, built on the shared code in [`common/`](../common/) like the Windows app. It is `TokenMon.app` and keeps the bundle identifier of earlier releases, so it updates in place and keeps its Keychain sign-ins and login item.

| Folder | App | Build and run |
|---|---|---|
| [`rust/`](rust/) | The macOS app | `make -C macos/rust help` |

The client follows the repository's Rust rules in [skills/tokenmon-rust-desktop](../skills/tokenmon-rust-desktop/SKILL.md). Signing, notarization and in-app updates are described in [rust/docs/NOTARIZATION.md](rust/docs/NOTARIZATION.md).
