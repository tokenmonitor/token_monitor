#!/bin/sh
# Build tokenmon-<v>-1.<arch>.rpm from a tree made by stage-tree.sh --no-tar.
#
#   build-rpm.sh TREE OUTDIR          TREE = .../tokenmon-linux-<v>-<arch>
#
# Needs rpmbuild. The binary is already built, so stripping, debuginfo and
# automatic dependency scanning are off (the scan would run host tools on a
# possibly foreign-architecture ELF); the requirements are listed by hand.
# WebKitGTK is a rich dependency: 4.1 where it exists (Fedora, RHEL 10), else
# webkit2gtk3 (RHEL, Rocky, Alma 8 and 9); rpm 4.12+ (RHEL 8 has 4.14).
set -eu

TREE="${1:?usage: build-rpm.sh TREE OUTDIR}"
OUT="${2:?usage: build-rpm.sh TREE OUTDIR}"
command -v rpmbuild >/dev/null 2>&1 || { echo "build-rpm: rpmbuild not found, skipping the .rpm"; exit 3; }

VERSION=$(cat "$TREE/VERSION")
ARCH=$(cat "$TREE/ARCH")
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd -P)
TREE=$(cd "$TREE" && pwd -P)
TOP=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-rpm.XXXXXX")
trap 'rm -rf "${TOP:?}"' EXIT
mkdir -p "$TOP/SPECS" "$TOP/BUILD" "$TOP/RPMS" "$TOP/BUILDROOT"

cat > "$TOP/SPECS/tokenmon.spec" <<SPEC
%global debug_package %{nil}
%global __os_install_post %{nil}
AutoReqProv: no
Name: tokenmon
Version: $VERSION
Release: 1
Summary: AI coding-tool usage monitor for the system tray
License: MIT
URL: https://tokenmon.xyz
Requires: glibc >= 2.28
Requires: fontconfig
Requires: libxkbcommon
Requires: (webkit2gtk4.1 or webkit2gtk3)
Recommends: gnome-keyring
Suggests: gnome-shell-extension-appindicator

%description
TokenMon shows how much of your Claude, ChatGPT, Cursor, Grok, OpenRouter and
OpenCode quota you have used and when it resets. Sign-in credentials are
stored encrypted (in the desktop keyring when there is one).

%install
mkdir -p %{buildroot}/usr
cp -R "$TREE/bin" "$TREE/lib" "$TREE/share" %{buildroot}/usr/
mkdir -p %{buildroot}/usr/share/licenses/tokenmon
mv %{buildroot}/usr/share/doc/tokenmon/LICENSE %{buildroot}/usr/share/licenses/tokenmon/LICENSE

%files
%license /usr/share/licenses/tokenmon/LICENSE
/usr/bin/tokenmon
/usr/lib/tokenmon
/usr/share/applications/tokenmon.desktop
/usr/share/icons/hicolor
/usr/share/metainfo/xyz.tokenmon.TokenMon.metainfo.xml
%doc /usr/share/doc/tokenmon

%changelog
* $(LC_ALL=C date -u '+%a %b %d %Y') TokenMon authors - $VERSION-1
- Release $VERSION
SPEC

rpmbuild -bb --quiet --target "$ARCH" --define "_topdir $TOP" "$TOP/SPECS/tokenmon.spec"
cp "$TOP"/RPMS/*/tokenmon-*.rpm "$OUT/"
ls "$OUT"/tokenmon-"$VERSION"-1.*.rpm
