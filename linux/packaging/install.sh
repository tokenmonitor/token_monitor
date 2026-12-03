#!/bin/sh
# TokenMon installer for Linux: install, update and uninstall in one script.
#
#   sh install.sh                  install into ~/.local (as root: /usr/local)
#   sh install.sh --system         install into /usr/local (uses sudo when needed)
#   sh install.sh --update         fetch the latest linux-v* release, verify, replace
#   sh install.sh --uninstall      remove what this script installed (keeps user data)
#   sh install.sh --check-deps     only report runtime dependencies (add --install-deps to fix)
#
# After installing (and updating) it also sets up what TokenMon needs at runtime
# (fontconfig, a WebKitGTK runtime, a keyring, the GNOME tray extension) through
# the distro package manager when it can do so without a surprise; --no-deps skips.
#
# Options: --prefix DIR  --user  --system  --update  --uninstall  --purge
#          --force  --yes  --dry-run  --no-deps  --install-deps  --check-deps
#          --to VERSION  --version  --help
#
# The same script ships inside every tokenmon-linux-<version>-<arch>.tar.gz
# (next to bin/, lib/ and share/) and is copied to <prefix>/lib/tokenmon/
# install.sh, which is what the in-app updater runs: `install.sh --update --yes`.
# Run without a payload next to it (for instance piped from curl) it fetches
# the latest release instead.
#
# Environment: PREFIX (install prefix), TOKENMON_RELEASE_BASE_URL (release host
# for --update; see latest_tag below), TOKENMON_ARCH, TOKENMON_OS_RELEASE,
# TOKENMON_DEPS_PROBE=none (pretend no optional library is present; tests).
#
# Machine-readable: the last line on stdout is `RESULT: ok <version>` (or
# `RESULT: ok uninstalled`, or `RESULT: error <reason>`); the exit status is 0
# only for ok. POSIX sh; no bashisms, no GNU-only flags.

set -u

INSTALLER_VERSION="@VERSION@"
REPO="tokenmonitor/token_monitor"
APP="tokenmon"
MODE_DEFAULT=""        # user | system, resolved in resolve_mode
ACTION="install"       # install | update | uninstall | check-deps
YES=0
DRY=0
FORCE=0
NO_DEPS=0
INSTALL_DEPS=0
PURGE=0
TARGET_VERSION=""
PREFIX="${PREFIX:-}"
WORK=""

say() { printf '%s\n' "$*"; }
warn() { printf 'install.sh: %s\n' "$*" >&2; }
die() {
  warn "$*"
  printf 'RESULT: error %s\n' "$*"
  exit 1
}
dry() { [ "$DRY" -eq 1 ]; }

# shellcheck disable=SC2329
cleanup() {
  if [ -n "$WORK" ] && [ -d "$WORK" ]; then
    rm -rf "${WORK:?}"
  fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

usage() {
  sed -n '2,31p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//'
}

# ---------------------------------------------------------------- arguments

while [ $# -gt 0 ]; do
  case "$1" in
    --system) MODE_DEFAULT=system ;;
    --user) MODE_DEFAULT=user ;;
    --prefix)
      [ $# -ge 2 ] || die "--prefix needs a directory"
      PREFIX="$2"
      shift
      ;;
    --prefix=*) PREFIX="${1#--prefix=}" ;;
    --update) ACTION=update ;;
    --uninstall) ACTION=uninstall ;;
    --check-deps) ACTION=check-deps ;;
    --purge) PURGE=1 ;;
    --force) FORCE=1 ;;
    --yes | -y) YES=1 ;;
    --dry-run | -n) DRY=1 ;;
    --no-deps) NO_DEPS=1 ;;
    --install-deps) INSTALL_DEPS=1 ;;
    --to)
      [ $# -ge 2 ] || die "--to needs a version"
      TARGET_VERSION="$2"
      shift
      ;;
    --to=*) TARGET_VERSION="${1#--to=}" ;;
    --version)
      INSTALLER_SHOW=1
      ;;
    --help | -h)
      usage
      exit 0
      ;;
    *) die "unknown option: $1 (try --help)" ;;
  esac
  shift
done

# ------------------------------------------------------------------ helpers

have() { command -v "$1" >/dev/null 2>&1; }

is_root() { [ "$(id -u 2>/dev/null || echo 1)" = 0 ]; }

ask() {
  # ask "question": 0 for yes. --yes answers yes; no terminal answers no.
  [ "$YES" -eq 1 ] && return 0
  [ -t 0 ] || return 1
  printf '%s [y/N] ' "$1"
  read -r ans || return 1
  case "$ans" in y | Y | yes | YES) return 0 ;; *) return 1 ;; esac
}

normalize_arch() {
  case "$1" in
    x86_64 | amd64) echo x86_64 ;;
    aarch64 | arm64) echo aarch64 ;;
    *) echo "$1" ;;
  esac
}

# version_gt A B: 0 when A is a higher X.Y.Z than B (missing parts are 0).
version_gt() {
  _a="${1%%[-+]*}"
  _b="${2%%[-+]*}"
  _i=1
  while [ "$_i" -le 3 ]; do
    _x=$(printf '%s' "$_a" | cut -d. -f"$_i")
    _y=$(printf '%s' "$_b" | cut -d. -f"$_i")
    _x=${_x:-0}
    _y=${_y:-0}
    [ "$_x" -gt "$_y" ] 2>/dev/null && return 0
    [ "$_x" -lt "$_y" ] 2>/dev/null && return 1
    _i=$((_i + 1))
  done
  return 1
}

valid_version() {
  case "$1" in
    "" | *[!0-9.]*) return 1 ;;
    [0-9]*.[0-9]*.[0-9]*) return 0 ;;
    *) return 1 ;;
  esac
}

