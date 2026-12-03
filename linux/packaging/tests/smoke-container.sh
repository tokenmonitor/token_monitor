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
