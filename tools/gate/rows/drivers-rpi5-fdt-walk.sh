#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The FDT walker of the rpi_5 probes (tools/probes/rpi_5/common/fdt), its host
# test with the host cc under ASan/UBSan, no Zephyr. Without dtc the test
# prints a SKIPPED line and passes on 10 checks only, so the row is a gap
# then (--probe), and it is ok only with "fdt_walk: N checks, 0 failed" and
# no SKIPPED line. If it fails, test/test_fdt.c hard-codes dtc's layout of
# pi5_cut.dts (a different dtc may lay it out differently).
# gate-row: row: test    rpi_5 fdt_walk host test (ASan/UBSan, dtc-built tree)
# gate-row: run: tools/gate/rows/drivers-rpi5-fdt-walk.sh
# gate-row: gap-unless: tools/gate/rows/drivers-rpi5-fdt-walk.sh --probe
# gate-row: scope: drivers samples
set -u
if [ "${1-}" = --probe ]; then
  command -v dtc >/dev/null 2>&1 && exit 0
  echo "rpi_5 fdt_walk host test: dtc is not on PATH (install device-tree-compiler): the dtc-built tree was NOT tested"
  exit 1
fi
out=$(sh tools/probes/rpi_5/common/fdt/test/run.sh 2>&1) || { tail -20 <<<"$out"; exit 1; }
tail -5 <<<"$out"
if grep -q SKIPPED <<<"$out"; then echo "the test skipped its dtc-built tree: not a pass"; exit 1; fi
grep -qE '^fdt_walk: [0-9]+ checks, 0 failed$' <<<"$out" || { echo "no 'fdt_walk: N checks, 0 failed' line (see test/test_fdt.c lines 211 to 231)"; exit 1; }