sha256_of() {
  if have sha256sum; then
    sha256sum "$1" | cut -d' ' -f1
  elif have shasum; then
    shasum -a 256 "$1" | cut -d' ' -f1
  elif have openssl; then
    openssl dgst -sha256 "$1" | sed 's/^.*= //'
  else
    die "no sha256sum, shasum or openssl to verify the download"
  fi
}

fetch() {
  # fetch URL DEST
  if have curl; then
    curl -fsSL --retry 2 --connect-timeout 15 -o "$2" "$1" || return 1
  elif have wget; then
    wget -q -O "$2" "$1" || return 1
  else
    die "need curl or wget to download updates"
  fi
}

# ------------------------------------------------------------ mode / prefix

HOME_DIR="${HOME:-}"
data_home() { printf '%s' "${XDG_DATA_HOME:-$HOME_DIR/.local/share}"; }
config_home() { printf '%s' "${XDG_CONFIG_HOME:-$HOME_DIR/.config}"; }
state_home() { printf '%s' "${XDG_STATE_HOME:-$HOME_DIR/.local/state}"; }

# manifest_path MODE PREFIX: user installs keep the manifest with the user's
# data, system installs under their prefix.
manifest_path() {
  if [ "$1" = system ]; then
    printf '%s/share/tokenmon/install-manifest' "$2"
  else
    printf '%s/tokenmon/install-manifest' "$(data_home)"
  fi
}

resolve_mode() {
  MODE="$MODE_DEFAULT"
  if [ -z "$MODE" ]; then
    if [ "$ACTION" = update ] || [ "$ACTION" = uninstall ]; then
      # Act on whatever is installed; a user install wins when both exist.
      if [ -f "$(manifest_path user "")" ]; then
        MODE=user
      elif [ -f "$(manifest_path system "${PREFIX:-/usr/local}")" ]; then
        MODE=system
      elif is_root; then
        MODE=system
      else
        MODE=user
      fi
    elif is_root; then
      MODE=system
    else
      MODE=user
    fi
  fi
  if [ "$MODE" = system ]; then
    PREFIX="${PREFIX:-/usr/local}"
  else
    [ -n "$HOME_DIR" ] || die "HOME is not set"
    MANIFEST="$(manifest_path user "")"
    if [ -z "$PREFIX" ] && [ -f "$MANIFEST" ]; then
      # An update or uninstall finds a custom --prefix install by itself.
      PREFIX=$(sed -n 's/^prefix=//p' "$MANIFEST" | head -n 1)
    fi
    PREFIX="${PREFIX:-$HOME_DIR/.local}"
  fi
  case "$PREFIX" in /*) ;; *) die "the prefix must be an absolute path: $PREFIX" ;; esac
  MANIFEST="$(manifest_path "$MODE" "$PREFIX")"
}

# Root-only work: re-run this script through sudo when not root and the
# prefix is not writable. Never loops: the child is root.
ensure_writable() {
  [ "$MODE" = system ] || return 0
  is_root && return 0
  dry && return 0
  if [ -w "$PREFIX" ] && [ -w "$PREFIX/bin" ]; then
    return 0
  fi
  have sudo || die "root is needed to write $PREFIX; run as root (sudo not found)"
  case "$0" in
    */*) ;;
    *) die "root is needed to write $PREFIX; save the script to a file and run it with sudo" ;;
  esac
  say "Needs root for $PREFIX; running through sudo."
  set -- --system --prefix "$PREFIX"
  case "$ACTION" in update) set -- "$@" --update ;; uninstall) set -- "$@" --uninstall ;; esac
  [ "$YES" -eq 1 ] && set -- "$@" --yes
  [ "$FORCE" -eq 1 ] && set -- "$@" --force
  [ "$NO_DEPS" -eq 1 ] && set -- "$@" --no-deps
  [ "$INSTALL_DEPS" -eq 1 ] && set -- "$@" --install-deps
  [ "$PURGE" -eq 1 ] && set -- "$@" --purge
  [ -n "$TARGET_VERSION" ] && set -- "$@" --to "$TARGET_VERSION"
  _sudo="sudo"
  [ "$YES" -eq 1 ] && _sudo="sudo -n"
  if [ -n "${TOKENMON_RELEASE_BASE_URL:-}" ]; then
    # shellcheck disable=SC2086
    exec $_sudo env "TOKENMON_RELEASE_BASE_URL=$TOKENMON_RELEASE_BASE_URL" sh "$0" "$@"
  fi
  # shellcheck disable=SC2086
  exec $_sudo sh "$0" "$@"
}

# ---------------------------------------------------------------- manifest

# manifest_value KEY: first KEY=value line of the current manifest.
manifest_value() {
  [ -f "$MANIFEST" ] || return 0
  sed -n "s/^$1=//p" "$MANIFEST" | head -n 1
}

installed_version() { manifest_value version; }

# --------------------------------------------------------- desktop checks

read_os_release() {
  OS_ID=""
  OS_LIKE=""
  OS_NAME=""
  _f="${TOKENMON_OS_RELEASE:-/etc/os-release}"
  [ -r "$_f" ] || _f=/usr/lib/os-release
  [ -r "$_f" ] || return 0
  OS_ID=$(sed -n 's/^ID=//p' "$_f" | head -n 1 | tr -d "\"'" | tr '[:upper:]' '[:lower:]')
  OS_LIKE=$(sed -n 's/^ID_LIKE=//p' "$_f" | head -n 1 | tr -d "\"'" | tr '[:upper:]' '[:lower:]')
  OS_NAME=$(sed -n 's/^PRETTY_NAME=//p' "$_f" | head -n 1 | tr -d "\"'")
}

