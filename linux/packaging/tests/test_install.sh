#!/bin/sh
# Tests for install.sh and stage-tree.sh. Plain POSIX sh; runs on Linux and macOS.
# Builds fake releases (a shell script stands in for the tokenmon binary), serves
# them with python3 -m http.server and drives install, update, downgrade refusal,
# checksum failure, uninstall and the dependency report.
#
#   sh linux/packaging/tests/test_install.sh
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
cat > "$T/serve.py" <<'PY'
import http.server, os, sys
os.chdir(sys.argv[1])
srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), http.server.SimpleHTTPRequestHandler)
open(sys.argv[2], "w").write(str(srv.server_address[1]))
srv.serve_forever()
PY
python3 "$T/serve.py" "$SRV" "$T/port" >/dev/null 2>&1 &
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

# ---- dependency report per distro and desktop ----------------------------------------------------------------
STUBS="$T/stubs"
mkdir -p "$STUBS"
for c in apt-get dnf yum zypper pacman sudo; do printf '#!/bin/sh\nexit 0\n' > "$STUBS/$c"; chmod +x "$STUBS/$c"; done
deps() { # deps FIXTURE DESKTOP
  PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.$1" \
    XDG_CURRENT_DESKTOP="$2" sh "$PKG/install.sh" --check-deps 2>&1 < /dev/null
}
out=$(deps ubuntu ubuntu:GNOME)
contains "ubuntu: apt command" "$out" "apt-get install -y libwebkit2gtk-4.1-0 gnome-keyring"
contains "ubuntu: appindicator is already on" "$out" "enabled by default"
out=$(deps mint X-Cinnamon)
contains "mint is detected as debian family" "$out" "family: debian"
contains "cinnamon: XApp note" "$out" "XApp"
out=$(deps fedora GNOME)
contains "fedora: dnf command" "$out" "dnf install -y webkit2gtk4.1 gnome-keyring"
contains "fedora: appindicator package command" "$out" "dnf install -y gnome-shell-extension-appindicator"
contains "fedora: extension enable command" "$out" "gnome-extensions enable appindicatorsupport@rgcjonas.gmail.com"
out=$(deps rocky KDE)
contains "rocky is detected as rhel family" "$out" "family: rhel"
contains "rocky: dnf" "$out" "dnf install -y webkit2gtk4.1"
contains "kde: native tray" "$out" "natively"
out=$(deps opensuse XFCE)
contains "opensuse: zypper" "$out" "zypper --non-interactive install libwebkit2gtk-4_1-0 gnome-keyring"
contains "xfce note" "$out" "Status Tray"
out=$(deps arch COSMIC)
contains "arch: pacman" "$out" "pacman -S --needed --noconfirm webkit2gtk-4.1 gnome-keyring"
contains "cosmic note" "$out" "COSMIC"
for de in LXQt MATE Budgie; do
  out=$(deps ubuntu "$de")
  contains "$de has a tray note" "$out" "tray:"
done
out=$(deps ubuntu GNOME)
lacks "deps are only reported, never run, without --install-deps" "$out" "Running:"

# --install-deps runs the stubbed package manager (records its arguments).
printf '#!/bin/sh\necho "$@" >> "%s/apt.log"\n' "$T" > "$STUBS/apt-get"
printf '#!/bin/sh\nexec "$@"\n' > "$STUBS/sudo"
chmod +x "$STUBS/apt-get" "$STUBS/sudo"
PATH="$STUBS:$PATH" TOKENMON_DEPS_PROBE=none TOKENMON_OS_RELEASE="$HERE/fixtures/os-release.ubuntu" \
  XDG_CURRENT_DESKTOP=KDE sh "$PKG/install.sh" --check-deps --install-deps >/dev/null 2>&1 < /dev/null
contains "--install-deps runs the package manager" "$(cat "$T/apt.log" 2>/dev/null)" "install -y libwebkit2gtk-4.1-0 gnome-keyring"

printf '\n%s passed, %s failed\n' "$PASS" "$FAILN"
[ "$FAILN" -eq 0 ]
