#!/bin/sh
# Lay out a fake, newer GitHub release for the container smoke tests.
#
#   prepare-smoke.sh PKGDIR SRVDIR FAKE_VERSION
#
# PKGDIR holds a built tokenmon-linux-<v>-<arch>.tar.gz. The same binary is
# repackaged as FAKE_VERSION under SRVDIR/download/linux-vFAKE_VERSION/ with its
# SHA256SUMS, next to a releases.json shaped like the GitHub API list (plus a
# Mac and a Windows tag the Linux updater must ignore).
set -eu

PKG="${1:?usage: prepare-smoke.sh PKGDIR SRVDIR FAKE_VERSION}"
SRV="${2:?}"
FAKE="${3:?}"
HERE=$(cd "$(dirname "$0")" && pwd -P)
STAGE="$HERE/../stage-tree.sh"

for tarball in "$PKG"/tokenmon-linux-*.tar.gz; do break; done
name=$(basename "$tarball" .tar.gz)           # tokenmon-linux-<v>-<arch>
arch=${name##*-}
work=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-smoke.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT
tar -xzf "$tarball" -C "$work"
tree="$work/$name"

signin=""
[ -f "$tree/lib/tokenmon/tokenmon-signin" ] && signin="$tree/lib/tokenmon/tokenmon-signin"
sh "$STAGE" --version "$FAKE" --arch "$arch" --bin "$tree/bin/tokenmon" \
  ${signin:+--signin "$signin"} --out "$work/out" >/dev/null

dir="$SRV/download/linux-v$FAKE"
mkdir -p "$dir"
cp "$work/out/tokenmon-linux-$FAKE-$arch.tar.gz" "$dir/"
(
  cd "$dir"
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "tokenmon-linux-$FAKE-$arch.tar.gz"; else shasum -a 256 "tokenmon-linux-$FAKE-$arch.tar.gz"; fi
) > "$dir/SHA256SUMS"
printf '[{"tag_name": "linux-v%s"},{"tag_name": "v9.9.9"},{"tag_name": "windows-v9.9.9"}]' "$FAKE" > "$SRV/releases.json"
echo "fake release $FAKE ($arch) ready in $SRV"
