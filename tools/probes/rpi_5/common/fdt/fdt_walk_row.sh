#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# fdt_walk_row.sh: the gate's row of the FDT walker's host test (run.sh here:
# host cc with ASan/UBSan, no Zephyr). Without dtc the test prints a SKIPPED
# line and passes on 10 checks only, so the row is ok only with dtc and
# "fdt_walk: N checks, 0 failed" without a SKIPPED line (the row's block
# makes it a gap without dtc). If it fails, test_fdt.c lines 211 to 231
# hard-code dtc's layout of pi5_cut.dts (a different dtc may lay it out
# differently). The row is in tools/probes/rpi_5/check.rows.
set -u
cd "$(dirname "$0")/../../../../.." || exit 2
out=$(sh tools/probes/rpi_5/common/fdt/test/run.sh 2>&1) || { tail -20 <<<"$out"; exit 1; }
tail -5 <<<"$out"
if grep -q SKIPPED <<<"$out"; then echo "the test skipped its dtc-built tree: not a pass"; exit 1; fi
grep -qE '^fdt_walk: [0-9]+ checks, 0 failed$' <<<"$out" ||
  { echo "no 'fdt_walk: N checks, 0 failed' line (see test/test_fdt.c lines 211 to 231)"; exit 1; }