# family: debian | rhel | suse | arch | unknown
distro_family() {
  for _w in $OS_ID $OS_LIKE; do
    case "$_w" in
      debian | ubuntu | linuxmint | pop | elementary | raspbian | neon) echo debian; return ;;
      rhel | fedora | centos | rocky | almalinux | ol | amzn | scientific) echo rhel; return ;;
      suse | opensuse* | sles | sled) echo suse; return ;;
      arch | manjaro | endeavouros | cachyos) echo arch; return ;;
    esac
  done
  echo unknown
}

pkg_manager() {
  case "$1" in
    debian) have apt-get && echo apt ;;
    rhel)
      if have dnf; then echo dnf; elif have yum; then echo yum; fi
      ;;
    suse) have zypper && echo zypper ;;
    arch) have pacman && echo pacman ;;
  esac
  return 0
}

# pkg_install_cmd MANAGER PACKAGES...
pkg_install_cmd() {
  _m="$1"
  shift
  case "$_m" in
    apt) echo "apt-get install -y $*" ;;
    dnf) echo "dnf install -y $*" ;;
    yum) echo "yum install -y $*" ;;
    zypper) echo "zypper --non-interactive install $*" ;;
    pacman) echo "pacman -S --needed --noconfirm $*" ;;
  esac
}

probing() { [ "${TOKENMON_DEPS_PROBE:-}" != none ]; }

have_lib() {
  probing || return 1
  if have ldconfig || [ -x /sbin/ldconfig ]; then
    ( ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null ) | grep -q "$1" && return 0
  fi
  for _d in /usr/lib /usr/lib64 /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu /lib64; do
    ls "$_d"/"$1"* >/dev/null 2>&1 && return 0
  done
  return 1
}

have_prog() {
  probing || return 1
  for _p in "$@"; do
    have "$_p" && return 0
    for _d in /usr/bin/gnome-keyring-daemon /usr/lib/gnome-keyring /usr/libexec /usr/lib/kf5 /usr/lib/kf6; do
      [ -x "$_d/$_p" ] && return 0
    done
  done
  return 1
}

# ---------------------------------------------------- runtime dependencies
#
# Pieces (all best effort; a missing optional piece never fails the install):
#   fontconfig    the font runtime the UI loads
#   webkit        a WebKitGTK runtime for the sign-in window (4.1 preferred,
#                 4.0 where the distro has no 4.1: Ubuntu 20.04, Debian 11,
#                 RHEL/Rocky/Alma 8 and 9; EPEL is not needed)
#   keyring       a Secret Service provider, only when none is installed
#   appindicator  the GNOME Shell tray extension, on GNOME other than Ubuntu
#                 (Ubuntu ships and enables it)
# TOKENMON_DEPS_HAVE="fontconfig webkit ..." names the pieces a test treats as
# present when TOKENMON_DEPS_PROBE=none.

APPINDICATOR_UUID="appindicatorsupport@rgcjonas.gmail.com"

have_piece() {
  if ! probing; then
    case " ${TOKENMON_DEPS_HAVE:-} " in *" $1 "*) return 0 ;; esac
    return 1
  fi
  case "$1" in
    fontconfig) have_lib libfontconfig.so ;;
    webkit) have_lib libwebkit2gtk-4.1 || have_lib libwebkit2gtk-4.0 ;;
    keyring) have_prog gnome-keyring-daemon kwalletd5 kwalletd6 keepassxc kwalletd ;;
    appindicator)
      for _d in /usr/share/gnome-shell/extensions /usr/local/share/gnome-shell/extensions "$(data_home)/gnome-shell/extensions"; do
        [ -d "$_d/$APPINDICATOR_UUID" ] && return 0
      done
      return 1
      ;;
  esac
}

desktop_names() {
  printf '%s' "${XDG_CURRENT_DESKTOP:-${DESKTOP_SESSION:-}}" | tr '[:upper:]' '[:lower:]'
}

is_gnome_needing_extension() {
  case ":$(desktop_names):" in
    *:ubuntu:*) return 1 ;;
    *:gnome:* | *:gnome-classic:* | *:gnome-flashback:*) return 0 ;;
  esac
  return 1
}

is_kde() {
  case ":$(desktop_names):" in *:kde:* | *:plasma:*) return 0 ;; esac
  return 1
}

# pkg_candidates PIECE FAMILY: package names in order of preference.
pkg_candidates() {
  case "$1" in
    fontconfig)
      case "$2" in debian) echo libfontconfig1 ;; suse) echo libfontconfig1 ;; *) echo fontconfig ;; esac
      ;;
    webkit)
      case "$2" in
        debian) echo "libwebkit2gtk-4.1-0 libwebkit2gtk-4.0-37" ;;
        rhel) echo "webkit2gtk4.1 webkit2gtk3" ;;
        suse) echo "libwebkit2gtk-4_1-0 libwebkit2gtk-4_0-37" ;;
        arch) echo "webkit2gtk-4.1 webkit2gtk" ;;
      esac
      ;;
    keyring)
      if is_kde; then
        case "$2" in
          debian | suse) echo "kwalletmanager" ;;
          rhel) echo "kwalletmanager5 kwalletmanager kwallet" ;;
          arch) echo "kwallet" ;;
        esac
      else
        echo gnome-keyring
      fi
      ;;
    appindicator) echo gnome-shell-extension-appindicator ;;
  esac
}

# pkg_available MANAGER PACKAGE: 0 when the repositories offer PACKAGE. When the
# manager has no query tool here, assume yes (the install itself decides).
pkg_available() {
  case "$1" in
    apt) have apt-cache || return 0; apt-cache show "$2" >/dev/null 2>&1 ;;
    dnf) dnf -q list --available "$2" >/dev/null 2>&1 ;;
    yum) yum -q list available "$2" >/dev/null 2>&1 ;;
    zypper) zypper --non-interactive --quiet info "$2" >/dev/null 2>&1 ;;
    pacman) pacman -Si "$2" >/dev/null 2>&1 ;;
    *) return 0 ;;
  esac
}

