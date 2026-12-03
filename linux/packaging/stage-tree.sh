#!/bin/sh
# Stage the TokenMon Linux tree and pack it:
#
#   stage-tree.sh --version X.Y.Z --arch x86_64|aarch64 --bin PATH/tokenmon \
#                 [--signin PATH/tokenmon-signin]
#                 [--signin40 PATH/tokenmon-signin-webkit40] --out DIR [--no-tar]
#
# Writes DIR/tokenmon-linux-<v>-<arch>/ (bin/, lib/tokenmon/, share/, install.sh,
# VERSION, ARCH, LICENSE) and DIR/tokenmon-linux-<v>-<arch>.tar.gz. The same
# tree feeds the .deb and .rpm (build-deb.sh, build-rpm.sh). POSIX sh.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd -P)
ROOT=$(cd "$HERE/../.." && pwd -P)
VERSION=""
ARCH=""
BIN=""
SIGNIN=""
SIGNIN40=""
OUT=""
TAR=1

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="$2"; shift ;;
    --arch) ARCH="$2"; shift ;;
    --bin) BIN="$2"; shift ;;
    --signin) SIGNIN="$2"; shift ;;
    --signin40) SIGNIN40="$2"; shift ;;
    --out) OUT="$2"; shift ;;
    --no-tar) TAR=0 ;;
    *) echo "stage-tree.sh: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
[ -n "$VERSION" ] && [ -n "$ARCH" ] && [ -n "$BIN" ] && [ -n "$OUT" ] || {
  echo "usage: stage-tree.sh --version V --arch A --bin tokenmon [--signin helper41] [--signin40 helper40] --out DIR" >&2
  exit 2
}
[ -f "$BIN" ] || { echo "stage-tree.sh: no such binary: $BIN" >&2; exit 1; }
[ -z "$SIGNIN" ] || [ -f "$SIGNIN" ] || { echo "stage-tree.sh: no such helper: $SIGNIN" >&2; exit 1; }
[ -z "$SIGNIN40" ] || [ -f "$SIGNIN40" ] || { echo "stage-tree.sh: no such helper: $SIGNIN40" >&2; exit 1; }

NAME="tokenmon-linux-$VERSION-$ARCH"
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd -P)
TREE="$OUT/$NAME"
rm -rf "${TREE:?}" "${OUT:?}/$NAME.tar.gz"
mkdir -p "$TREE/bin" "$TREE/lib/tokenmon" "$TREE/share/applications" \
  "$TREE/share/metainfo" "$TREE/share/doc/tokenmon"

cp "$BIN" "$TREE/bin/tokenmon"
chmod 755 "$TREE/bin/tokenmon"
if [ -n "$SIGNIN" ]; then
  cp "$SIGNIN" "$TREE/lib/tokenmon/tokenmon-signin"
  chmod 755 "$TREE/lib/tokenmon/tokenmon-signin"
fi
# The helper for WebKitGTK 4.0 (RHEL, Rocky, Alma 8 and 9, Ubuntu 22.04,
# Debian 11 and 12); the app starts it when the 4.1 helper cannot load.
if [ -n "$SIGNIN40" ]; then
  cp "$SIGNIN40" "$TREE/lib/tokenmon/tokenmon-signin-webkit40"
  chmod 755 "$TREE/lib/tokenmon/tokenmon-signin-webkit40"
fi

cp "$HERE/share/applications/tokenmon.desktop" "$TREE/share/applications/tokenmon.desktop"
DATE=$(date -u +%Y-%m-%d)
sed -e "s/@VERSION@/$VERSION/g" -e "s/@DATE@/$DATE/g" \
  "$HERE/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml" \
  > "$TREE/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml"
chmod 644 "$TREE/share/applications/tokenmon.desktop" "$TREE/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml"

for dir in "$HERE"/icons/*x*; do
  size=$(basename "$dir")
  mkdir -p "$TREE/share/icons/hicolor/$size/apps"
  cp "$dir/tokenmon.png" "$TREE/share/icons/hicolor/$size/apps/tokenmon.png"
  chmod 644 "$TREE/share/icons/hicolor/$size/apps/tokenmon.png"
done
if [ -f "$HERE/icons/scalable/tokenmon.svg" ]; then
  mkdir -p "$TREE/share/icons/hicolor/scalable/apps"
  cp "$HERE/icons/scalable/tokenmon.svg" "$TREE/share/icons/hicolor/scalable/apps/tokenmon.svg"
fi

cp "$ROOT/LICENSE" "$TREE/share/doc/tokenmon/LICENSE"
cp "$ROOT/linux/README.md" "$TREE/share/doc/tokenmon/README.md" 2>/dev/null || true
chmod 644 "$TREE"/share/doc/tokenmon/*

sed "s/@VERSION@/$VERSION/" "$HERE/install.sh" > "$TREE/install.sh"
chmod 755 "$TREE/install.sh"
# The installer reads these with `cat`; keep them newline-free.
printf '%s' "$VERSION" > "$TREE/VERSION"
printf '%s' "$ARCH" > "$TREE/ARCH"

if [ "$TAR" -eq 1 ]; then
  if tar --version 2>/dev/null | grep -q GNU; then
    tar --owner=0 --group=0 --numeric-owner --sort=name -czf "$OUT/$NAME.tar.gz" -C "$OUT" "$NAME"
  else
    tar --uid 0 --gid 0 -czf "$OUT/$NAME.tar.gz" -C "$OUT" "$NAME"
  fi
  echo "$OUT/$NAME.tar.gz"
else
  echo "$TREE"
fi
