#!/bin/sh
# check-glibc.sh with a stub objdump, so it runs on any host.
set -u
HERE=$(cd "$(dirname "$0")" && pwd -P)
CHECK="$HERE/../../scripts/check-glibc.sh"
T=$(mktemp -d "${TMPDIR:-/tmp}/tokenmon-glibc.XXXXXX")
trap 'rm -rf "${T:?}"' EXIT
FAILN=0
: > "$T/bin"

stub() { # stub "symbol lines"
  printf '#!/bin/sh\ncat <<"X"\n%s\nX\n' "$1" > "$T/objdump"
  chmod +x "$T/objdump"
}
expect() { # expect NAME EXPECTED_RC [max]
  OBJDUMP="$T/objdump" sh "$CHECK" "$T/bin" ${3:+"$3"} >/dev/null 2>&1
  rc=$?
  if [ "$rc" -eq "$2" ]; then echo "ok   $1"; else echo "FAIL $1 (rc $rc, wanted $2)"; FAILN=$((FAILN + 1)); fi
}

stub "0000 g DF .text 0000 GLIBC_2.2.5 memcpy
0000 g DF .text 0000 GLIBC_2.17 clock_gettime
0000 g DF .text 0000 GLIBC_2.28 fcntl"
expect "2.28 is accepted at the 2.28 baseline" 0
stub "0000 g DF .text 0000 GLIBC_2.9 pipe2
0000 g DF .text 0000 GLIBC_2.34 pthread_create"
expect "2.34 is rejected" 1
stub "0000 g DF .text 0000 GLIBC_2.4 x
0000 g DF .text 0000 GLIBC_2.100 y"
expect "2.100 sorts above 2.28 numerically" 1
stub "0000 g DF .text 0000 GLIBC_2.35 x"
expect "a higher explicit limit accepts it" 0 2.35
stub "0000 g DF .text 0000 GLIBC_2.9 x"
expect "a lower version is accepted" 0
stub "no versions here"
expect "a binary without glibc symbols passes" 0
printf '%s failed\n' "$FAILN"
[ "$FAILN" -eq 0 ]
