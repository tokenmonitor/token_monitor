#!/bin/sh
# Cross-checks the Linux crates from macOS (or another host) with zig as the C
# compiler, e.g.
#   linux/scripts/xcargo.sh clippy -p tokenmon-linux --all-targets -- -D warnings
#   linux/scripts/xcargo.sh check -p tokenmon-platform-linux
# It type-checks and lints; it does not link a runnable program. Needs
# `brew install zig` (or zig on PATH) and `rustup target add
# x86_64-unknown-linux-gnu`. The fontconfig library is faked for pkg-config
# because only its headers' presence matters when nothing is linked.
set -eu
command -v zig >/dev/null 2>&1 || { echo "xcargo.sh: zig is not installed" >&2; exit 1; }
work="${TMPDIR:-/tmp}/tokenmon-xcargo"
mkdir -p "$work/pc"
cat >"$work/pc/fontconfig.pc" <<'PC'
Name: fontconfig
Description: stand-in for a cross check
Version: 2.13.1
Libs: -lfontconfig
Cflags:
PC
# zig cc for glibc 2.28, dropping the --target flag the cc crate adds.
cat >"$work/zcc" <<'ZCC'
#!/bin/sh
args=""
for a in "$@"; do case "$a" in --target=*) ;; *) args="$args '$a'";; esac; done
eval exec zig cc -target x86_64-linux-gnu.2.28 $args
ZCC
printf '#!/bin/sh\nexec zig ar "$@"\n' >"$work/zar"
chmod +x "$work/zcc" "$work/zar"
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_PATH="$work/pc"
export CC_x86_64_unknown_linux_gnu="$work/zcc" AR_x86_64_unknown_linux_gnu="$work/zar"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$work/zcc"
sub="$1"
shift
exec cargo "$sub" --target x86_64-unknown-linux-gnu "$@"
