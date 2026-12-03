#!/bin/sh
# Tests for install.sh and stage-tree.sh. Plain POSIX sh; runs on Linux and macOS.
# Builds fake releases (a shell script stands in for the tokenmon binary), serves
# them with python3 -m http.server and drives install, update, downgrade refusal,
# checksum failure, uninstall and the dependency report.
#
#   sh linux/packaging/tests/test_install.sh
# shellcheck disable=SC2030,SC2031
set -u

HERE=$(cd "$(dirname "$0")" && pwd -P)
PKG=$(cd "$HERE/.." && pwd -P)
T=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-test.XXXXXX")
PASS=0
FAILN=0
SERVER_PID=""

finish() {
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null; wait "$SERVER_PID" 2>/dev/null; fi
  chmod -R u+rwX "$T" 2>/dev/null
  rm -rf "${T:?}"
}
trap finish EXIT

pass() { PASS=$((PASS + 1)); printf 'ok   %s\n' "$1"; }
fail() { FAILN=$((FAILN + 1)); printf 'FAIL %s\n' "$1"; [ -n "${2:-}" ] && printf '%s\n' "$2" | sed 's/^/     | /'; }
check() { # check "name" command...
  _n="$1"; shift
  if "$@" >/dev/null 2>&1; then pass "$_n"; else fail "$_n"; fi
}
contains() { # contains "name" "text" "needle"
  case "$2" in *"$3"*) pass "$1" ;; *) fail "$1 (missing: $3)" "$2" ;; esac
}
rc_zero() { if [ "$2" -eq 0 ]; then pass "$1"; else fail "$1" "$3"; fi; }
rc_nonzero() { if [ "$2" -ne 0 ]; then pass "$1"; else fail "$1" "$3"; fi; }
is_empty() { if [ -z "$2" ]; then pass "$1"; else fail "$1" "$2"; fi; }
lacks() {
  case "$2" in *"$3"*) fail "$1 (unexpected: $3)" "$2" ;; *) pass "$1" ;; esac
}

# ---- fixtures: fake releases -------------------------------------------------
export TOKENMON_ARCH=x86_64
SRV="$T/srv"
mkdir -p "$SRV/download"

