#!/bin/sh
# Build tokenmon_<v>_<deb-arch>.deb from a tree made by stage-tree.sh --no-tar.
#
#   build-deb.sh TREE OUTDIR          TREE = .../tokenmon-linux-<v>-<arch>
#
# Needs dpkg-deb. Installs under /usr; the packaged app never self-updates (it
# only shows "update available"), so install.sh is not part of the package.
set -eu

TREE="${1:?usage: build-deb.sh TREE OUTDIR}"
OUT="${2:?usage: build-deb.sh TREE OUTDIR}"
command -v dpkg-deb >/dev/null 2>&1 || { echo "build-deb: dpkg-deb not found, skipping the .deb"; exit 3; }

VERSION=$(cat "$TREE/VERSION")
ARCH=$(cat "$TREE/ARCH")
case "$ARCH" in
  x86_64) DEB_ARCH=amd64 ;;
  aarch64) DEB_ARCH=arm64 ;;
  *) echo "build-deb: unsupported arch $ARCH" >&2; exit 1 ;;
esac

mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd -P)
STAGE=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-deb.XXXXXX")
trap 'rm -rf "${STAGE:?}"' EXIT

mkdir -p "$STAGE/usr" "$STAGE/DEBIAN"
for d in bin lib share; do cp -R "$TREE/$d" "$STAGE/usr/$d"; done
mkdir -p "$STAGE/usr/share/doc/tokenmon"
cp "$TREE/share/doc/tokenmon/LICENSE" "$STAGE/usr/share/doc/tokenmon/copyright"
rm -f "$STAGE/usr/share/doc/tokenmon/LICENSE"
chmod 755 "$STAGE"
find "$STAGE/usr" -type d -exec chmod 755 {} +

SIZE=$(du -sk "$STAGE/usr" | cut -f1)
cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: tokenmon
Version: $VERSION
Section: utils
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $SIZE
Depends: libc6 (>= 2.28), libfontconfig1, libxkbcommon0, libwebkit2gtk-4.1-0 | libwebkit2gtk-4.0-37
Recommends: gnome-keyring | kwalletmanager
Suggests: gnome-shell-extension-appindicator
Maintainer: TokenMon authors <https://tokenmon.xyz>
Homepage: https://tokenmon.xyz
Description: AI coding-tool usage monitor for the system tray
 TokenMon shows how much of your Claude, ChatGPT, Cursor, Grok, OpenRouter
 and OpenCode quota you have used and when it resets. Sign-in credentials
 are stored encrypted (in the desktop keyring when there is one).
CONTROL

dpkg-deb --root-owner-group -Zxz --build "$STAGE" "$OUT/tokenmon_${VERSION}_${DEB_ARCH}.deb" >/dev/null
echo "$OUT/tokenmon_${VERSION}_${DEB_ARCH}.deb"
