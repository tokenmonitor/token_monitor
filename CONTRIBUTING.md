# Contributing to TokenMon

Thanks for helping improve TokenMon. TokenMon is a menu bar / tray app written in Rust: the macOS app lives in `macos/rust/`, the Windows app in `windows/`, and the code they share in `common/`. Small, focused changes are easiest to review.

## Development setup

1. Install Rust with [rustup](https://rustup.rs/); the toolchain is pinned in `rust-toolchain.toml`.
2. Clone the repo and build.

```bash
git clone https://github.com/tokenmonitor/token_monitor.git
cd token_monitor
make -C macos/rust help      # macOS (needs macOS 14+ and the Xcode command line tools)
make -C windows help         # Windows
make -C common help          # shared crates (any OS)
```

`make -C macos/rust run` builds and launches the app; `make -C macos/rust run-mock` launches it against a local mock provider (no credentials, no Keychain).

## Before you open a PR

The Rust rules for the desktop clients are in [skills/tokenmon-rust-desktop](skills/tokenmon-rust-desktop/SKILL.md).

- Keep changes focused on one concern.
- Prefer clear commit messages that explain *why*.
- Run the checks CI runs:

```bash
make -C common lint test     # fmt, clippy -D warnings, tests of the shared crates
make -C macos/rust test      # macOS client (on macOS)
make -C windows lint test    # Windows client (on Windows)
python3 common/scripts/i18n/check.py --complete   # translation catalogs
```

- New user-visible text goes through `tr!` (Rust) or `@tr` (Slint) so it is translated; see `common/i18n/`.
- A behavior change in shared code (`common/`) applies to both apps; check both build.

## One version number

The macOS and Windows apps ship **one version**: `[workspace.package] version` in the root `Cargo.toml`, which every crate and the MSI inherit. `make release VERSION=X.Y.Z` bumps it, refreshes `Cargo.lock` and `common/fuzz/Cargo.lock`, tags and publishes (see [skills/tokenmon-release](skills/tokenmon-release/SKILL.md)).

## Pull requests

1. Branch from `master`.
2. Describe the problem and how you verified the fix.
3. Note any user-facing behavior changes (menu bar, sign-in, privacy).
4. Do not commit secrets, signing certificates, provisioning profiles, or personal session cookies.

## Scope notes

- TokenMon is an **unofficial** client. It uses authenticated provider web surfaces (grok.com, cursor.com, opencode.ai, claude.ai, chatgpt.com) that can change without notice.
- Avoid scraping that violates a provider's terms; prefer the existing auth + endpoint approach documented in `docs/AUTH_AND_ENDPOINTS.md`.
- Do not add telemetry or third-party analytics without discussion.

## Code of conduct

By participating, you agree to uphold our [Code of Conduct](CODE_OF_CONDUCT.md).
