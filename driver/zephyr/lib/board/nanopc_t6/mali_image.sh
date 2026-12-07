#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mali_image.sh <sample> <name>: a GL image on the NanoPC-T6's Mali (gl_test:
# driver/samples/zephyr/gl_test, boards/nanopc_t6.conf; examples/triangle:
# the board layer, app.conf here): it builds with the CSF firmware embedded
# (tools/zephyr_image.sh --mali-fw; its link checks that WDT0 is armed before
# every init hook, check_early_hooks.cmake), and the image is one
# driver/tools/kexec-zephyr/nanopc-t6.sh would load: one watchdog marker, the
# RAM footprint (the AArch64 header's image_size) inside zephyr,sram (the
# window), and the file at most kexec_zephyr's 64 MiB (IMG_MAX). The file is
# also smaller than the carve-out: the OSAL's memory is .noinit
# (src/osal/zephyr_mali.c) and must not be in zephyr.bin, where the
# carve-out would count against IMG_MAX. The gate's rows are in the
# check.rows of the images' sources.
set -u
cd "$(dirname "$0")/../../../../.." || exit 2
[ $# -eq 2 ] || { echo "usage: driver/zephyr/lib/board/nanopc_t6/mali_image.sh <sample> <name>" >&2; exit 2; }
declare dir="build/zephyr-werror/$2" bin footprint size window marker carve
tools/zephyr_image.sh --mali-fw "${1##*/}" nanopc_t6 "$1" "$2" || exit $?
bin="$dir/zephyr/zephyr.bin"
marker=$(strings -n 20 "$bin" | grep -c '^yakogl-wdt: nanopc_t6 WDT0 armed at boot; ') || true
[ "$marker" = 1 ] || { echo "zephyr.bin carries the watchdog marker ${marker:-0} times, not once"; exit 1; }
footprint=$(od -A n -t u8 -j 16 -N 8 "$bin" | tr -d ' ')
size=$(stat -c %s "$bin")
window=$(sed -n 's/^CONFIG_SRAM_SIZE=//p' "$dir/zephyr/.config")
[ -n "$window" ] && [ "$footprint" -le $((window * 1024)) ] || {
  echo "the image needs $footprint bytes of RAM, zephyr,sram has ${window:-?} KiB"
  exit 1
}
[ "$size" -le $((64 << 20)) ] || { echo "zephyr.bin is $size bytes; kexec_zephyr reads at most 64 MiB"; exit 1; }
grep -q '^CONFIG_YAKOGL_GPU_MALI=y$' "$dir/zephyr/.config" || { echo "the image is not built for the Mali"; exit 1; }
carve=$(sed -n 's/^CONFIG_YAKOGL_MALI_CARVEOUT_BYTES=//p' "$dir/zephyr/.config")
[ -n "$carve" ] && [ "$size" -lt "$carve" ] || {
  echo "zephyr.bin is $size bytes, not under the carve-out's ${carve:-?}: the file holds the GPU's memory"
  exit 1
}
