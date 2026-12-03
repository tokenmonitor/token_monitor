#!/bin/sh
# Runs INSIDE a distro container (see linux-ci.yml): installs the built tarball
# system-wide, updates it from a fake newer release, then uninstalls.
#
#   /pkg                  the built tokenmon-linux-<v>-<arch>.tar.gz
#   TOKENMON_RELEASE_BASE_URL, FAKE_VERSION   the fake release host and version
set -eu

step() { printf '\n== %s\n' "$*"; }

# Packages a minimal image lacks: curl for --update, tar, and the shared
# libraries tokenmon links against (the installer's own deps step is off).
# shellcheck source=/dev/null
. /etc/os-release
ID_LIKE="${ID_LIKE:-}"
step "image: ${PRETTY_NAME:-$ID}"
case " $ID $ID_LIKE " in
  *" debian "* | *" ubuntu "*)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends curl ca-certificates tar gzip libfontconfig1 libxkbcommon0 >/dev/null
    ;;
  *" rhel "* | *" fedora "*)
    pm=dnf
    command -v dnf >/dev/null 2>&1 || pm=yum
    # curl-minimal ships on most images and conflicts with the full curl package.
    command -v curl >/dev/null 2>&1 || $pm install -y curl >/dev/null
    $pm install -y tar gzip fontconfig libxkbcommon >/dev/null
    ;;
  *) echo "smoke: unsupported image $ID" >&2; exit 1 ;;
esac

for tarball in /pkg/tokenmon-linux-*.tar.gz; do break; done
work=$(mktemp -d)
tar -xzf "$tarball" -C "$work"
for tree in "$work"/tokenmon-linux-*; do break; done

step "install.sh --system --yes --no-deps"
sh "$tree/install.sh" --system --yes --no-deps | tee "$work/install.log"
grep -q '^RESULT: ok ' "$work/install.log"
installed=$(sed -n 's/^RESULT: ok //p' "$work/install.log" | tail -n 1)

step "installed file (informational)"
ls -l /usr/local/bin/ || true
find / -xdev -name 'tokenmon*' 2>/dev/null | head -30 || true
cat /usr/local/share/tokenmon/install-manifest 2>/dev/null | head -20 || true
if command -v readelf >/dev/null 2>&1; then
  readelf -l /usr/local/bin/tokenmon 2>&1 | grep -i interpreter || true
fi
ls -l /lib64/ld-linux* /lib/ld-linux* 2>&1 || true

step "ldd (informational)"
ldd /usr/local/bin/tokenmon || true
if ldd /usr/local/bin/tokenmon 2>&1 | grep -q 'not found'; then
  echo "smoke: tokenmon has unresolved libraries on this image" >&2
  exit 1
fi

step "tokenmon --version"
/usr/local/bin/tokenmon --version
test -x /usr/local/lib/tokenmon/install.sh
test -f /usr/local/share/applications/tokenmon.desktop
test -f /usr/local/share/icons/hicolor/256x256/apps/tokenmon.png
test -f /usr/local/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml
grep -q '^Exec=/usr/local/bin/tokenmon$' /usr/local/share/applications/tokenmon.desktop

# The web sign-in helpers: install the WebKitGTK runtime this distro family
# ships, then each helper that matches it must start (--version exits 0 before
# any display is touched, so this proves every shared library resolves). A
# helper whose WebKitGTK is absent must fail the way the app expects when it
# falls back to the other helper: exit 127 from the dynamic linker.
step "sign-in helpers (WebKitGTK runtime for ${ID}:${VERSION_ID:-?})"
helper_lib=/usr/local/lib/tokenmon
helper41=$helper_lib/tokenmon-signin
helper40=$helper_lib/tokenmon-signin-webkit40
want41=0
want40=0
case "$ID:${VERSION_ID%%.*}" in
  ubuntu:22) want40=1 ;;
  ubuntu:24 | fedora:*) want41=1 ;;
  debian:12) want40=1; want41=1 ;;
  rocky:8 | rocky:9 | almalinux:9) want40=1 ;;
  *) echo "smoke: no helper expectation for $ID:${VERSION_ID:-?}; probing nothing" ;;
esac
runtime_install() {
  case " $ID $ID_LIKE " in
    *" debian "* | *" ubuntu "*)
      if [ "$1" = 40 ]; then apt-get install -y -qq --no-install-recommends libwebkit2gtk-4.0-37 >/dev/null
      else apt-get install -y -qq --no-install-recommends libwebkit2gtk-4.1-0 >/dev/null; fi ;;
    *)
      if [ "$1" = 40 ]; then $pm install -y webkit2gtk3 >/dev/null
      else $pm install -y webkit2gtk4.1 >/dev/null; fi ;;
  esac
}
probe_runs() { # helper path, name
  test -x "$1" || { echo "smoke: $1 is not installed" >&2; exit 1; }
  ldd "$1" | grep -E 'libwebkit2gtk' || true
  if ldd "$1" 2>&1 | grep -q 'not found'; then
    echo "smoke: $2 has unresolved libraries on this image" >&2
    exit 1
  fi
  "$1" --version | grep -q "^$2 "
}
probe_fails() { # helper path, name: WebKitGTK absent, the loader says so
  test -x "$1" || { echo "smoke: $1 is not installed" >&2; exit 1; }
  rc=0
  err=$("$1" --version 2>&1) || rc=$?
  echo "$2 without its WebKitGTK: exit $rc: $err"
  [ "$rc" -eq 127 ] || { echo "smoke: $2 did not fail with 127 (the app's fallback signal)" >&2; exit 1; }
}
pm=${pm:-dnf}
command -v dnf >/dev/null 2>&1 || pm=yum
if [ "$want40" -eq 1 ]; then runtime_install 40; fi
if [ "$want41" -eq 1 ]; then runtime_install 41; fi
if [ "$want40" -eq 1 ]; then probe_runs "$helper40" tokenmon-signin-webkit40; else echo "no 4.0 runtime expected here"; fi
if [ "$want41" -eq 1 ]; then probe_runs "$helper41" tokenmon-signin; fi
if [ "$want41" -eq 0 ] && [ "$want40" -eq 1 ]; then probe_fails "$helper41" tokenmon-signin; fi

step "dependency report"
sh "$tree/install.sh" --check-deps || true

step "install.sh --update --yes (fake release $FAKE_VERSION)"
/usr/local/lib/tokenmon/install.sh --update --yes --no-deps | tee "$work/update.log"
grep -q "^RESULT: ok $FAKE_VERSION\$" "$work/update.log"
grep -q "^version=$FAKE_VERSION\$" /usr/local/share/tokenmon/install-manifest
/usr/local/bin/tokenmon --version

step "update again is a no-op, downgrade is refused"
/usr/local/lib/tokenmon/install.sh --update --yes --no-deps | grep -q "^RESULT: ok $FAKE_VERSION\$"
if /usr/local/lib/tokenmon/install.sh --update --yes --no-deps --to "$installed" | grep -q '^RESULT: ok'; then
  echo "smoke: a downgrade was not refused" >&2
  exit 1
fi

step "install.sh --uninstall"
/usr/local/lib/tokenmon/install.sh --uninstall --yes | tee "$work/uninstall.log"
grep -q '^RESULT: ok uninstalled$' "$work/uninstall.log"
test ! -e /usr/local/bin/tokenmon
test ! -e /usr/local/lib/tokenmon
test ! -e /usr/local/share/tokenmon/install-manifest
test ! -e /usr/local/share/applications/tokenmon.desktop

printf '\nsmoke passed\n'
