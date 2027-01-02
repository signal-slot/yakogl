#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# stall_dump_test.sh: build stall_dump_test.c (gc_render.c's stall dump on a
# register block that answers each offset with a value of its own) and check
# the "pm:" line: every value is its own register's, MODULE_CONTROLS (0x104)
# beside POWER_CONTROLS (0x100), and no read at or above 0x800. Then the
# "counter:" lines: a rising and a constant one of each counter, "not counting"
# for a shader counter that reads 0 twice, the
# gc_render_perf_select() setting the same after the dump, both selects 0 when
# a reset came between that setting and the dump, the same lines once
# from a GPU that draws with CONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK, and
# without it no register access in a run that does not stall. Host only, under
# a second.
#
# gate-row: row: host    vivante stall dump: the pm: line's registers, no CPU read at or above 0x800
# gate-row: run: driver/src/vivante/host/stall_dump_test.sh
#
#   stall_dump_test.sh [outdir]
#     outdir  default: a new directory under ${TMPDIR:-/tmp}, removed at the end
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../../.." && pwd)
if [ $# -gt 0 ]; then
  out=$1
  mkdir -p "$out"
else
  out=$(mktemp -d "${TMPDIR:-/tmp}/stall_dump_test.XXXXXX")
  trap 'rm -rf "$out"' EXIT
fi
cc=${CC:-cc}

# Only what the test calls is linked (--gc-sections): the rest of gc_render.c
# needs no stub here.
build() {  # build <program> [cc arguments]
  local o=$1
  shift
  "$cc" -std=gnu11 -O1 -Wall -Wextra -Werror -Wno-unused-parameter \
    -ffunction-sections -fdata-sections -Wl,--gc-sections \
    -I"$here/shim" -I"$here/.." -I"$root/driver/rust/include" \
    -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL=0 "$@" \
    -o "$out/$o" "$here/stall_dump_test.c"
}
build stall_dump_test
build counter_check -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_COUNTER_CHECK=1
"$out/stall_dump_test" >"$out/dump.txt" || { cat "$out/dump.txt"; exit 1; }

want='pm: POWER_CONTROLS 0xa5000100 MODULE_CONTROLS 0xa5000104 MODULE_STATUS 0xa5000108 PULSE_EATER 0xa500010c'
if [ "$(grep -cF "$want" "$out/dump.txt")" != 1 ] || ! grep -qx gc_ring_dump "$out/dump.txt"; then
  echo "FAIL  the stall dump lacks: $want"
  cat "$out/dump.txt"
  exit 1
fi
echo "ok    $want"

# lines <what> <program> <mode> <expected>: the run's exit status, and its
# counter and check lines, whole and in order
lines() {
  local got
  if ! "$out/$2" "$3" >"$out/$2-$3.txt"; then
    echo "FAIL  $1"; cat "$out/$2-$3.txt"; exit 1
  fi
  got=$(grep -E 'counter|^ok|^accesses' "$out/$2-$3.txt" | sed 's/^ *//')
  if [ "$got" != "$4" ]; then
    echo "FAIL  $1"; diff <(echo "$4") <(echo "$got") || true; exit 1
  fi
  echo "ok    $1"
}
lines "a running vertex shader rises (over the 32-bit wrap), the rasterizer and pixel side are constant" stall_dump_test dump \
'[err] counter: vertex shader instructions 4294966000 then 3704 after 5000 us: rising
[err] counter: rasterizer pixels 6000 then 6000 after 5000 us: constant
[err] counter: pixel shader instructions 2000 then 2000 after 5000 us: constant
[err] counter: pixels drawn 3000 then 3000 after 5000 us: constant
[err] counter: rasterizer quads 106000 then 106000 after 5000 us: constant
[err] counter: rasterizer primitives 306000 then 306000 after 5000 us: constant
ok    MC_PROFILE_CONFIG0/1 0x00000000 0x00000000 after the dump, none chosen'
lines "the other way round; the chosen perf setting is the same after the dump" stall_dump_test pixel \
'[err] counter: vertex shader instructions 4294966000 then 4294966000 after 5000 us: constant
[err] counter: rasterizer pixels 6000 then 11000 after 5000 us: rising
[err] counter: pixel shader instructions 7000 then 12000 after 5000 us: rising
[err] counter: pixels drawn 8000 then 13000 after 5000 us: rising
[err] counter: rasterizer quads 111000 then 116000 after 5000 us: rising
[err] counter: rasterizer primitives 316000 then 321000 after 5000 us: rising
ok    MC_PROFILE_CONFIG0/1 0x0a03000c 0x03020100 chosen, after the dump'
lines "a shader counter that reads 0 twice is not counting, the others are constant" stall_dump_test zero \
'[err] counter: vertex shader instructions 0 then 0 after 5000 us: not counting
[err] counter: rasterizer pixels 0 then 0 after 5000 us: constant
[err] counter: pixel shader instructions 0 then 0 after 5000 us: not counting
[err] counter: pixels drawn 0 then 0 after 5000 us: constant
[err] counter: rasterizer quads 0 then 0 after 5000 us: constant
[err] counter: rasterizer primitives 0 then 0 after 5000 us: constant
ok    MC_PROFILE_CONFIG0/1 0x00000000 0x00000000 after the dump, none chosen'
lines "a reset forgets both selects: the dump after it puts 0 back in both" stall_dump_test reset \
'[err] counter: vertex shader instructions 4294966000 then 4294966000 after 5000 us: constant
[err] counter: rasterizer pixels 6000 then 6000 after 5000 us: constant
[err] counter: pixel shader instructions 2000 then 2000 after 5000 us: constant
[err] counter: pixels drawn 3000 then 3000 after 5000 us: constant
[err] counter: rasterizer quads 106000 then 106000 after 5000 us: constant
[err] counter: rasterizer primitives 306000 then 306000 after 5000 us: constant
ok    MC_PROFILE_CONFIG0/1 0x00000000 0x00000000 chosen, reset, after the dump'
# the two accesses are gc_render_perf_select()'s own writes, CONFIG0 and CONFIG1
lines "option off, no stall: no register access but the perf setting's" stall_dump_test run \
'ok    MC_PROFILE_CONFIG0/1 0x00000000 0x00000000 after a reset
ok    MC_PROFILE_CONFIG0/1 0x0a03000c 0x03020100 chosen, after 160 submits
accesses 2, of them MC_PROFILE_CONFIG0 writes 1'
# 40 submits, a reset (the first pair is void), then 30 to the first read.
# 33: the perf setting's 2 writes, 3 steps x (2 selects + 2 x 3 reads), the
# setting's 2 put back and the first, void, step's 2 selects + 3 reads
lines "option on: the lines once from a GPU that draws, then the chosen setting" counter_check run \
'ok    MC_PROFILE_CONFIG0/1 0x00000000 0x00000000 after a reset
[inf] counter check: no stall, 30 submits between the reads
[inf] counter: vertex shader instructions 68704 then 98704 after 30000 us: rising
[inf] counter: rasterizer pixels 76000 then 106000 after 30000 us: rising
[inf] counter: pixel shader instructions 102000 then 132000 after 30000 us: rising
[inf] counter: pixels drawn 103000 then 133000 after 30000 us: rising
[inf] counter: rasterizer quads 206000 then 236000 after 30000 us: rising
[inf] counter: rasterizer primitives 436000 then 466000 after 30000 us: rising
ok    MC_PROFILE_CONFIG0/1 0x0a03000c 0x03020100 chosen, after 160 submits
accesses 33, of them MC_PROFILE_CONFIG0 writes 6'
