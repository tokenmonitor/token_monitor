#!/bin/sh
# Builds TokenMon.app (bundle id com.modelmonitor.app) from the tokenmon-macos
# crate, with the app icon, and signs it.
#
# Usage: macos/rust/scripts/bundle.sh [--features femtovg|skia] [OUT_DIR]
# Output: OUT_DIR/TokenMon.app   (default OUT_DIR: target/macos)
# Signing: CODESIGN_IDENTITY, else the first "Developer ID Application"
# identity in the keychain (hardened runtime, secure timestamp), else ad hoc.
set -eu

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
FEATURES=""
if [ "${1:-}" = "--features" ]; then FEATURES="--features $2"; shift 2; fi
OUT=${1:-$ROOT/target/macos}
APP="$OUT/TokenMon.app"
ICON_SOURCE="$ROOT/macos/swift/scripts/app-icon-source.png"

cd "$ROOT"
# shellcheck disable=SC2086
cargo build --release --locked -p tokenmon-macos $FEATURES
BIN="$ROOT/target/release/tokenmon-macos"

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/tokenmon-macos"
"$BIN" --print-info-plist > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

ICONSET=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-icon.XXXXXX")/AppIcon.iconset
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$ICON_SOURCE" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$ICON_SOURCE" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$ICONSET")"

IDENTITY=${CODESIGN_IDENTITY:-$(security find-identity -v -p codesigning 2>/dev/null \
  | sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -1)}
if [ -n "$IDENTITY" ] && [ "$IDENTITY" != "-" ]; then
  codesign --force --timestamp --options runtime --sign "$IDENTITY" \
    --identifier com.modelmonitor.app "$APP"
  echo "Signed with: $IDENTITY"
else
  codesign --force --sign - --identifier com.modelmonitor.app "$APP"
  echo "No Developer ID: signed ad hoc"
fi
codesign --verify --strict "$APP"
echo "$APP"