# resolve_pkg MANAGER PACKAGES...: the first available one, else status 1.
resolve_pkg() {
  _rm="$1"
  shift
  [ -n "$_rm" ] || { echo "$1"; return 0; }
  for _c in "$@"; do
    if pkg_available "$_rm" "$_c"; then echo "$_c"; return 0; fi
  done
  return 1
}

is_tty() {
  case "${TOKENMON_ASSUME_TTY:-}" in 1) return 0 ;; 0) return 1 ;; esac
  [ -t 0 ]
}

# priv_mode ALLOW_PASSWORD: root | sudo (passwordless) | sudo-pw (asks once on
# the terminal) | none.
priv_mode() {
  if is_root; then echo root; return; fi
  have sudo || { echo none; return; }
  if sudo -n true >/dev/null 2>&1; then echo sudo; return; fi
  if [ "$1" = 1 ] && [ "$YES" -eq 0 ] && is_tty; then echo sudo-pw; else echo none; fi
}

# run_priv COMMAND...: runs COMMAND with the privilege PRIV (see priv_mode).
run_priv() {
  case "$PRIV" in
    root) "$@" ;;
    sudo) sudo -n "$@" ;;
    sudo-pw) sudo "$@" ;;
    *) return 1 ;;
  esac
}

PLAN_MGR=""
PLAN_PKGS=""
PLAN_MISSING=""   # pieces that are absent, by name
PLAN_UNAVAIL=""   # absent pieces no repository offers
PLAN_NEEDS_EXT=0
APT_UPDATED=0

# plan_deps REPORT: fills PLAN_*; REPORT=1 prints a status line per piece.
plan_deps() {
  _report="$1"
  read_os_release
  _fam=$(distro_family)
  PLAN_MGR=$(pkg_manager "$_fam")
  PLAN_PKGS=""
  PLAN_MISSING=""
  PLAN_UNAVAIL=""
  PLAN_NEEDS_EXT=0
  _pieces="fontconfig webkit keyring"
  is_gnome_needing_extension && _pieces="$_pieces appindicator"
  for _piece in $_pieces; do
    case "$_piece" in
      fontconfig) _label="font runtime (fontconfig)" ;;
      webkit) _label="WebKitGTK (web sign-in)" ;;
      keyring) _label="Secret Service keyring (stores your sign-in)" ;;
      appindicator) _label="GNOME AppIndicator extension (tray icon)" ;;
    esac
    if have_piece "$_piece"; then
      [ "$_report" -eq 1 ] && say "  ok       $_label"
      continue
    fi
    PLAN_MISSING="$PLAN_MISSING $_piece"
    # shellcheck disable=SC2046
    _p=$(resolve_pkg "$PLAN_MGR" $(pkg_candidates "$_piece" "$_fam")) || _p=""
    if [ -z "$_p" ] && [ "$PLAN_MGR" = apt ] && [ "$APT_UPDATED" -eq 0 ] && [ "${PRIV:-none}" != none ]; then
      # Fresh machines have empty package lists.
      APT_UPDATED=1
      run_priv env DEBIAN_FRONTEND=noninteractive apt-get update >/dev/null 2>&1 || true
      # shellcheck disable=SC2046
      _p=$(resolve_pkg "$PLAN_MGR" $(pkg_candidates "$_piece" "$_fam")) || _p=""
    fi
    if [ -z "$_p" ]; then
      PLAN_UNAVAIL="$PLAN_UNAVAIL $_piece"
      [ "$_report" -eq 1 ] && say "  missing  $_label (no package found in your repositories)"
      continue
    fi
    [ "$_report" -eq 1 ] && say "  missing  $_label: $_p"
    PLAN_PKGS="$PLAN_PKGS $_p"
    [ "$_piece" = appindicator ] && PLAN_NEEDS_EXT=1
  done
  PLAN_PKGS=${PLAN_PKGS# }
  return 0
}

# install_cmd_exec: the command that really runs (noninteractive for apt).
install_cmd_exec() {
  _ic=$(pkg_install_cmd "$PLAN_MGR" "$PLAN_PKGS")
  if [ "$PLAN_MGR" = apt ]; then _ic="env DEBIAN_FRONTEND=noninteractive $_ic"; fi
  printf '%s' "$_ic"
}

# manual_cmd: what a person types to finish the job.
manual_cmd() {
  _c=$(pkg_install_cmd "$PLAN_MGR" "$PLAN_PKGS")
  if is_root; then printf '%s' "$_c"; elif have sudo; then printf 'sudo %s' "$_c"; else printf '%s  (as root)' "$_c"; fi
}

try_enable_extension() {
  have gnome-extensions || return 1
  is_root && return 1
  [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u 2>/dev/null)}/bus" ] || return 1
  gnome-extensions enable "$APPINDICATOR_UUID" >/dev/null 2>&1
}

