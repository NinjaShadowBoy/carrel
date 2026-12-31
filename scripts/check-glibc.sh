#!/usr/bin/env bash
# Fails when a Linux program needs a newer glibc than the oldest system Carrel
# supports (Ubuntu 22.04, Debian 12): it would not even start there. A version
# marked WEAK is optional: the program starts without it.
#   check-glibc.sh PROGRAM...
set -euo pipefail
OLDEST=2.35
for program in "$@"; do
  needs=$(readelf -VW "$program" | sed -nE '/Flags: WEAK/d; s/.*Name: GLIBC_([0-9.]+) .*/\1/p' | sort -Vu | tail -1)
  test -n "$needs"
  if [ "$(printf '%s\n' "$needs" "$OLDEST" | sort -V | tail -1)" != "$OLDEST" ]; then
    echo "$program needs glibc $needs; the oldest supported system has $OLDEST" >&2
    exit 1
  fi
  echo "$program: glibc $needs or newer"
done
