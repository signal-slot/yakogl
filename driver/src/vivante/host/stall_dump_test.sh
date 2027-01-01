#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# stall_dump_test.sh: build stall_dump_test.c (gc_render.c's stall dump on a
# register block that answers each offset with a value of its own) and check
# the "pm:" line: every value is its own register's, MODULE_CONTROLS (0x104)
# beside POWER_CONTROLS (0x100), and no read at or above 0x800. Host only,
# under a second.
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

# Only the dump is linked (--gc-sections): the rest of gc_render.c needs no
# stub here.
"$cc" -std=gnu11 -O1 -Wall -Wextra -Werror -Wno-unused-parameter \
  -ffunction-sections -fdata-sections -Wl,--gc-sections \
  -I"$here/shim" -I"$here/.." -I"$root/driver/rust/include" \
  -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL=0 \
  -o "$out/stall_dump_test" "$here/stall_dump_test.c"
"$out/stall_dump_test" >"$out/dump.txt" || { cat "$out/dump.txt"; exit 1; }

want='pm: POWER_CONTROLS 0xa5000100 MODULE_CONTROLS 0xa5000104 MODULE_STATUS 0xa5000108 PULSE_EATER 0xa500010c'
if [ "$(grep -cF "$want" "$out/dump.txt")" != 1 ] || ! grep -qx gc_ring_dump "$out/dump.txt"; then
  echo "FAIL  the stall dump lacks: $want"
  cat "$out/dump.txt"
  exit 1
fi
echo "ok    $want"