# ensure_deps ALLOW_PASSWORD: the default after an install or update. Installs
# what is missing when it can do so without a surprise (root, passwordless
# sudo, or a terminal where sudo may ask once), else prints one line saying
# how to finish. Never fails the install.
ensure_deps() {
  PRIV=$(priv_mode "$1")
  plan_deps 0
  if [ -z "$PLAN_MISSING" ]; then
    say "Runtime dependencies: all present."
    return 0
  fi
  if [ -z "$PLAN_PKGS" ]; then
    say "Some optional pieces (${PLAN_UNAVAIL# }) are not available from your repositories; TokenMon still works, sign-in may need an API key or browser cookies."
    return 0
  fi
  if [ -z "$PLAN_MGR" ]; then
    say "To finish setting up TokenMon, install with your package manager: $PLAN_PKGS"
    return 0
  fi
  if [ "$PRIV" = none ]; then
    _ext=""
    [ "$PLAN_NEEDS_EXT" -eq 1 ] && _ext="; then log out and in and run: gnome-extensions enable $APPINDICATOR_UUID"
    if [ "$ACTION" = update ]; then
      warn "new runtime pieces are needed; run once: $(manual_cmd)$_ext"
    else
      say "To finish setting up TokenMon (sign-in, tray), run once:  $(manual_cmd)$_ext"
    fi
    return 0
  fi
  say "Setting up what TokenMon needs: $PLAN_PKGS"
  # shellcheck disable=SC2046
  if run_priv $(install_cmd_exec); then
    say "Runtime dependencies installed."
  else
    warn "installing $PLAN_PKGS failed; TokenMon is installed, some features may be unavailable. To retry: $(manual_cmd)"
    return 0
  fi
  if [ "$PLAN_NEEDS_EXT" -eq 1 ]; then
    if try_enable_extension; then
      say "Tray extension enabled; log out and back in once if the tray icon does not appear."
    else
      say "Tray: log out and back in, then run: gnome-extensions enable $APPINDICATOR_UUID"
    fi
  fi
  return 0
}

# tray_hint PACKAGE_MANAGER: the tray note for the current desktop.
tray_hint() {
  _ext_cmd=""
  if [ -n "$1" ]; then
    _ext_cmd=$(pkg_install_cmd "$1" gnome-shell-extension-appindicator)
  fi
  _de=$(desktop_names)
  case ":$_de:" in
    *:ubuntu:*)
      say "  tray: Ubuntu's GNOME session ships the AppIndicator extension, enabled by default."
      ;;
    *:gnome:* | *:gnome-classic:* | *:gnome-flashback:*)
      say "  tray: GNOME shows tray icons only with the AppIndicator extension. Install and enable it, then log out and in:"
      [ -n "$_ext_cmd" ] && say "        sudo $_ext_cmd"
      say "        gnome-extensions enable $APPINDICATOR_UUID"
      say "        (without it TokenMon opens its panel as a normal window and shows a one-time hint)"
      ;;
    *:kde:* | *:plasma:*) say "  tray: KDE Plasma supports tray icons natively." ;;
    *:x-cinnamon:* | *:cinnamon:*) say "  tray: Cinnamon shows tray icons through its XApp Status applet (on by default)." ;;
    *:xfce:*) say "  tray: Xfce needs the 'Status Tray Plugin' (Xfce 4.16+) or 'Notification Area' in the panel; older panels: xfce4-statusnotifier-plugin." ;;
    *:lxqt:*) say "  tray: LXQt supports tray icons through its Status Notifier panel plugin (on by default)." ;;
    *:mate:*) say "  tray: MATE needs the Indicator applet on the panel (mate-indicator-applet) for tray icons." ;;
    *:budgie:*) say "  tray: Budgie shows tray icons through its Status Notifier applet; add it in Budgie Settings > Panel if missing." ;;
    *:cosmic:*) say "  tray: COSMIC shows tray icons through its Status Area applet." ;;
    *::) say "  tray: desktop not detected (XDG_CURRENT_DESKTOP unset); any StatusNotifierItem tray host works." ;;
  esac
}

# check_deps: --check-deps. Reports; installs only with --install-deps or a
# yes at a terminal prompt.
check_deps() {
  PRIV=$(priv_mode 1)
  read_os_release
  say "Checking runtime dependencies (${OS_NAME:-unknown distro}, family: $(distro_family), desktop: $(desktop_names)):"
  plan_deps 1
  tray_hint "$PLAN_MGR"
  [ -n "$PLAN_PKGS" ] || return 0
  if [ -z "$PLAN_MGR" ]; then
    say "  Install these with your package manager: $PLAN_PKGS"
    return 0
  fi
  _full=$(manual_cmd)
  say "  To install what is missing:  $_full"
  dry && return 0
  _go=0
  [ "$INSTALL_DEPS" -eq 1 ] && _go=1
  if [ "$_go" -eq 0 ] && [ "$YES" -eq 0 ] && [ -t 0 ]; then
    ask "Run it now?" && _go=1
  fi
  [ "$_go" -eq 1 ] || return 0
  if [ "$PRIV" = none ]; then
    warn "root is needed to install packages (no root, no passwordless sudo, no terminal for sudo)"
    return 0
  fi
  say "Running: $_full"
  # shellcheck disable=SC2046
  run_priv $(install_cmd_exec) || warn "dependency install failed; TokenMon is installed, some features may be unavailable"
  return 0
}

# ------------------------------------------------------------ install tree

NEW_VERSION=""
SRC=""

# make_dir DIR: mkdir -p that records, in $WORK/newdirs, each directory it created.
make_dir() {
  [ -d "$1" ] && return 0
  case "$1" in "" | /) return 0 ;; esac
  make_dir "$(dirname "$1")"
  mkdir "$1" || return 1
  printf '%s\n' "$1" >> "$WORK/newdirs"
}

