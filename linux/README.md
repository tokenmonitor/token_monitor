# TokenMon for Linux

A system-tray usage monitor (Rust + Slint) for Ubuntu, Debian, Mint, Pop!_OS, Fedora, RHEL, Rocky, Alma,
openSUSE and Arch, on x86_64 and aarch64. It shares the crates in `common/` with the macOS and Windows apps.
Planning and progress: issue #94.

## Install

Download `tokenmon-linux-<version>-<arch>.tar.gz` from the
[`linux-v<version>` release](https://github.com/tokenmonitor/token_monitor/releases) and run its installer. One
tarball works on every supported distro.

```sh
tar -xzf tokenmon-linux-<version>-$(uname -m).tar.gz
sh tokenmon-linux-<version>-$(uname -m)/install.sh              # into ~/.local, no root
sudo sh tokenmon-linux-<version>-$(uname -m)/install.sh --system   # into /usr/local
```

`install.sh` also updates and uninstalls (POSIX sh, no dependencies beyond `curl` or `wget` for updates):

| Command | What it does |
| --- | --- |
| `install.sh` | Install into `~/.local` (as root: `/usr/local`). Then installs whatever the app needs at runtime (see below) and prints next steps. |
| `install.sh --system` | Install into `/usr/local`; re-runs itself through `sudo` only when the prefix is not writable. |
| `install.sh --update` | Look up the newest `linux-v*` release, download `tokenmon-linux-<v>-<arch>.tar.gz` and `SHA256SUMS`, verify SHA-256, then replace the files (new copies are written beside the old ones, renamed into place, and rolled back on any failure). Refuses a downgrade unless `--force`. Installed copies run it as `<prefix>/lib/tokenmon/install.sh`. |
| `install.sh --uninstall [--purge]` | Remove exactly the files in the install manifest. Settings and history stay unless `--purge`. |
| `--prefix DIR`, `--user` | Custom prefix; force a per-user install even as root. |
| `--yes` | No prompts, and never asks for a sudo password (used by the in-app updater). |
| `--dry-run` | Show what would happen; change nothing. |
| `--no-deps` | Skip the runtime-dependency setup. |
| `--check-deps` | Only print the dependency report and the command that would fix it; add `--install-deps` to run it. |
| `--to X.Y.Z`, `--force` | Pick a version for `--update`; allow downgrade, reinstall and an architecture mismatch. |
| `--version` | Print the installer version. |

Every run ends with a machine-readable line on stdout: `RESULT: ok <version>`, `RESULT: ok uninstalled` or
`RESULT: error <reason>` (exit status 0 only for `ok`). The in-app Update button runs
`install.sh --update --yes` and reads that line.

`TOKENMON_RELEASE_BASE_URL=http://host:port/dir` points `--update` at another release host that serves
`releases.json` (a GitHub-API-shaped list) and `download/<tag>/<file>`; the tests use it with a local
`python3 -m http.server`.

### What is installed

```
<prefix>/bin/tokenmon                              the tray app
<prefix>/lib/tokenmon/tokenmon-signin              WebKitGTK sign-in helper
<prefix>/lib/tokenmon/install.sh                   installer/updater/uninstaller (the app runs this)
<prefix>/share/applications/tokenmon.desktop       Exec is rewritten to the absolute path of bin/tokenmon
<prefix>/share/icons/hicolor/<size>/apps/tokenmon.png   16, 24, 32, 48, 64, 128, 256, 512
<prefix>/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml
<prefix>/share/doc/tokenmon/{LICENSE,README.md}
~/.local/share/tokenmon/install-manifest           (system installs: <prefix>/share/tokenmon/install-manifest)
```

The app finds the sign-in helper next to itself (`tokenmon-signin` in the same directory) or in
`../lib/tokenmon/` relative to its own executable, which is where both the tarball install and the `.deb`/`.rpm`
put it.

### Runtime dependencies and the tray

Installing is meant to work out of the box. After the files are in place (and after `--update`) the installer reads
`/etc/os-release` (`ID`, `ID_LIKE`), picks `apt`, `dnf`/`yum`, `zypper` or `pacman`, finds what is missing and
installs it with the first package your repositories offer (it asks the package manager, so no EPEL is needed):

* **fontconfig** (`libfontconfig1` on Debian/Ubuntu and openSUSE, `fontconfig` on Fedora/RHEL/Arch).
* **WebKitGTK** for the sign-in window, 4.1 preferred: `libwebkit2gtk-4.1-0` (Ubuntu 22.04+, Debian 12+), else
  `libwebkit2gtk-4.0-37` (Ubuntu 20.04, Debian 11); `webkit2gtk4.1` (Fedora, RHEL 10), else `webkit2gtk3`
  (RHEL/Rocky/Alma 8 and 9); `libwebkit2gtk-4_1-0`/`-4_0-37` on openSUSE; `webkit2gtk-4.1`/`webkit2gtk` on Arch.
* **A Secret Service provider**, only when none is installed: `gnome-keyring`, or KWallet on KDE.
* **On GNOME other than Ubuntu**, the `gnome-shell-extension-appindicator` package; the installer runs
  `gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com` for you when a session bus is reachable
  (log out and in once for the icon to appear).

How it gets the privileges: as root it just installs; with passwordless `sudo` it uses it; on a terminal with a
password-protected `sudo` it runs `sudo` once and `sudo` asks for the password; with `--yes` or without a terminal
(the in-app updater) it does not prompt and finishes the user-level install anyway, then prints one line with the
exact command to run once. `--update` never prompts: it installs newly required pieces only as root or with
passwordless `sudo`, otherwise it warns. A package that does not exist in your repositories, or a package manager
that fails, never fails the install; `RESULT: ok <version>` is still the last line. Without WebKitGTK you can still
use API keys or browser cookies.

### Where the sign-in key lives

The vault is always encrypted at rest (ChaCha20-Poly1305), never plaintext. The key comes from one of two places,
chosen once on the first sign-in and remembered in `vault.keysource` (mode 0600) next to the vault, so it never
changes afterwards:

* **The Secret Service keyring** (GNOME Keyring, KWallet, KeePassXC) when it is reachable and unlocked.
* **A machine key** otherwise (a bare window manager, a container, a minimal install): derived with HKDF-SHA256
  from `/etc/machine-id`, your numeric uid and a fixed application salt. No file holds the key. This has the same
  practical strength as Windows DPAPI user scope: any process running as your user on that machine can decrypt the
  vault, so it protects a copied or backed-up vault file, not a compromised session. A locked keyring is stronger,
  which is why it is preferred. A vault that chose the machine key stays on it even if a keyring appears later;
  one that chose the keyring keeps showing the keyring error if the keyring goes missing.

* **A tray host** (StatusNotifierItem), per desktop:

| Desktop | Tray |
| --- | --- |
| GNOME | Needs the AppIndicator extension. Ubuntu enables it by default. Fedora/RHEL: `sudo dnf install gnome-shell-extension-appindicator`; Debian: `sudo apt install gnome-shell-extension-appindicator`; then `gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com` and log out and in. Without it the app opens its panel as a normal window with a one-time hint. |
| KDE Plasma | Native. |
| Cinnamon | Native through the XApp Status applet. |
| Xfce | Status Tray / Notification Area plugin (older panels: `xfce4-statusnotifier-plugin`). |
| LXQt | Native (Status Notifier plugin). |
| MATE | Indicator applet on the panel. |
| Budgie | Status Notifier applet. |
| COSMIC | Native Status Area applet. |

## `.deb` and `.rpm`

Built from the same staged tree (`packaging/build-deb.sh`, `packaging/build-rpm.sh`, `dpkg-deb` and
`rpmbuild`, no hosted repositories): `tokenmon_<v>_{amd64,arm64}.deb` and
`tokenmon-<v>-1.{x86_64,aarch64}.rpm`. They install under `/usr`, depend on glibc 2.28, fontconfig, xkbcommon and a
WebKitGTK runtime (deb: `libwebkit2gtk-4.1-0 | libwebkit2gtk-4.0-37`; rpm: `(webkit2gtk4.1 or webkit2gtk3)`), so the
package manager pulls everything in; a keyring is recommended and the GNOME tray extension suggested. Packages never self-update; the app shows "update
available" and you upgrade with your package manager. Do not mix a package install with a tarball
`--system` install of the same prefix.

## Build

```sh
make -C linux help
make -C linux package     # build + tarball + SHA256SUMS (+ .deb/.rpm when dpkg-deb/rpmbuild exist)
make -C linux test        # packaging tests + shellcheck
make -C linux clippy
make -C linux install-local
```

Output goes to `target/linux-package/`. `ARCH=x86_64|aarch64` picks the CPU (default: this machine);
`SIGNIN=path/to/tokenmon-signin` adds the helper; `BIN=path/to/tokenmon` skips the build.

### glibc 2.28 baseline

`tokenmon` is linked with `cargo zigbuild --target <arch>-unknown-linux-gnu.2.28`, so it needs glibc 2.28 at
most and runs on RHEL/Rocky/Alma 8+, Ubuntu 20.04+ and Debian 11+. Slint's winit backend `dlopen`s X11,
Wayland, xkbcommon and fontconfig, so there are few link-time dependencies and the zig linker is enough. CI checks
the result with `linux/scripts/check-glibc.sh` (the highest `GLIBC_x.y` in `objdump -T` must be at most 2.28) and
runs the tarball on Rocky 8 and 9, Alma 9, Fedora, Debian 12 and Ubuntu 22.04/24.04.

`make package` uses zig automatically when `cargo-zigbuild` is installed (`cargo install cargo-zigbuild`, and
`pip install ziglang` or a zig on `PATH`); without it the build uses the host glibc and warns, which is fine for
development only. Fallback when zig does not work for a dependency: build in an old-glibc container, for example

```sh
docker run --rm -v "$PWD:/src" -w /src almalinux:8 sh -c \
  'dnf -y install gcc gcc-c++ make pkgconf-pkg-config fontconfig-devel libxkbcommon-devel openssl-devel curl \
   && curl -sSf https://sh.rustup.rs | sh -s -- -y && . ~/.cargo/env \
   && make -C linux package PORTABLE=0 BIN=/src/target/release/tokenmon'
```

### The sign-in helper

`tokenmon-signin` lives in `linux/crates/tokenmon-signin` with its own workspace and lockfile (wry/tao need
gtk 0.19, which cannot share a lockfile with the tray stack). It needs `libwebkit2gtk-4.1-dev`,
`libgtk-3-dev` and `libsoup-3.0-dev` (`linux/scripts/deps.sh helper`) and is built on ubuntu (glibc 2.35, since
WebKitGTK 4.1 needs a newer distro anyway) with `make -C linux build-signin`, then shipped in the same tarball.

## Release

Tag `linux-v<version>` (pushed by `make release` at the repository root; the version is the workspace version).
`.github/workflows/linux-release.yml` runs the Linux CI gates, builds x86_64 on `ubuntu-latest` and aarch64 on
`ubuntu-24.04-arm`, and creates a **draft** release with the two tarballs, the `.deb`/`.rpm` of each CPU and one
`SHA256SUMS`; `release.py` publishes it with `--latest=false` (the macOS updater reads `releases/latest`). See
`skills/tokenmon-release/SKILL.md`.

## Tests

* `packaging/tests/test_install.sh`: install, update (local http server as the release host), downgrade
  refusal, checksum failure, rollback on an unwritable target, manifest-driven uninstall, `--purge`, custom
  prefix, and the dependency report for Ubuntu, Mint, Fedora, Rocky, openSUSE and Arch fixtures. Runs on Linux and macOS.
* `packaging/tests/test_glibc_check.sh`: the symbol-version gate with a stub `objdump`.
* `packaging/tests/smoke-container.sh`: run by `linux-ci.yml` inside each distro image.
