#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# run.sh: build wait_model.c against a gc_render.c and print how
# gc_render_wait() ends in each scripted case (wait_model.c's header): the
# fence done before the wait, done during it (woken by the interrupt), the
# wake lost (the 1 ms poll ends it), a fault, a deadline-free wait, and the
# timeout; then the load barrier on each successful return; then the fence
# counter at its 32-bit wrap. Host only, under a second; a simulated clock, so no row depends on the machine's timing.
#
# gate-row: row: host    vivante gc_render_wait model: each way a wait ends, and the fence counter at its wrap
# gate-row: run: driver/src/vivante/host/run.sh
#
#   run.sh [gc_render.c] [outdir]
#     gc_render.c  default: the tree's. An older one (git show
#                  <rev>:driver/src/vivante/gc_render.c > old.c) prints its
#                  table without the check: before the interrupt woke the
#                  wait, "woken", "stale", "fault" and "forever" took the
#                  1 ms sleep.
#     outdir       default: a new directory under ${TMPDIR:-/tmp}, removed at the end
#
# With the tree's file each case is checked against its expected return, time,
# blocks and timeouts, and the run exits 1 on a difference.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
src=$(realpath "${1:-$here/../gc_render.c}")
if [ $# -gt 1 ]; then
  out=$2
  mkdir -p "$out"
else
  out=$(mktemp -d "${TMPDIR:-/tmp}/wait_model.XXXXXX")
  trap 'rm -rf "$out"' EXIT
fi
args=()
[ "$src" = "$(realpath "$here/../gc_render.c")" ] || args=(--table)
cc=${CC:-cc}

"$cc" -std=gnu11 -O1 -Wall -Wextra -Werror -Wno-unused-parameter \
  -I"$here/shim" -I"$here/.." \
  -DCONFIG_YAKOGL_DRV_GPU_VIVANTE_LOG_LEVEL=0 \
  -o "$out/wait_model" "$src" "$here/wait_model.c"
"$out/wait_model" "${args[@]}"