# walk_files DIR: every regular file below DIR, one path per line. Plain sh
# globbing, because minimal container images (rockylinux:8) ship no find.
walk_files() {
  for _e in "$1"/* "$1"/.[!.]* "$1"/..?*; do
    if [ -d "$_e" ] && [ ! -L "$_e" ]; then
      walk_files "$_e"
    elif [ -f "$_e" ]; then
      printf '%s\n' "$_e"
    fi
  done
}

# payload_files: relative paths to install (bin, lib, share), sorted.
payload_files() {
  (
    cd "$SRC" || exit 1
    for _top in bin lib share; do
      [ -d "$_top" ] && walk_files "$_top"
    done | LC_ALL=C sort
  )
}

# stage_one REL SOURCE DEST: write DEST.tokenmon-new, change nothing else.
stage_one() {
  _tmp="$3.tokenmon-new"
  make_dir "$(dirname "$3")" || return 1
  case "$1" in
    share/applications/*.desktop)
      _exec="$PREFIX/bin/$APP"
      case "$_exec" in *[[:space:]]*) _exec="\"$_exec\"" ;; esac
      # An absolute Exec works even when ~/.local/bin is not on the session PATH.
      sed -e "s|^Exec=tokenmon\$|Exec=$_exec|" \
        -e "s|^Exec=tokenmon |Exec=$_exec |" \
        -e "s|^TryExec=tokenmon\$|TryExec=$PREFIX/bin/$APP|" "$2" > "$_tmp" || return 1
      ;;
    *) cp "$2" "$_tmp" || return 1 ;;
  esac
  if [ -x "$2" ]; then chmod 755 "$_tmp"; else chmod 644 "$_tmp"; fi
  printf '%s\n' "$1" >> "$WORK/staged"
}

rollback() {
  [ -f "$WORK/done" ] || return 0
  while IFS= read -r _rel; do
    _d="${PREFIX:?}/${_rel:?}"
    if [ -e "$_d.tokenmon-old" ]; then
      mv -f "$_d.tokenmon-old" "$_d"
    else
      rm -f "$_d"
    fi
  done < "$WORK/done"
}

drop_staged() {
  [ -f "$WORK/staged" ] || return 0
  while IFS= read -r _rel; do
    rm -f "${PREFIX:?}/${_rel:?}.tokenmon-new"
  done < "$WORK/staged"
}

# Installs $SRC into $PREFIX: stage everything beside its destination, then
# rename into place, keeping the old file until the last rename succeeded.
install_tree() {
  [ -x "$SRC/bin/$APP" ] || die "the payload has no bin/$APP (run the installer from an extracted tokenmon-linux tarball)"
  if [ -f "$SRC/ARCH" ] && [ "$FORCE" -eq 0 ]; then
    _want=$(cat "$SRC/ARCH")
    _have=$(normalize_arch "${TOKENMON_ARCH:-$(uname -m)}")
    [ "$_want" = "$_have" ] || die "this package is for $_want but this machine is $_have (use --force to override)"
  fi
  _old=$(installed_version)
  if [ -n "$_old" ] && [ "$FORCE" -eq 0 ]; then
    if [ "$_old" = "$NEW_VERSION" ]; then
      say "TokenMon $NEW_VERSION is already installed in $PREFIX (use --force to reinstall)."
      # Still finish the runtime setup: a rerun is how people fix a missing piece.
      if [ "$NO_DEPS" -eq 0 ] && ! dry; then ensure_deps 1; fi
      printf 'RESULT: ok %s\n' "$NEW_VERSION"
      exit 0
    fi
    version_gt "$NEW_VERSION" "$_old" || die "refusing to downgrade $_old to $NEW_VERSION (use --force)"
  fi

  say "Installing TokenMon $NEW_VERSION into $PREFIX ($MODE)${_old:+, replacing $_old}"
  _files=$(payload_files)
  [ -n "$_files" ] || die "the payload has no files to install (damaged tarball?)"
  _files="$_files
lib/tokenmon/install.sh"
  if dry; then
    for _rel in $_files; do
      say "[dry-run] $_rel -> $PREFIX/$_rel"
    done
    say "[dry-run] manifest: $MANIFEST"
    return 0
  fi

  : > "$WORK/newdirs"
  : > "$WORK/staged"
  : > "$WORK/done"
  _inst="$SRC/install.sh"
  [ -f "$_inst" ] || _inst="$0"
  for _rel in $_files; do
    _from="$SRC/$_rel"
    [ "$_rel" = lib/tokenmon/install.sh ] && _from="$_inst"
    stage_one "$_rel" "$_from" "$PREFIX/$_rel" || {
      drop_staged
      die "could not stage $PREFIX/$_rel (disk full or no permission?); nothing was changed"
    }
  done
  chmod 755 "$PREFIX/lib/tokenmon/install.sh.tokenmon-new"

  for _rel in $_files; do
    _d="$PREFIX/$_rel"
    if [ -e "$_d" ]; then
      rm -f "${_d:?}.tokenmon-old"
      ln "$_d" "$_d.tokenmon-old" 2>/dev/null || cp -p "$_d" "$_d.tokenmon-old" || {
        rollback
        drop_staged
        die "could not back up $_d; nothing was changed"
      }
    fi
    if mv -f "$_d.tokenmon-new" "$_d"; then
      printf '%s\n' "$_rel" >> "$WORK/done"
    else
      rollback
      drop_staged
      die "could not replace $_d; restored the previous version"
    fi
  done

  # Manifest: written beside the old one, then renamed over it.
  make_dir "$(dirname "$MANIFEST")" || true
  _mt="$MANIFEST.tokenmon-new"
  {
    echo "# tokenmon install manifest; written by install.sh, read by --uninstall"
    echo "version=$NEW_VERSION"
    echo "mode=$MODE"
    echo "prefix=$PREFIX"
    for _rel in $_files; do echo "file $PREFIX/$_rel"; done
    echo "file $MANIFEST"
    if [ -f "$MANIFEST" ]; then
      sed -n 's/^dir //p' "$MANIFEST" | while IFS= read -r _dd; do
        if [ -d "$_dd" ]; then echo "dir $_dd"; fi
      done
    fi
    while IFS= read -r _dd; do echo "dir $_dd"; done < "$WORK/newdirs"
  } > "$_mt" || {
    rollback
    drop_staged
    die "could not write the install manifest; restored the previous version"
  }

  # Files the previous version installed that this one no longer ships.
  if [ -f "$MANIFEST" ]; then
    sed -n 's/^file //p' "$MANIFEST" | while IFS= read -r _f; do
      grep -Fxq "file $_f" "$_mt" || safe_remove "$_f"
    done
  fi
  mv -f "$_mt" "$MANIFEST"
  for _rel in $_files; do rm -f "${PREFIX:?}/${_rel:?}.tokenmon-old"; done

  refresh_caches
  say "Installed: $PREFIX/bin/$APP"
}

# Only ever remove absolute paths inside the recorded prefix.
safe_remove() {
  case "$1" in
    *"/../"* | */..) warn "ignoring suspicious manifest path: $1" ;;
    "${PREFIX:?}"/?*) rm -f "$1" ;;
    *) warn "ignoring manifest path outside $PREFIX: $1" ;;
  esac
}

