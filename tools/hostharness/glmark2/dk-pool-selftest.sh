#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# dk-pool-selftest.sh: GM2_DK_POOL's objects (dk-build.sh) still compile from
# the driver's gc_render.c, zephyr_gc.c and board_stm32mp2.c, place blocks by
# their rules (dk_pool_selftest.c), and print the lines README.md describes.
# No glmark2 source and no library is needed; a few seconds.
#
# gate-row: row: host    glmark2 host harness: the STM32MP257F-DK's pool, frees and window (GM2_DK_POOL)
# gate-row: run: tools/hostharness/glmark2/dk-pool-selftest.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/dk-pool-selftest.XXXXXX")
trap 'rm -rf "$out"' EXIT

read -r phys bytes < <("$here/dk-build.sh" "$out")
[ -n "$bytes" ] || { echo "dk-pool-selftest: dk-build.sh failed"; exit 1; }
gcc -O1 -g -Wall -Wextra -Werror -std=gnu11 -DGM2_DK_POOL -I"$here" -I"$root/include" -I"$root/src/osal" \
  -I"$root/src/vivante" -o "$out/selftest" "$here/dk_pool_selftest.c" "$out"/dk-*.o
rc=0
"$out/selftest" > "$out/log" 2>&1 || rc=$?
cat "$out/log"
[ "$rc" = 0 ] || exit 1
want() { grep -qE -- "$1" "$out/log" || { echo "dk-pool-selftest: no line like: $1"; rc=1; }; }
want "^board: window 800x600 stride 3200 at ${phys:0:3}"
want '^gm2: dk-alloc gpu=0x[0-9a-f]{8} bytes=100 align=4096 call=selftest for=-$'
want '^glmark2-kick: \[selftest\] <default>: f=0 n=0 id=7 to=0x[0-9a-f]{8}/800x600 .* slot=0 cmd=.* arena=.* vs=.* fs='
want '^glmark2-kick: \[selftest\] <default>: f=1 n=0 '
want "^glmark2-mem: entry 0 end: osal\\(gc\\) mem: pool live [0-9]+, .* of $((bytes - 0x60000)) bytes"
exit "$rc"
