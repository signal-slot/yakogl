#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# dk-build.sh: the objects of GM2_DK_POOL=1 (README.md, "The STM32MP257F-DK's
# addresses"): the allocator, the OSAL and the board layer of the DK's
# glmark2 image, unchanged, against their own host shims, and the GPU and
# display under them (dk_pool.c, dk_board.c). Used by run.sh and by
# dk-pool-selftest.sh.
#
# usage: dk-build.sh <outdir>
#   writes <outdir>/dk-{render,osal,pool,board}.o and prints the carve-out of
#   the image's overlay, "<address> <bytes>"
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
[ $# -eq 1 ] || { echo "usage: dk-build.sh <outdir>" >&2; exit 2; }
out=$1
viv="$ROOT/driver/src/vivante" brd="$ROOT/driver/zephyr/lib/board"
overlay="$ROOT/driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay"

# reg = <0xb0000000 0x0f000000>; of the overlay's gpu-carveout node
read -r phys bytes < <(sed -n '/gpu-carveout@/,/;/p' "$overlay" |
  sed -nE 's/^\s*reg = <(0x[0-9a-f]+) (0x[0-9a-f]+)>;.*/\1 \2/p') ||
  { echo "dk-build.sh: no gpu-carveout address and size in $overlay" >&2; exit 1; }

cc=(gcc -O1 -g -Wall -std=gnu11)
inc=(-I"$HERE" -I"$viv/host/shim" -I"$viv" -I"$ROOT/src/osal" -I"$ROOT/src/vivante" -I"$ROOT/include"
  -I"$ROOT/driver/samples/zephyr/glmark2/src" -idirafter "$brd/stm32mp2/host/shim"
  -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL=0 -DYAKOGL_OSAL_ZEPHYR -DGM2_DK_POOL)
"${cc[@]}" "${inc[@]}" -c "$viv/gc_render.c" -o "$out/dk-render.o"
"${cc[@]}" "${inc[@]}" -include "$HERE/dk_zephyr.h" -c "$ROOT/src/osal/zephyr_gc.c" -o "$out/dk-osal.o"
"${cc[@]}" "${inc[@]}" "-DGM2_DK_CARVEOUT_PHYS=${phys}u" "-DGM2_DK_CARVEOUT_BYTES=${bytes}u" \
  -c "$HERE/dk_pool.c" -o "$out/dk-pool.o"
# the board layer, as its show model builds it (stm32mp2/host/run.sh)
"${cc[@]}" -DGM2_DK_POOL -I"$HERE" -I"$brd/stm32mp2/host/shim" -I"$brd/include" -I"$brd/common" \
  -I"$brd/stm32mp2" -I"$ROOT/driver/include" -I"$ROOT/driver/rust/include" -I"$ROOT/include" \
  -DCONFIG_YAKOGL_BOARD=1 -DCONFIG_YAKOGL_BOARD_STM32MP2=1 -DCONFIG_YAKOGL_STM32MP2_WDOG=1 \
  -DCONFIG_YAKOGL_STM32MP2_DISPLAY=1 -DCONFIG_YAKOGL_DRV_GPU_VIVANTE=1 \
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=-1 -c "$HERE/dk_board.c" -o "$out/dk-board.o"
echo "$phys $((bytes))"