make_release() { # make_release VERSION [serve]
  _v="$1"
  _b="$T/bin-$_v"
  mkdir -p "$_b"
  printf '#!/bin/sh\necho "tokenmon %s"\n' "$_v" > "$_b/tokenmon"
  printf '#!/bin/sh\necho signin\n' > "$_b/tokenmon-signin"
  chmod +x "$_b/tokenmon" "$_b/tokenmon-signin"
  sh "$PKG/stage-tree.sh" --version "$_v" --arch x86_64 --bin "$_b/tokenmon" \
    --signin "$_b/tokenmon-signin" --out "$T/out-$_v" >/dev/null || { fail "stage $_v"; return 1; }
  _d="$SRV/download/linux-v$_v"
  mkdir -p "$_d"
  cp "$T/out-$_v/tokenmon-linux-$_v-x86_64.tar.gz" "$_d/"
  ( cd "$_d" && if command -v sha256sum >/dev/null 2>&1; then sha256sum ./*.tar.gz; else shasum -a 256 ./*.tar.gz; fi | sed 's| \./| |' > SHA256SUMS )
}

make_release 1.0.0 && pass "stage-tree builds a release tarball"
make_release 1.1.0
make_release 1.2.0
TREE10="$T/out-1.0.0/tokenmon-linux-1.0.0-x86_64"
check "tree has the binary" test -x "$TREE10/bin/tokenmon"
check "tree has the helper in lib/tokenmon" test -x "$TREE10/lib/tokenmon/tokenmon-signin"
check "tree has metainfo" test -f "$TREE10/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml"
check "tree has the 512px icon" test -f "$TREE10/share/icons/hicolor/512x512/apps/tokenmon.png"
check "tree has the 16px icon" test -f "$TREE10/share/icons/hicolor/16x16/apps/tokenmon.png"
contains "installer version is stamped" "$(grep '^INSTALLER_VERSION=' "$TREE10/install.sh")" '"1.0.0"'
contains "metainfo carries the version" "$(cat "$TREE10/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml")" 'release version="1.0.0"'

# Only 1.0.0 is "published" at first; 1.1.0 and 1.2.0 appear later.
publish() { # publish VERSION...
  _json="["
  _sep=""
  for _v in "$@"; do
    _json="$_json$_sep{\"tag_name\": \"linux-v$_v\", \"draft\": false}"
    _sep=","
  done
  # A Mac and a Windows release must be ignored by the Linux updater.
  _json="$_json,{\"tag_name\": \"v9.9.9\"},{\"tag_name\": \"windows-v9.9.9\"}]"
  printf '%s' "$_json" > "$SRV/releases.json"
}
publish 1.0.0
python3 "$HERE/serve_release.py" "$SRV" "$T/port" >/dev/null 2>&1 &
SERVER_PID=$!
i=0
while [ ! -s "$T/port" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
PORT=$(cat "$T/port")
export TOKENMON_RELEASE_BASE_URL="http://127.0.0.1:$PORT"

# ---- per-test environment -----------------------------------------------------
HOME_DIR="$T/home"
mkdir -p "$HOME_DIR"
export HOME="$HOME_DIR"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME PREFIX
INST="$HOME_DIR/.local"
MAN="$HOME_DIR/.local/share/tokenmon/install-manifest"

# ---- install --------------------------------------------------------------------
out=$(sh "$TREE10/install.sh" --dry-run --no-deps 2>&1)
contains "dry-run lists the binary" "$out" "bin/tokenmon -> $INST/bin/tokenmon"
check "dry-run installs nothing" test ! -e "$INST/bin/tokenmon"

out=$(sh "$TREE10/install.sh" --no-deps 2>&1); rc=$?
rc_zero "user install exits 0" "$rc" "${out:-}"
contains "install prints RESULT" "$out" "RESULT: ok 1.0.0"
check "binary installed to ~/.local/bin" test -x "$INST/bin/tokenmon"
check "helper installed to lib/tokenmon" test -x "$INST/lib/tokenmon/tokenmon-signin"
check "installer copied for the updater" test -x "$INST/lib/tokenmon/install.sh"
check "icon installed" test -f "$INST/share/icons/hicolor/256x256/apps/tokenmon.png"
check "metainfo installed" test -f "$INST/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml"
check "manifest written" test -f "$MAN"
contains "desktop Exec is absolute" "$(cat "$INST/share/applications/tokenmon.desktop")" "Exec=$INST/bin/tokenmon"
contains "desktop action Exec is absolute" "$(cat "$INST/share/applications/tokenmon.desktop")" "Exec=$INST/bin/tokenmon --show"
contains "desktop keeps the notifications flag" "$(cat "$INST/share/applications/tokenmon.desktop")" "X-GNOME-UsesNotifications=true"
contains "installed binary runs" "$("$INST/bin/tokenmon")" "tokenmon 1.0.0"
contains "manifest has the version" "$(cat "$MAN")" "version=1.0.0"
leftovers=$(find "$INST" -name '*.tokenmon-*' 2>/dev/null)
is_empty "no staging leftovers" "$leftovers"
check "installed files are not group/world writable" test -z "$(find "$INST/bin" -perm -020 -o -perm -002 2>/dev/null)"

out=$(sh "$TREE10/install.sh" --no-deps 2>&1)
contains "reinstalling the same version is a no-op" "$out" "already installed"
contains "no-op still reports RESULT" "$out" "RESULT: ok 1.0.0"

# A system without `find` (rockylinux:8's minimal image) must install the same.
NOFIND="$T/nofind-bin"
mkdir -p "$NOFIND"
printf '#!/bin/sh\necho "find: command not found" >&2\nexit 127\n' > "$NOFIND/find"
chmod +x "$NOFIND/find"
NF_HOME="$T/nofind-home"
mkdir -p "$NF_HOME"
out=$(PATH="$NOFIND:$PATH" HOME="$NF_HOME" XDG_DATA_HOME="$NF_HOME/.local/share" sh "$TREE10/install.sh" --no-deps 2>&1); rc=$?
rc_zero "install works without find" "$rc" "${out:-}"
check "binary installed without find" test -x "$NF_HOME/.local/bin/tokenmon"
check "helper installed without find" test -x "$NF_HOME/.local/lib/tokenmon/tokenmon-signin"
check "icon installed without find" test -f "$NF_HOME/.local/share/icons/hicolor/256x256/apps/tokenmon.png"

# ---- update ---------------------------------------------------------------------
out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes 2>&1)
contains "update with nothing newer says so" "$out" "up to date"
contains "up to date prints RESULT" "$out" "RESULT: ok 1.0.0"

publish 1.0.0 1.1.0
out=$(sh "$INST/lib/tokenmon/install.sh" --update --dry-run 2>&1)
contains "update dry-run names the tarball" "$out" "tokenmon-linux-1.1.0-x86_64.tar.gz"
contains "dry-run did not install" "$("$INST/bin/tokenmon")" "tokenmon 1.0.0"

out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps 2>&1); rc=$?
rc_zero "update exits 0" "$rc" "${out:-}"
contains "update verifies the checksum" "$out" "SHA-256 verified"
contains "update prints RESULT" "$out" "RESULT: ok 1.1.0"
contains "binary is the new version" "$("$INST/bin/tokenmon")" "tokenmon 1.1.0"
contains "manifest updated" "$(cat "$MAN")" "version=1.1.0"
leftovers=$(find "$INST" -name '*.tokenmon-*' 2>/dev/null)
is_empty "no backups left after update" "$leftovers"

# Downgrade is refused unless --force.
out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps --to 1.0.0 2>&1); rc=$?
rc_nonzero "downgrade refused" "$rc" "${out:-}"
contains "downgrade says why" "$out" "refusing to downgrade"
contains "downgrade error is machine readable" "$out" "RESULT: error"
contains "binary untouched by refused downgrade" "$("$INST/bin/tokenmon")" "tokenmon 1.1.0"
out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps --to 1.0.0 --force 2>&1)
contains "--force allows a downgrade" "$out" "RESULT: ok 1.0.0"
contains "forced downgrade installed" "$("$INST/bin/tokenmon")" "tokenmon 1.0.0"

# A corrupted download must install nothing.
publish 1.0.0 1.1.0 1.2.0
printf 'corrupt' >> "$SRV/download/linux-v1.2.0/tokenmon-linux-1.2.0-x86_64.tar.gz"
out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps 2>&1); rc=$?
rc_nonzero "checksum mismatch fails" "$rc" "${out:-}"
contains "mismatch is reported" "$out" "checksum mismatch"
contains "mismatch leaves the old version" "$("$INST/bin/tokenmon")" "tokenmon 1.0.0"
make_release 1.2.0
out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps 2>&1)
contains "update picks the highest linux-v tag" "$out" "RESULT: ok 1.2.0"

# A failure while staging must leave the install exactly as it was.
if [ "$(id -u)" != 0 ]; then
  publish 1.0.0 1.1.0 1.2.0 1.3.0
  make_release 1.3.0
  chmod 555 "$INST/share/applications"
  out=$(sh "$INST/lib/tokenmon/install.sh" --update --yes --no-deps 2>&1); rc=$?
  chmod 755 "$INST/share/applications"
  rc_nonzero "unwritable target fails" "$rc" "${out:-}"
  contains "failed update keeps the old binary" "$("$INST/bin/tokenmon")" "tokenmon 1.2.0"
  leftovers=$(find "$INST" -name '*.tokenmon-*' 2>/dev/null)
  is_empty "failed update leaves no staging files" "$leftovers"
  contains "failed update keeps the manifest version" "$(cat "$MAN")" "version=1.2.0"
fi

# ---- fetch-only install (script alone, no payload) ----------------------------------
STANDALONE="$T/standalone"
mkdir -p "$STANDALONE" "$T/home2"
cp "$PKG/install.sh" "$STANDALONE/install.sh"
out=$(HOME="$T/home2" sh "$STANDALONE/install.sh" --no-deps 2>&1)
contains "script without payload fetches the latest" "$out" "RESULT: ok 1.3.0"
check "fetched install has the binary" test -x "$T/home2/.local/bin/tokenmon"

# ---- uninstall -------------------------------------------------------------------------
mkdir -p "$HOME_DIR/.config/tokenmon" "$HOME_DIR/.config/autostart" "$HOME_DIR/.local/state/tokenmon"
echo "settings" > "$HOME_DIR/.config/tokenmon/settings.json"
echo "Exec=$INST/bin/tokenmon --background" > "$HOME_DIR/.config/autostart/tokenmon.desktop"
echo "keep" > "$HOME_DIR/.local/share/tokenmon/history.db"
out=$(sh "$INST/lib/tokenmon/install.sh" --uninstall --dry-run 2>&1)
contains "uninstall dry-run lists files" "$out" "[dry-run] remove $INST/bin/tokenmon"
check "uninstall dry-run removes nothing" test -x "$INST/bin/tokenmon"
out=$(sh "$INST/lib/tokenmon/install.sh" --uninstall --yes 2>&1); rc=$?
rc_zero "uninstall exits 0" "$rc" "${out:-}"
contains "uninstall prints RESULT" "$out" "RESULT: ok uninstalled"
check "binary removed" test ! -e "$INST/bin/tokenmon"
check "helper removed" test ! -e "$INST/lib/tokenmon/tokenmon-signin"
check "desktop file removed" test ! -e "$INST/share/applications/tokenmon.desktop"
check "icons removed" test ! -e "$INST/share/icons/hicolor/256x256/apps/tokenmon.png"
check "manifest removed" test ! -e "$MAN"
check "empty lib/tokenmon directory removed" test ! -d "$INST/lib/tokenmon"
check "user config kept" test -f "$HOME_DIR/.config/tokenmon/settings.json"
check "user data kept" test -f "$HOME_DIR/.local/share/tokenmon/history.db"
check "dangling autostart entry removed" test ! -e "$HOME_DIR/.config/autostart/tokenmon.desktop"
check "unrelated ~/.local survives" test -d "$INST"
out=$(sh "$TREE10/install.sh" --uninstall 2>&1); rc=$?
rc_nonzero "uninstall when not installed fails" "$rc" "${out:-}"
contains "not installed is machine readable" "$out" "RESULT: error"

sh "$TREE10/install.sh" --no-deps >/dev/null 2>&1
out=$(sh "$INST/lib/tokenmon/install.sh" --uninstall --purge --yes 2>&1)
check "--purge removes settings" test ! -e "$HOME_DIR/.config/tokenmon"
check "--purge removes data" test ! -e "$HOME_DIR/.local/share/tokenmon"
check "--purge removes state" test ! -e "$HOME_DIR/.local/state/tokenmon"
contains "purge uninstall prints RESULT" "$out" "RESULT: ok uninstalled"

# ---- custom prefix and a manifest path that escapes -----------------------------------------
P="$T/custom"
out=$(sh "$TREE10/install.sh" --prefix "$P" --no-deps 2>&1)
check "--prefix installs there" test -x "$P/bin/tokenmon"
echo "file /etc/passwd-not-ours" >> "$MAN"
echo "file $P/../escaped" >> "$MAN"
out=$(sh "$P/lib/tokenmon/install.sh" --uninstall --yes 2>&1)
check "uninstall finds a custom prefix from the manifest" test ! -e "$P/bin/tokenmon"
contains "manifest paths outside the prefix are ignored" "$out" "outside"

# ---- system mode (no root needed when the prefix is writable) ----------------------------------
S="$T/sys"
mkdir -p "$S/bin"
out=$(sh "$TREE10/install.sh" --system --prefix "$S" --no-deps 2>&1)
check "--system installs into the prefix" test -x "$S/bin/tokenmon"
check "system manifest lives under the prefix" test -f "$S/share/tokenmon/install-manifest"
out=$(sh "$S/lib/tokenmon/install.sh" --uninstall --system --prefix "$S" --yes 2>&1)
check "--system --uninstall removes it" test ! -e "$S/bin/tokenmon"

# ---- arch guard --------------------------------------------------------------------------------------
out=$(TOKENMON_ARCH=aarch64 sh "$TREE10/install.sh" --prefix "$T/arch" --no-deps 2>&1); rc=$?
rc_nonzero "wrong-architecture package refused" "$rc" "${out:-}"

# ---- misc flags -----------------------------------------------------------------------------------------
contains "--version prints the version" "$(sh "$TREE10/install.sh" --version)" "1.0.0"
out=$(sh "$TREE10/install.sh" --bogus 2>&1); rc=$?
rc_nonzero "unknown option fails" "$rc" "${out:-}"
contains "unknown option is machine readable" "$out" "RESULT: error"

# ---- fake package managers and helpers ---------------------------------------------------------
STUBS="$T/stubs"
mkdir -p "$STUBS"
export FAKE_LOG="$T/pm.log" FAKE_AVAIL="$T/avail"
export FAKE_ROOT=0 FAKE_SUDO=nopass TOKENMON_ASSUME_TTY=0 FAKE_PM_FAIL=0
unset DBUS_SESSION_BUS_ADDRESS
cat > "$STUBS/apt-get" <<'EOF'
#!/bin/sh
echo "apt-get fe=${DEBIAN_FRONTEND:-} $*" >> "$FAKE_LOG"
if [ "$1" = update ] && [ -f "$FAKE_AVAIL.after-update" ]; then cat "$FAKE_AVAIL.after-update" >> "$FAKE_AVAIL"; fi
[ "${FAKE_PM_FAIL:-0}" = 1 ] && [ "$1" = install ] && exit 100
exit 0
EOF
cat > "$STUBS/apt-cache" <<'EOF'
#!/bin/sh
for last; do :; done
grep -qx -- "$last" "$FAKE_AVAIL"
EOF
for m in dnf yum zypper pacman; do
  cat > "$STUBS/$m" <<'EOF'
#!/bin/sh
for last; do :; done
case " $* " in
  *" list "* | *" info "* | *" -Si "*) grep -qx -- "$last" "$FAKE_AVAIL"; exit $? ;;
esac
echo "$(basename "$0") $*" >> "$FAKE_LOG"
[ "${FAKE_PM_FAIL:-0}" = 1 ] && exit 1
exit 0
EOF
done
cat > "$STUBS/sudo" <<'EOF'
#!/bin/sh
n=0
[ "${1:-}" = -n ] && { n=1; shift; }
if [ "${FAKE_SUDO:-nopass}" = pass ]; then
  [ "$n" = 1 ] && exit 1
  echo "sudo-password-prompt" >> "$FAKE_LOG"
fi
exec "$@"
EOF
cat > "$STUBS/id" <<'EOF'
#!/bin/sh
if [ "${1:-}" = -u ] && [ "${FAKE_ROOT:-0}" = 1 ]; then echo 0; exit 0; fi
exec /usr/bin/id "$@"
EOF
cat > "$STUBS/gnome-extensions" <<'EOF'
#!/bin/sh
echo "gnome-extensions $*" >> "$FAKE_LOG"
EOF
chmod +x "$STUBS"/*

avail_all() {
  printf '%s\n' libfontconfig1 fontconfig libwebkit2gtk-4.1-0 libwebkit2gtk-4.0-37 webkit2gtk4.1 webkit2gtk3 \
    libwebkit2gtk-4_1-0 libwebkit2gtk-4_0-37 webkit2gtk-4.1 webkit2gtk gnome-keyring kwalletmanager \
    kwalletmanager5 kwallet gnome-shell-extension-appindicator > "$FAKE_AVAIL"
  rm -f "$FAKE_AVAIL.after-update"
}
avail_only() { printf '%s\n' "$@" > "$FAKE_AVAIL"; rm -f "$FAKE_AVAIL.after-update"; }
avail_all

deps() { # deps FIXTURE DESKTOP: the --check-deps report
  PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.$1" \
    XDG_CURRENT_DESKTOP="$2" sh "$PKG/install.sh" --check-deps 2>&1 < /dev/null
}
inst() { # inst FIXTURE DESKTOP ARGS...: a fresh user install of 1.0.0 with the fake managers
  _fx="$1"; _de="$2"; shift 2
  _h=$(mktemp -d "$T/dh.XXXXXX")
  printf '%s' "$_h" > "$T/lasthome"
  : > "$FAKE_LOG"
  HOME="$_h" PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.$_fx" \
    XDG_CURRENT_DESKTOP="$_de" sh "$TREE10/install.sh" --user "$@" 2>&1 < /dev/null
}
last_line() { printf '%s\n' "$1" | tail -n 1; }
pmlog() { cat "$FAKE_LOG" 2>/dev/null; }

# ---- --check-deps: reports per distro and desktop, never installs by itself ------------------------------
out=$(deps ubuntu ubuntu:GNOME)
contains "ubuntu: apt command" "$out" "apt-get install -y libfontconfig1 libwebkit2gtk-4.1-0 gnome-keyring"
contains "ubuntu: appindicator is already on" "$out" "enabled by default"
out=$(deps mint X-Cinnamon)
contains "mint is detected as debian family" "$out" "family: debian"
contains "cinnamon: XApp note" "$out" "XApp"
out=$(deps fedora GNOME)
contains "fedora: dnf command" "$out" "dnf install -y fontconfig webkit2gtk4.1 gnome-keyring gnome-shell-extension-appindicator"
contains "fedora: extension enable command" "$out" "gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com"
out=$(deps rocky KDE)
contains "rocky is detected as rhel family" "$out" "family: rhel"
contains "rocky: dnf" "$out" "dnf install -y fontconfig webkit2gtk4.1"
contains "kde: native tray" "$out" "natively"
out=$(deps opensuse XFCE)
contains "opensuse: zypper" "$out" "zypper --non-interactive install libfontconfig1 libwebkit2gtk-4_1-0 gnome-keyring"
contains "xfce note" "$out" "Status Tray"
out=$(deps arch COSMIC)
contains "arch: pacman" "$out" "pacman -S --needed --noconfirm fontconfig webkit2gtk-4.1 gnome-keyring"
contains "cosmic note" "$out" "COSMIC"
for de in LXQt MATE Budgie; do
  out=$(deps ubuntu "$de")
  contains "$de has a tray note" "$out" "tray:"
done
: > "$FAKE_LOG"
out=$(deps ubuntu GNOME)
lacks "--check-deps never runs a package manager by itself" "$out" "Running:"
is_empty "--check-deps leaves no install in the log" "$(pmlog)"
out=$(PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.ubuntu" \
  XDG_CURRENT_DESKTOP=KDE sh "$PKG/install.sh" --check-deps --install-deps 2>&1 < /dev/null)
contains "--install-deps runs the package manager" "$(pmlog)" "install -y libfontconfig1 libwebkit2gtk-4.1-0 kwalletmanager"

# ---- default install: dependencies "just work" ------------------------------------------------------------------
# Root installs the missing pieces with the distro's own package names, no prompt.
out=$( export FAKE_ROOT=1; inst ubuntu ubuntu:GNOME ); rc=$?
rc_zero "root install on Ubuntu 24.04 exits 0" "$rc" "$out"
contains "Ubuntu 24.04 gets 4.1 and fontconfig and a keyring" "$(pmlog)" "install -y libfontconfig1 libwebkit2gtk-4.1-0 gnome-keyring"
contains "apt runs noninteractive" "$(pmlog)" "fe=noninteractive"
lacks "Ubuntu does not get the extension package" "$(pmlog)" "appindicator"
contains "Ubuntu install keeps the RESULT line last" "$(last_line "$out")" "RESULT: ok 1.0.0"

avail_only libfontconfig1 libwebkit2gtk-4.0-37 gnome-keyring
out=$( export FAKE_ROOT=1; inst ubuntu ubuntu:GNOME )
contains "Ubuntu 20.04 and Debian 11 fall back to WebKitGTK 4.0" "$(pmlog)" "install -y libfontconfig1 libwebkit2gtk-4.0-37 gnome-keyring"
lacks "4.0 fallback does not name 4.1" "$(pmlog)" "4.1"
avail_all

# Package lists are empty on a fresh machine: one apt-get update, then retry.
avail_only libfontconfig1
printf '%s\n' libwebkit2gtk-4.1-0 gnome-keyring > "$FAKE_AVAIL.after-update"
out=$( export FAKE_ROOT=1; inst ubuntu ubuntu:GNOME )
contains "empty apt lists trigger one apt-get update" "$(pmlog)" "apt-get fe=noninteractive update"
contains "the install proceeds after the update" "$(pmlog)" "install -y libfontconfig1 libwebkit2gtk-4.1-0 gnome-keyring"
avail_all

out=$( export FAKE_ROOT=1; inst fedora GNOME ); rc=$?
rc_zero "root install on Fedora exits 0" "$rc" "$out"
contains "Fedora gets webkit2gtk4.1 and the GNOME extension" "$(pmlog)" "dnf install -y fontconfig webkit2gtk4.1 gnome-keyring gnome-shell-extension-appindicator"
contains "extension: enable is explained after the install" "$out" "gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com"

avail_only fontconfig webkit2gtk3 gnome-keyring
out=$( export FAKE_ROOT=1; inst rocky GNOME:GNOME-Classic )
contains "RHEL/Rocky/Alma 8 and 9 use webkit2gtk3 (no 4.1)" "$(pmlog)" "dnf install -y fontconfig webkit2gtk3 gnome-keyring"
lacks "no EPEL is needed" "$(pmlog)$out" "epel"
lacks "no 4.1 package is requested on RHEL 8/9" "$(pmlog)" "webkit2gtk4.1"
contains "an unavailable optional extension is reported, not fatal" "$out" "RESULT: ok 1.0.0"
avail_all

out=$( export FAKE_ROOT=1; inst opensuse XFCE )
contains "openSUSE uses zypper names" "$(pmlog)" "zypper --non-interactive install libfontconfig1 libwebkit2gtk-4_1-0 gnome-keyring"
out=$( export FAKE_ROOT=1; inst arch XFCE )
contains "Arch uses pacman names" "$(pmlog)" "pacman -S --needed --noconfirm fontconfig webkit2gtk-4.1 gnome-keyring"
out=$( export FAKE_ROOT=1; inst ubuntu KDE )
contains "KDE gets a KWallet package, not gnome-keyring" "$(pmlog)" "install -y libfontconfig1 libwebkit2gtk-4.1-0 kwalletmanager"
lacks "KDE does not get gnome-keyring" "$(pmlog)" "gnome-keyring"

# Pieces that are present are never reinstalled.
out=$( export FAKE_ROOT=1 TOKENMON_DEPS_HAVE="fontconfig webkit keyring"; inst ubuntu XFCE )
is_empty "nothing is installed when everything is present" "$(pmlog)"
contains "all-present is said once" "$out" "all present"
out=$( export FAKE_ROOT=1 TOKENMON_DEPS_HAVE="fontconfig webkit"; inst ubuntu XFCE )
contains "only the keyring is installed when it alone is missing" "$(pmlog)" "install -y gnome-keyring"
lacks "present pieces are not in the command" "$(pmlog)" "libwebkit2gtk"
out=$( export FAKE_ROOT=1 TOKENMON_DEPS_HAVE="fontconfig keyring webkit"; inst fedora GNOME )
contains "GNOME without the extension installs just that" "$(pmlog)" "dnf install -y gnome-shell-extension-appindicator"
out=$( export FAKE_ROOT=1 TOKENMON_DEPS_HAVE="fontconfig keyring webkit appindicator"; inst fedora GNOME )
is_empty "GNOME with the extension installed needs nothing" "$(pmlog)"

# Without root: passwordless sudo installs; the user-level install is intact either way.
out=$( export FAKE_SUDO=nopass; inst ubuntu XFCE ); rc=$?
rc_zero "passwordless sudo install exits 0" "$rc" "$out"
contains "passwordless sudo installs the packages" "$(pmlog)" "install -y libfontconfig1"
lacks "passwordless sudo never prompts" "$(pmlog)" "sudo-password-prompt"
# The extension is enabled for the user when a session bus is reachable.
out=$( export FAKE_SUDO=nopass DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent; inst fedora GNOME )
contains "the extension is enabled for the user when a session bus exists" "$(pmlog)" "gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com"
contains "enabling is confirmed in plain words" "$out" "Tray extension enabled"
mkdir -p "$T/no-bus-runtime"
out=$( export FAKE_SUDO=nopass XDG_RUNTIME_DIR="$T/no-bus-runtime"; unset DBUS_SESSION_BUS_ADDRESS; inst fedora GNOME )
lacks "without a session bus the extension is not touched" "$(pmlog)" "gnome-extensions enable"

# Password sudo: on a terminal it asks once; without one, one plain line says what to run.
out=$( export FAKE_SUDO=pass TOKENMON_ASSUME_TTY=1; inst ubuntu XFCE ); rc=$?
rc_zero "sudo with a password on a terminal exits 0" "$rc" "$out"
contains "sudo asks for the password on a terminal" "$(pmlog)" "sudo-password-prompt"
contains "and then installs" "$(pmlog)" "install -y libfontconfig1"
for how in "no terminal" "--yes"; do
  if [ "$how" = "--yes" ]; then
    out=$( export FAKE_SUDO=pass TOKENMON_ASSUME_TTY=1; inst ubuntu XFCE --yes ); rc=$?
  else
    out=$( export FAKE_SUDO=pass TOKENMON_ASSUME_TTY=0; inst ubuntu XFCE ); rc=$?
  fi
  rc_zero "password sudo and $how: install still succeeds" "$rc" "$out"
  is_empty "password sudo and $how: no package manager and no prompt" "$(pmlog)"
  contains "password sudo and $how: the exact command is printed" "$out" "run once:  sudo apt-get install -y libfontconfig1 libwebkit2gtk-4.1-0 gnome-keyring"
  contains "password sudo and $how: the binary is installed" "$out" "Installed:"
  contains "password sudo and $how: RESULT is last" "$(last_line "$out")" "RESULT: ok 1.0.0"
  n=$(printf '%s\n' "$out" | grep -c 'run once')
  if [ "$n" -eq 1 ]; then pass "password sudo and $how: exactly one 'run once' line"; else fail "one run-once line ($n)" "$out"; fi
done
out=$( export FAKE_SUDO=pass TOKENMON_ASSUME_TTY=0; inst fedora GNOME )
contains "the one line also carries the extension enable command" "$out" "gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com"

# A failing package manager never breaks the install.
out=$( export FAKE_ROOT=1 FAKE_PM_FAIL=1; inst ubuntu XFCE ); rc=$?
rc_zero "a failing package manager still exits 0" "$rc" "$out"
contains "a failing package manager says how to retry" "$out" "To retry:"
contains "a failing package manager still ends with RESULT ok" "$(last_line "$out")" "RESULT: ok 1.0.0"
check "the binary is installed despite the failure" test -x "$(cat "$T/lasthome")/.local/bin/tokenmon"

# Optional pieces nobody ships are reported, not fatal.
avail_only
out=$( export FAKE_ROOT=1; inst ubuntu XFCE ); rc=$?
rc_zero "no available packages still exits 0" "$rc" "$out"
contains "unavailable pieces are named" "$out" "not available from your repositories"
is_empty "nothing is installed when nothing is available" "$(pmlog | grep install)"
avail_all

# --no-deps and --dry-run skip every package action.
out=$( export FAKE_ROOT=1; inst ubuntu XFCE --no-deps )
is_empty "--no-deps runs no package manager" "$(pmlog)"
lacks "--no-deps prints no dependency lines" "$out" "Runtime dependencies"
out=$( export FAKE_ROOT=1; inst ubuntu XFCE --dry-run )
is_empty "--dry-run runs no package manager" "$(pmlog)"

# Reinstalling the same version still finishes the runtime setup.
RH=$(mktemp -d "$T/dh.XXXXXX")
HOME="$RH" sh "$TREE10/install.sh" --user --no-deps >/dev/null 2>&1
: > "$FAKE_LOG"
out=$(HOME="$RH" FAKE_ROOT=1 PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.ubuntu" \
  XDG_CURRENT_DESKTOP=XFCE sh "$TREE10/install.sh" --user 2>&1 < /dev/null)
contains "a rerun says it is already installed" "$out" "already installed"
contains "a rerun still installs missing pieces" "$(pmlog)" "install -y libfontconfig1"
contains "a rerun keeps RESULT last" "$(last_line "$out")" "RESULT: ok 1.0.0"

# --update never prompts; it installs new needs only with root or passwordless sudo, else warns.
upd() { # upd ARGS...: update a fresh 1.0.0 install under the fake managers
  _uh=$(mktemp -d "$T/dh.XXXXXX")
  HOME="$_uh" sh "$TREE10/install.sh" --user --no-deps >/dev/null 2>&1
  : > "$FAKE_LOG"
  HOME="$_uh" PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.fedora" \
    XDG_CURRENT_DESKTOP=XFCE sh "$_uh/.local/lib/tokenmon/install.sh" --update --yes "$@" 2>&1 < /dev/null
}
out=$( export FAKE_ROOT=1; upd ); rc=$?
rc_zero "update as root exits 0" "$rc" "$out"
contains "update installs newly required pieces as root" "$(pmlog)" "dnf install -y fontconfig webkit2gtk4.1 gnome-keyring"
contains "update ends with RESULT" "$(last_line "$out")" "RESULT: ok 1.3.0"
out=$( export FAKE_SUDO=nopass; upd )
contains "update installs through passwordless sudo" "$(pmlog)" "dnf install -y"
out=$( export FAKE_SUDO=pass TOKENMON_ASSUME_TTY=1; upd ); rc=$?
rc_zero "update with password-only sudo exits 0" "$rc" "$out"
is_empty "update never prompts for a password even on a terminal" "$(pmlog)"
contains "update warns with the command instead" "$out" "run once: sudo dnf install -y"
contains "the warned update still ends with RESULT ok" "$(last_line "$out")" "RESULT: ok 1.3.0"
out=$( export FAKE_ROOT=1; upd --no-deps )
is_empty "update --no-deps installs nothing" "$(pmlog)"

printf '\n%s passed, %s failed\n' "$PASS" "$FAILN"
[ "$FAILN" -eq 0 ]
