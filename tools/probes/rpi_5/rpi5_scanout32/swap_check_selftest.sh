#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# swap_check_selftest: compiles test/swap_check_test.c (host test of
# src/swap_check.h) with the host cc under -std=c11 -Wall -Wextra -Werror
# into a directory of its own under TMPDIR (removed at exit; a fixed one
# under build/ was shared by every run in the checkout and by the west
# build of the image: issue #25431) and runs it. Last line:
# "swap_check_selftest: N checks, 0 failed"; exit 0. No cc: a gap, exit 77.
# Covers the DL.LACT pickup helpers too (lact-probe-a): swap_named,
# swap_seq_judge_lact, swap_restore_lact (the swap-1-only path),
# swap_restore_pass and swap_clear_ok; and the vblank landing (swap-lact-probe):
# swap_vblank_judge and swap_vblank_first_miss (in vblank, a missed frame, a
# pickup timeout, no vblank found, a write outside it).
# And the placement after the END (selftests-s32b): swap_place_after_end on
# rpi5_dlmap's layout (END at word 928, 0xb0b0b0b0 fill, word 0 a bare END):
# placed at 929 over fill words, zeros below HEADE or after the END not
# preferred, overlaps with another channel's HEADE/LACT/list stepped past, no
# room, a channel not walked to an END, no END (the old 256-word walk) refused.
# And the main stack (s32-nullfix): swap_stack_ok refuses the 4096-byte main
# stack that overflowed into the idle stack on the board, and a measured
# stack within SWAP_STACK_MARGIN.
#
# rpi5_scanout32: swap_check_selftest.sh, host only, offline.
# gate-row: row: tools   rpi5_scanout32 swap_check self-test (offline)
# gate-row: run: selftest_row tools/probes/rpi_5/rpi5_scanout32/swap_check_selftest.sh
cd "$(dirname "$0")/../../../.." || exit 1
cc=${CC:-cc}
if ! command -v "$cc" >/dev/null 2>&1; then
  echo "gap: CC (no C compiler '$cc')"
  exit 77
fi
out=$(mktemp -d "${TMPDIR:-/tmp}/swap_check_selftest.XXXXXX") || exit 1
trap 'rm -rf "$out"' EXIT
if ! "$cc" -std=c11 -Wall -Wextra -Werror -o "$out/swap_check_test" \
    tools/probes/rpi_5/rpi5_scanout32/test/swap_check_test.c; then
  echo "swap_check_selftest: compile failed"
  exit 1
fi
res=$("$out/swap_check_test")
rc=$?
printf '%s\n' "$res"
if [ $rc -ne 0 ]; then
  echo "swap_check_selftest: FAILED"
  exit 1
fi
echo "swap_check_selftest: $(printf '%s\n' "$res" | tail -n 1 | sed 's/^swap_check_test: //')"
exit 0