refresh_caches() {
  # Best effort: the app works without them; menus and icons update sooner with.
  if have update-desktop-database; then
    update-desktop-database "$PREFIX/share/applications" >/dev/null 2>&1 || true
  fi
  if have gtk-update-icon-cache && [ -d "$PREFIX/share/icons/hicolor" ]; then
    gtk-update-icon-cache -q -f -t "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
  fi
  return 0
}

path_hint() {
  case ":${PATH:-}:" in
    *":$PREFIX/bin:"*) ;;
    *) say "Note: $PREFIX/bin is not on your PATH. Add it (for example in ~/.profile) or start TokenMon from the applications menu." ;;
  esac
}

next_steps() {
  say ""
  say "Next steps:"
  say "  Start it from your applications menu (TokenMon) or run: $PREFIX/bin/$APP"
  say "  No tray icon on GNOME? See the tray note above."
  say "  Update later:  $PREFIX/lib/tokenmon/install.sh --update   (or the Update button in the app)"
  say "  Uninstall:     $PREFIX/lib/tokenmon/install.sh --uninstall [--purge]"
}

# ------------------------------------------------------------------ update

RELEASE_API="https://api.github.com/repos/$REPO/releases?per_page=60"
RELEASE_DL="https://github.com/$REPO/releases/download"

# With TOKENMON_RELEASE_BASE_URL=http://host:port/dir the script reads
#   $BASE/releases.json          a GitHub-API-shaped list (tag_name fields)
#   $BASE/download/<tag>/<file>  the release files
# which is how the tests stand in for GitHub.
latest_tag() {
  _list="$WORK/releases.json"
  if [ -n "${TOKENMON_RELEASE_BASE_URL:-}" ]; then
    _url="${TOKENMON_RELEASE_BASE_URL%/}/releases.json"
  else
    _url="$RELEASE_API"
  fi
  fetch "$_url" "$_list" || die "could not reach the release list ($_url)"
  # Highest linux-vX.Y.Z; the API omits drafts for anonymous callers.
  _best=""
  # shellcheck disable=SC2013
  for _t in $(grep -o '"tag_name"[[:space:]]*:[[:space:]]*"linux-v[0-9][0-9.]*"' "$_list" | sed 's/.*"linux-v\([0-9.]*\)"/\1/'); do
    valid_version "$_t" || continue
    if [ -z "$_best" ] || version_gt "$_t" "$_best"; then _best="$_t"; fi
  done
  [ -n "$_best" ] || die "no linux-v* release found"
  printf '%s' "$_best"
}

download_base() {
  if [ -n "${TOKENMON_RELEASE_BASE_URL:-}" ]; then
    printf '%s/download' "${TOKENMON_RELEASE_BASE_URL%/}"
  else
    printf '%s' "$RELEASE_DL"
  fi
}

do_fetch_and_install() {
  _arch=$(normalize_arch "${TOKENMON_ARCH:-$(uname -m)}")
  case "$_arch" in x86_64 | aarch64) ;; *) die "unsupported architecture: $_arch" ;; esac
  if [ -n "$TARGET_VERSION" ]; then
    valid_version "$TARGET_VERSION" || die "--to wants X.Y.Z, got $TARGET_VERSION"
    _ver="$TARGET_VERSION"
  else
    _ver=$(latest_tag) || exit 1
  fi
  _cur=$(installed_version)
  say "Installed: ${_cur:-none}; available: $_ver"
  if [ -n "$_cur" ] && [ "$FORCE" -eq 0 ]; then
    if [ "$_cur" = "$_ver" ]; then
      say "TokenMon is up to date."
      if [ "$NO_DEPS" -eq 0 ] && ! dry; then ensure_deps 0; fi
      printf 'RESULT: ok %s\n' "$_cur"
      exit 0
    fi
    version_gt "$_ver" "$_cur" || die "refusing to downgrade $_cur to $_ver (use --force)"
  fi
  _tag="linux-v$_ver"
  _file="tokenmon-linux-$_ver-$_arch.tar.gz"
  _base=$(download_base)
  if dry; then
    say "[dry-run] would download $_base/$_tag/$_file and $_base/$_tag/SHA256SUMS, verify, install"
    return 0
  fi
  _dl="$WORK/dl"
  mkdir -p "$_dl"
  say "Downloading $_file"
  fetch "$_base/$_tag/$_file" "$_dl/$_file" || die "download failed: $_base/$_tag/$_file"
  fetch "$_base/$_tag/SHA256SUMS" "$_dl/SHA256SUMS" || die "download failed: $_base/$_tag/SHA256SUMS"
  _want=$(sed -n "s/^\([0-9a-fA-F]\{64\}\)[ ]*\*\{0,1\}$_file\$/\1/p" "$_dl/SHA256SUMS" | head -n 1 | tr 'A-F' 'a-f')
  [ -n "$_want" ] || die "SHA256SUMS has no entry for $_file"
  _got=$(sha256_of "$_dl/$_file")
  [ "$_want" = "$_got" ] || die "checksum mismatch for $_file (expected $_want, got $_got); nothing was installed"
  say "SHA-256 verified."
  # Refuse archives that escape the extraction directory.
  if tar -tzf "$_dl/$_file" | grep -Eq '(^/|(^|/)\.\.(/|$))'; then
    die "the archive contains unsafe paths; nothing was installed"
  fi
  mkdir -p "$_dl/x"
  tar -xzf "$_dl/$_file" -C "$_dl/x" || die "could not extract $_file"
  SRC="$_dl/x/tokenmon-linux-$_ver-$_arch"
  [ -d "$SRC" ] || die "unexpected archive layout (no tokenmon-linux-$_ver-$_arch/)"
  NEW_VERSION="$_ver"
  if [ -f "$SRC/VERSION" ] && [ "$(cat "$SRC/VERSION")" != "$_ver" ]; then
    die "the archive says version $(cat "$SRC/VERSION"), expected $_ver"
  fi
  install_tree
}

