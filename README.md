# TokenMon

<p align="center">
  <img src="docs/tokenmon-logo.png" alt="TokenMon" width="280">
</p>

TokenMon is a menu bar / tray app that shows how much of your AI usage allowances you have used, across the coding assistants, chat subscriptions and model APIs you connect, in real time. The macOS, Windows and Linux apps are Rust and share one backend. See [Repository layout](#repository-layout) for which folder is which.

[![Platform](https://img.shields.io/badge/platform-macOS%2014%2B%20%7C%20Windows%2010%2B%20%7C%20Linux-blue)](https://github.com/tokenmonitor/token_monitor)
[![Rust](https://img.shields.io/badge/Rust-2024-orange)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![CI](https://github.com/tokenmonitor/token_monitor/actions/workflows/ci.yml/badge.svg)](https://github.com/tokenmonitor/token_monitor/actions/workflows/ci.yml)

## Overview

Every AI service meters usage its own way: rolling session windows, weekly pools, monthly billing cycles, credit balances, spending caps. TokenMon reads each connected service's own figures and shows them side by side, so you can see at a glance how much headroom you have and when each pool resets.

The menu bar shows a compact used percentage (and optional usage bar) per provider. The dropdown has one tab per provider, with its pools, product or model breakdown and a daily chart, plus an **Overview** tab that puts every connected provider on one hourly chart. Sign in once per provider; TokenMon polls that provider's authenticated endpoints, reads local usage logs where a tool keeps them, and keeps a local history for the daily charts.

Providers plug into one contract (session, usage client, poller, panel), so support for another assistant or model API is added in one crate plus a registry entry; see [Adding a provider](#adding-a-provider).

## Supported providers

| Provider | Usage pools surfaced | Daily Budget basis |
|----------|----------------------|--------------------|
| **ChatGPT (Codex)** | 5-hour primary + weekly secondary pool | Weekly window |
| **Claude** | 5-hour session + weekly (7-day) pool; Claude Code tokens and API-rate spend for this month and all time, by model, read from local logs (shown signed in or not) | Weekly window |
| **Cursor** | Monthly billing cycle (usage-summary %) | Monthly billing cycle |
| **Gemini** | Per model group (Gemini, Claude and GPT), a 5-hour and a weekly window each, read from the Antigravity CLI | Each group's weekly window |
| **Grokbot** | Weekly Bot allowance, anchored to the plan's own reset instant | Weekly window |
| **OpenCode Go** | 5-hour + weekly + monthly limits (console); local estimate when signed out | Weekly + subscription-month sections |
| **OpenRouter** | Account credits (management key) or per-key spending cap with provider-declared reset window | Key reset window or account balance |
| **SuperGrok** | Rolling weekly pool ending at the provider's reset instant; per-product breakdown (Chat, Build, API, Imagine, …) | Billing-period week (`100/7` per day) |

Each Daily Budget chart has seven bars, and the first bar is the first day of the provider's allowance window; a monthly plan pages from its billing date (days 1 to 7, 8 to 14, and so on). On the day a weekly window resets, until it does, the bars end on today and begin a day later, so they add up to less than the pool used. The arrows move one page at a time. **Usage** shows what was used and leaves the days still to come empty. **Forecast** pours any overspend (the pool used beyond the allowance earned before today, plus anything today uses beyond its own allowance) into the days still to come, last day first, and then into today: yellow where a day is partly used up, red where nothing is left, with the share already used up by earlier days under each bar (`0%` in grey for a clear day). Today keeps its own use in front of that share and its own use as its label. On the last day of the period the pace line says how much is left before the reset. The pace line is red over pace, orange with under a fifth of a day's allowance to spare and green otherwise; a line saying what is left before the reset is never red. A reported zero appears as `0%`. OpenRouter keeps the UTC date labels supplied by its API.

The allowance and pace still follow each provider's reset time or billing cycle. When required reset metadata is missing, the affected section waits for the next complete refresh. OpenRouter credits and key caps that never reset show daily shares of the balance without a pace line.

## Features

| Area | Details |
|------|---------|
| **Menu bar** | Compact status: provider icon, used %, optional filling usage bar per provider; click a provider's bar to open its tab |
| **Dropdown** | Per-provider panel headed by its usage pool (hourly, weekly, monthly or mixed), with used / remaining, breakdown by product, window or model, a daily chart and the reset time |
| **Overview tab** | Every connected provider on one hourly chart; arrows step back through the last 30 days |
| **Daily Budget** | Seven bars from the first day of the provider's window, with pace based on its own allowance; Usage and Forecast views |
| **Saved resets** | ChatGPT (Codex), Claude and SuperGrok let an account save usage-limit resets to spend later. When the account has any, a pill beside the sign-out button shows how many; for Claude and SuperGrok, hovering it shows when the next one expires. Resets are spent in the provider's own app, never from TokenMon |
| **Auth** | Guided sign-in per provider in an isolated web view that closes itself once you're signed in; API-key providers connect in Settings. Credentials are kept in the macOS Keychain. Signing out keeps the local history for when the same account signs back in |
| **Polling** | Faster refresh while the menu is open, slower when idle; providers that are hidden and unwatched do not poll; failed refreshes back off and retry |
| **History** | Daily usage kept on this Mac for the charts; SuperGrok snapshots export as CSV or JSON |
| **Alerts** | Optional notification when a provider's usage crosses a threshold; choose the threshold and which providers it watches in Settings › General (off by default) |
| **Settings** | Four tabs: General (language, launch at login, updates, refresh intervals, alerts), Providers (tab order and menu bar graphs), Accounts (sign-in for each provider), and Data (product categories, export) |
| **Updates** | On macOS the "Update available" pill installs the release in place after verifying it (see [macos/docs/NOTARIZATION.md](macos/docs/NOTARIZATION.md#in-app-updates)) and opens the download page if that fails. On Windows and Linux it opens the [download page](https://tokenmon.xyz/download.html), and Settings offers a verified in-place install |
| **Agent app** | No Dock icon by default (`LSUIElement`) |

## Requirements

- macOS 14 Sonoma or later, Windows 10/11, or Linux on x86_64 or aarch64 (glibc 2.28 or newer: Ubuntu, Debian, Mint, Pop!_OS, Fedora, RHEL, Rocky, Alma, openSUSE, Arch). On GNOME the tray needs the AppIndicator extension; see [linux/README.md](linux/README.md)
- A signed-in account for at least one supported provider

## Getting started

Download the installer for your system from the [download page](https://tokenmon.xyz/download.html) or from the latest [GitHub release](https://github.com/tokenmonitor/token_monitor/releases), then:

1. Click the menu bar (macOS) or tray (Windows, Linux) icon and pick a provider from the switcher (or start on **Overview**)
2. Choose **Sign In…** and complete the login on that provider's own page
3. The window finishes on its own once you're back on the provider page, shows **"Signed in as …"**, and closes. If it lingers, choose **Finish Sign-In**; use **Back** or **Close popup** to leave an OAuth popup.
4. Usage appears after the first refresh; repeat for any other providers you want to track

The language follows your system and can be changed live in **Settings › General**.

## Build from source

Install Rust with [rustup](https://rustup.rs/) (the toolchain is pinned in `rust-toolchain.toml`), then:

```bash
git clone https://github.com/tokenmonitor/token_monitor.git
cd token_monitor
make -C macos run        # macOS: build and launch (needs the Xcode command line tools)
make -C windows run      # Windows
make -C linux build      # Linux: release build (see linux/README.md for the build dependencies)
make -C macos help       # every target
```

### Signing & distribution

`make -C macos build` signs with a **Developer ID Application** certificate from your keychain when there is one, else ad hoc. `make -C macos dist` also builds the `.pkg` and the update `.zip`. For notarization see [macos/docs/NOTARIZATION.md](macos/docs/NOTARIZATION.md).

## Repository layout

One repository, three apps. All are Rust and share one backend in `common/`.

| Folder | What | Build and test with |
|---|---|---|
| `macos/` | The macOS app (Rust + Slint, AppKit and WebKit adapters); `TokenMon.app` (bundle id `com.modelmonitor.app`) | `make -C macos <target>` |
| `windows/` | The Windows app (Rust + Slint): tray shell, Win32 adapters, MSI | `make -C windows <target>` |
| `linux/` | The Linux app (Rust + Slint): SNI tray, GTK/WebKitGTK sign-in helper, Secret Service key store, tarball/`.deb`/`.rpm` and `install.sh` | `make -C linux <target>` |
| `common/` | Shared Rust: core, the eight providers, UI kit, platform traits, app library, fuzzing, CI scripts | `make -C common <target>` |
| `skills/` | Engineering skills for agents and contributors | |
| `docs/`, `plans/` | Architecture, auth/endpoints; open plans (index: `plans/OPEN_WORK.md`) | |

The Rust crates form one Cargo workspace at the repository root (`Cargo.toml`), so `cargo` works from any folder.

### Rust Makefiles (common, windows, macos, linux)

Run each as `make -C <folder> <target>` from the repository root. The gate before any push is `make -C common clippy` (fmt, then clippy with `-D warnings`, fuzz harnesses included), then `cargo test --workspace`.

| Folder | Targets |
|---|---|
| `common/` | `help`, `test`, `clippy`, `lint`, `fmt`, `fuzz-check`, `coverage` |
| `windows/` | the same, plus `build`, `release`, `run`, `run-debug`, `smoke`, `xcheck` (lint Windows code from macOS/Linux), `tools`, `installer` (MSI), `zip`, `dist`, `install`, `uninstall`, `clean`, `distclean`. Targets marked `[W]` need a Windows host. See [windows/README.md](windows/README.md) |
| `macos/` | `build` (`TokenMon.app` into `target/macos/`, Developer ID signed when an identity is in the keychain, else ad hoc), `run` (real mode; an ad-hoc build asks once for Keychain access), `run-mock` (local mock OpenRouter, no credentials), `stop`, `test`, `pkg`, `zip` (the update zip), `dist` (both), `clean` |
| `linux/` | `build` (release build, glibc 2.28 baseline with cargo-zigbuild), `build-signin` (WebKitGTK sign-in helper), `package` (tar.gz + SHA256SUMS, plus `.deb`/`.rpm` when the tools exist), `test` (packaging tests), `clippy`, `install-local`, `clean`. See [linux/README.md](linux/README.md) |

`make -C <folder> help` lists the targets of any folder.

### Releasing

The root `Makefile` runs the whole release: `make release VERSION=1.15.0` bumps the version, tags `v1.15.0`, `windows-v1.15.0` and `linux-v1.15.0`, lets CI build the macOS pkg, the Windows MSI and the Linux tarballs, .deb and .rpm, publishes them on GitHub and checks the website's download buttons. `make installers` builds both in CI without publishing. See [skills/tokenmon-release/SKILL.md](skills/tokenmon-release/SKILL.md).

## Adding a provider

Each provider is a crate, `common/crates/tokenmon-provider-<name>/`, and implements the same pieces:

1. **Session**: cookie sign-in (an isolated web view) or a key-based session like OpenRouter's.
2. **Client and models**: fetches and parses the provider's usage into a snapshot.
3. **Poller**: runs the fetch through the shared refresh path and reports its headline percentage, reset instant and account for the menu bar and alerts.
4. **Panel**: the dropdown tab, in `tokenmon-ui`.

Then register the provider in `tokenmon-app` (name, accent colour, whether it has a menu-bar graph) and add its card to the Overview. Tests go in the crate's `tests/` folder. See [skills/tokenmon-rust-desktop](skills/tokenmon-rust-desktop/SKILL.md).

## Privacy

- **Credentials** (session cookies and API keys) are stored in the **macOS login Keychain** (one item: service `com.modelmonitor.app.credentials`, account `vault`; this device only, never synced). Account emails and workspace ids stay in user-only files (mode `0600`) under `~/Library/Application Support/TokenMon/`. TokenMon never stores credentials unencrypted: if the Keychain refuses a sign-in, the sign-in fails instead of falling back to a file. Credentials an older version left as files in that folder are moved into the Keychain at launch, and the files deleted; if the Keychain refuses them, the files are still deleted and you sign in again.
- **Keychain prompts after updates.** Release builds are ad-hoc signed, so after each update macOS asks once whether the new TokenMon may read its Keychain item. Choose **Always Allow** to keep it from asking again until the next update.
- **Network access** is limited to:
  - each connected provider's own hosts, for usage and sign-in (listed per provider in [docs/AUTH_AND_ENDPOINTS.md](docs/AUTH_AND_ENDPOINTS.md)), plus the identity pages a provider's sign-in redirects to;
  - GitHub, for update checks and downloads: `api.github.com`, `github.com`, and its release-asset hosts `objects.githubusercontent.com` / `release-assets.githubusercontent.com`. Turn off automatic checks in Settings to stop these.
- **Local files read**, always read-only, where a provider's tool keeps usage on this Mac:

  | Provider | File | Used for |
  |----------|------|----------|
  | OpenCode | `~/.local/share/opencode/opencode.db` | Cost and activity estimates |
  | Claude | Claude Code's session logs (`~/.claude/projects`, `~/.config/claude/projects`, or each `CLAUDE_CONFIG_DIR`) | Token counts; daily per-model totals are saved under Application Support so all-time totals outlast Claude Code's log cleanup |

- **Settings → Data → Usage Breakdown** shows UTC daily, Monday-week and monthly trends and top models for Claude Code, OpenCode, Cursor and OpenRouter (when activity is available). Export all recorded days as CSV or JSON. The local file `token-history-v1.json` keeps the highest observed count per day, provider and model across restarts and sign-outs. Totals combine sources, so overlapping services can count the same request. Missing periods are omitted. SuperGrok quota snapshots keep their own export.
- **Local history** (daily usage, the Overview chart's days, SuperGrok snapshots) is saved as files under `~/Library/Application Support/TokenMon/`. It stays on this computer unless you opt in to the global leaderboard below. No third-party telemetry.
- **Global leaderboard (optional, off by default).** Join the leaderboard from [tokenmon.xyz/leaderboard](https://tokenmon.xyz/leaderboard) with TokenMon running, including today's usage if you choose, or turn it on in Settings → Data, which starts the next UTC day. TokenMon then sends changed daily totals hourly by default. Choose 15 or 30 minutes for more frequent updates. You can set a public nickname in Settings or request one on the leaderboard and confirm it in TokenMon. Your model mix is public only if you turn on Show my model mix. Reports include token counts by provider and model, app version, platform, a timestamp and a persistent Ed25519 public ID. Other people can link your public totals over time. Unknown models are grouped as `other`. Reports exclude prompts, paths, project names, credentials and email addresses.
- **Leaderboard keys.** The signing key lives in the local vault. Save Key creates an unencrypted backup, so keep that file private. Import or rotate a key in Settings → Data. Turning off reporting stops future submissions. It does not erase earlier reports. See [reporting details](docs/AUTH_AND_ENDPOINTS.md#public-leaderboard).
- **Gemini** is read from the Antigravity CLI on your computer (`agy usage --json`): TokenMon never sees a Google credential.
- Provider responses are never cached to disk, and provider cookies never enter a shared cookie jar.
- The app is **not sandboxed** (needed to read local usage logs and databases).

## Documentation

| Doc | Contents |
|-----|----------|
| [docs/AUTH_AND_ENDPOINTS.md](docs/AUTH_AND_ENDPOINTS.md) | Auth model, endpoints, usage-window limitations |
| [macos/docs/NOTARIZATION.md](macos/docs/NOTARIZATION.md) | Developer ID signing, notarization and in-app updates |
| [windows/README.md](windows/README.md) | Windows app: build, run, installer |
| [linux/README.md](linux/README.md) | Linux app: install, update, uninstall, desktops and distros, troubleshooting |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How to develop and open PRs |
| [SECURITY.md](SECURITY.md) | How to report vulnerabilities |

## Distribution

For a signed, notarized release build, see [macos/docs/NOTARIZATION.md](macos/docs/NOTARIZATION.md) and `macos/scripts/notarize.sh`.

## Notes on usage windows

Each provider defines its own consumption pool: a rolling session window, a weekly pool, a monthly billing cycle, stacked limits, or credits with a spending cap. The [Supported providers](#supported-providers) table lists what each one exposes. Daily Budget charts always pace against the same pool the provider reports: the bars are shaped by local history while the consumed % comes straight from the provider snapshot.

If a payload arrives without the reset metadata that defines the current pool, the affected chart or pace caption is withheld until the next complete refresh. Where a provider exposes several pools, each gets its own Daily Budget section paced to its matching pool.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug reports and pull requests are welcome.

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

This project is licensed under the [MIT License](LICENSE).
