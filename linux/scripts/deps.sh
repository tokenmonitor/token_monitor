#!/bin/bash
# Install the packages the Linux client's CI and packaging jobs need on an
# Ubuntu runner (or any apt-based machine).
#
#   linux/scripts/deps.sh build     Slint's -sys libraries (common/scripts/ci/linux-deps.sh)
#   linux/scripts/deps.sh helper    WebKitGTK 4.1, GTK 3 and libsoup 3 for tokenmon-signin
#   linux/scripts/deps.sh helper40 WebKitGTK 4.0 and libsoup 2 for tokenmon-signin-webkit40 (Ubuntu 22.04 / Debian 12;
#                                   the release builds that helper in rockylinux:8 instead, see linux-release.yml)
#   linux/scripts/deps.sh tools     shellcheck, dpkg-dev, rpm, binutils (objdump), zig for cargo-zigbuild
#   linux/scripts/deps.sh all
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
# Pinned: cargo-zigbuild drives this zig to link against an old glibc.
ZIG_VERSION="0.13.0"

apt_install() {
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$@"
}

build() { bash "$ROOT/common/scripts/ci/linux-deps.sh"; }

helper() {
  apt_install pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libssl-dev
}

helper40() {
  apt_install pkg-config libwebkit2gtk-4.0-dev libgtk-3-dev libsoup2.4-dev libssl-dev
}

tools() {
  apt_install shellcheck dpkg-dev rpm binutils python3-pip xz-utils
  # zig from PyPI at a pinned version: no PPA and no unpinned action.
  python3 -m pip install --user --break-system-packages "ziglang==$ZIG_VERSION"
  # cargo-zigbuild finds it as `python3 -m ziglang`.
}

case "${1:-all}" in
  build) build ;;
  helper) helper ;;
  helper40) helper40 ;;
  tools) tools ;;
  all) build; helper; tools ;;
  *) echo "usage: deps.sh build|helper|helper40|tools|all" >&2; exit 2 ;;
esac
