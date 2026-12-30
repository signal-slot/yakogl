#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# run.sh: build show_model.c with board_stm32mp2.c (unchanged) against the
# fake LTDC and run it three times: one frame boundary per board_show on the
# in-place and the copy path, and the pace that follows; a window smaller
# than the mode through the layer window; a window of the mode's size in
# EGL's ring of three (show_model.c's header).
# Host only, under a second: the fake runs on a simulated clock.
#
#   run.sh [board_stm32mp2.c] [outdir]
#     board_stm32mp2.c  default: the tree's. An older one (git show
#                       <rev>:driver/zephyr/lib/board/stm32mp2/board_stm32mp2.c)
#                       shows what it did; its checks may fail.
#     outdir            default: a new directory under ${TMPDIR:-/tmp}
#
# Exit 0 when every run printed "stm32mp2_show_model: N checks, 0 failed";
# 1 otherwise.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../../../../.." && pwd)
board=$(realpath "${1:-$here/../board_stm32mp2.c}")
out=${2:-$(mktemp -d "${TMPDIR:-/tmp}/mp2_show_model.XXXXXX")}
mkdir -p "$out"
cc=${CC:-cc}

"$cc" -std=gnu11 -g -O1 -Wall -Wextra -Werror \
  -fsanitize=address,undefined -fno-sanitize-recover=undefined \
  -I"$here/shim" -I"$top/driver/zephyr/lib/board/include" \
  -I"$top/driver/zephyr/lib/board/common" -I"$top/driver/zephyr/lib/board/stm32mp2" \
  -I"$top/driver/include" -I"$top/driver/rust/include" -I"$top/include" \
  -DCONFIG_YAKOGL_BOARD=1 -DCONFIG_YAKOGL_BOARD_STM32MP2=1 -DCONFIG_YAKOGL_STM32MP2_WDOG=1 \
  -DCONFIG_YAKOGL_STM32MP2_DISPLAY=1 -DCONFIG_YAKOGL_DRV_GPU_VIVANTE=1 \
  -DCONFIG_YAKOGL_STM32MP2_SELECTOR=-1 \
  -o "$out/show_model" "$board" "$here/show_model.c"

# the screen-sized and copied windows, then (runs of their own: one
# board_window per run) a window smaller than the mode and one of its size
for arg in "" window mode; do
  log=$("$out/show_model" $arg) || { printf '%s\n' "$log"; exit 1; }
  printf '%s\n' "$log"
  grep -qE '^stm32mp2_show_model: [0-9]+ checks, 0 failed$' <<<"$log"
done
