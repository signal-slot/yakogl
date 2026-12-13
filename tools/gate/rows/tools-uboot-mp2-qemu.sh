#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The DK one-shot scripts in real U-Boot v2023.10 on QEMU
# (driver/tools/uboot-mp2/qemu/run.sh). Without qemu-system-aarch64, an
# aarch64 cross compiler or a host tool it prints "run.sh: skip: <why>" and
# exits 0; the row turns that into a gap (a skip is not a pass), and a run
# that did not print "run.sh: N ok, 0 failed" fails.
# gate-row: row: tools   uboot-mp2 qemu: DK one-shot scripts in U-Boot v2023.10 (skip is a gap)
# gate-row: run: tools/gate/rows/tools-uboot-mp2-qemu.sh
# gate-row: scope: tools
# gate-row: reads: driver/tools/uboot-mp2/build.sh driver/tools/uboot-mp2/mp2-mmc.cmd
# gate-row:   driver/tools/uboot-mp2/mp2-net.cmd driver/tools/uboot-mp2/qemu/** tools/gate/lib.sh
# gate-row:   tools/uboot_env.py
set -u
. tools/gate/lib.sh
out=$(driver/tools/uboot-mp2/qemu/run.sh 2>&1)
status=$?
printf '%s\n' "$out"
[ "$status" -eq 0 ] || exit "$status"
if grep -q '^run.sh: skip:' <<<"$out"; then
  # the gate reads the gap marker only when the row's command fails
  row_gap
  exit 77
fi
grep -Eq '^run.sh: [0-9]+ ok, 0 failed' <<<"$out" || {
  echo "uboot-mp2 qemu: no 'run.sh: N ok, 0 failed' line"
  exit 1
}