# --------------------------------------------------------------- uninstall

do_uninstall() {
  [ -f "$MANIFEST" ] || die "TokenMon is not installed here (no manifest at $MANIFEST)"
  _ver=$(installed_version)
  say "Uninstalling TokenMon ${_ver:-?} from $PREFIX"
  if dry; then
    sed -n 's/^file //p' "$MANIFEST" | while IFS= read -r _f; do say "[dry-run] remove $_f"; done
    if [ "$PURGE" -eq 1 ]; then say "[dry-run] purge user data (config, data, state)"; fi
    return 0
  fi
  if [ "$PURGE" -eq 1 ] && ! ask "Also delete your TokenMon settings, usage history and saved sign-in data?"; then
    PURGE=0
    say "Keeping user data."
  fi
  cp "$MANIFEST" "$WORK/manifest.copy"
  sed -n 's/^file //p' "$WORK/manifest.copy" | while IFS= read -r _f; do
    [ "$_f" = "$MANIFEST" ] && continue
    safe_remove "$_f"
  done
  rm -f "${MANIFEST:?}"
  # Directories this installer created, deepest first; rmdir only removes empty ones.
  sed -n 's/^dir //p' "$WORK/manifest.copy" | awk '{ print length($0) " " $0 }' | sort -rn | cut -d' ' -f2- | while IFS= read -r _d; do
    case "$_d" in "$PREFIX"/?*) rmdir "$_d" 2>/dev/null || true ;; esac
  done
  # The autostart entry the app writes would point at a missing binary.
  _auto="$(config_home)/autostart/tokenmon.desktop"
  if [ "$MODE" = user ] && [ -f "$_auto" ] && grep -q "tokenmon" "$_auto" 2>/dev/null; then
    rm -f "$_auto"
  fi
  if [ "$PURGE" -eq 1 ]; then
    for _d in "$(data_home)/tokenmon" "$(config_home)/tokenmon" "$(state_home)/tokenmon"; do
      case "$_d" in */tokenmon) rm -rf "${_d:?}" ;; esac
    done
    say "Removed settings, history and caches. A saved sign-in key may remain in your keyring (item 'TokenMon')."
  else
    rmdir "$(dirname "$MANIFEST")" 2>/dev/null || true
    say "Your settings and history were kept (re-run with --purge to delete them)."
  fi
  refresh_caches
  say "Uninstalled."
  printf 'RESULT: ok uninstalled\n'
}

# -------------------------------------------------------------------- main

SELF_DIR=""
case "$0" in
  */*) SELF_DIR=$(cd "$(dirname "$0")" 2>/dev/null && pwd -P) ;;
esac

# The version this installer was built with (substituted when packaged), else
# the VERSION file next to it.
case "$INSTALLER_VERSION" in
  @*)
    INSTALLER_VERSION="dev"
    if [ -n "$SELF_DIR" ] && [ -f "$SELF_DIR/VERSION" ]; then INSTALLER_VERSION=$(cat "$SELF_DIR/VERSION"); fi
    ;;
esac

if [ "${INSTALLER_SHOW:-0}" = 1 ]; then
  say "tokenmon installer $INSTALLER_VERSION"
  exit 0
fi

if [ "$ACTION" = check-deps ]; then
  check_deps
  exit 0
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-install.XXXXXX") || die "cannot create a temporary directory"

resolve_mode

case "$ACTION" in
  uninstall)
    ensure_writable
    do_uninstall
    ;;
  update)
    ensure_writable
    do_fetch_and_install
    if ! dry; then
      path_hint
      # The in-app updater never prompts: it installs newly required pieces
      # only with root or passwordless sudo, else it warns.
      if [ "$NO_DEPS" -eq 0 ]; then ensure_deps 0; fi
      printf 'RESULT: ok %s\n' "$NEW_VERSION"
    fi
    ;;
  install)
    if [ -n "$SELF_DIR" ] && [ -x "$SELF_DIR/bin/$APP" ]; then
      SRC="$SELF_DIR"
      NEW_VERSION="$INSTALLER_VERSION"
      if [ -f "$SRC/VERSION" ]; then NEW_VERSION=$(cat "$SRC/VERSION"); fi
      valid_version "$NEW_VERSION" || die "this package has no valid VERSION ($NEW_VERSION)"
      ensure_writable
      install_tree
    else
      say "No payload next to the installer; fetching the latest release."
      ensure_writable
      do_fetch_and_install
    fi
    if ! dry; then
      path_hint
      if [ "$NO_DEPS" -eq 0 ]; then
        ensure_deps 1
        is_gnome_needing_extension || tray_hint ""
      fi
      next_steps
      printf 'RESULT: ok %s\n' "$NEW_VERSION"
    fi
    ;;
esac
exit 0
