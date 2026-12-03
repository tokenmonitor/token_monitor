#!/bin/sh
# Fail when an ELF binary needs a glibc newer than the baseline.
#
#   check-glibc.sh BINARY [MAX]      MAX defaults to 2.28 (RHEL/Rocky/Alma 8)
#
# Reads the GLIBC_x.y[.z] version tags of the dynamic symbols (objdump -T, or
# readelf --dyn-syms when objdump is missing; OBJDUMP overrides the tool).
set -eu

BIN="${1:?usage: check-glibc.sh BINARY [MAX]}"
MAX="${2:-2.28}"
[ -f "$BIN" ] || { echo "check-glibc: no such file: $BIN" >&2; exit 2; }

if [ -n "${OBJDUMP:-}" ]; then
  syms=$("$OBJDUMP" -T "$BIN")
elif command -v objdump >/dev/null 2>&1; then
  syms=$(objdump -T "$BIN")
elif command -v readelf >/dev/null 2>&1; then
  syms=$(readelf --dyn-syms -W "$BIN")
else
  echo "check-glibc: need objdump or readelf" >&2
  exit 2
fi

versions=$(printf '%s\n' "$syms" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/^GLIBC_//' | sort -u || true)
if [ -z "$versions" ]; then
  echo "check-glibc: $BIN references no versioned glibc symbols (static or not an ELF?)"
  exit 0
fi
# Highest version: numeric sort on each dotted field.
highest=$(printf '%s\n' "$versions" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
top=$(printf '%s\n%s\n' "$highest" "$MAX" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
echo "check-glibc: $BIN needs GLIBC_$highest at most (limit GLIBC_$MAX)"
if [ "$top" != "$MAX" ] && [ "$highest" != "$MAX" ]; then
  echo "check-glibc: too new; symbols needing a later glibc than $MAX:" >&2
  printf '%s\n' "$syms" | grep "GLIBC_$highest" | head -n 10 >&2
  exit 1
fi
