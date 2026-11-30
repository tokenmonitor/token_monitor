# macOS

Two macOS apps live here while the Rust app replaces the Swift app ([plan](../plans/MACOS_RUST_PORT.md)). The Rust app is `TokenMon.app` with the Swift app's bundle identifier, so installing it replaces the Swift app and keeps its Keychain sign-ins and login item.

| Folder | App | Build and run |
|---|---|---|
| [`rust/`](rust/) | The macOS app (Rust + Slint), built on the shared code in [`common/`](../common/) like the Windows app | `make -C macos/rust help` |
| [`swift/`](swift/) | The Swift app, kept until it is archived (Swift, SwiftUI, AppKit, Xcode) | `make -C macos/swift help` |

The Swift app's development guide is [swift/docs/DEVELOPMENT.md](swift/docs/DEVELOPMENT.md). The Rust client follows the repository's Rust rules in [skills/tokenmon-rust-desktop](../skills/tokenmon-rust-desktop/SKILL.md).
