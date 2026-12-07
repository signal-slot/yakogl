#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# qemu_row.sh: the gate's row of the DK one-shot scripts in real U-Boot
# v2023.10 on QEMU (run.sh here). run.sh is optional: without
# qemu-system-aarch64, an aarch64 cross compiler or a host tool it prints
# "run.sh: skip: <why>" and exits 0; here that is exit 77, a gap (a skip is
# not a pass), and a run that did not print "run.sh: N ok, 0 failed" fails.
# The row is in driver/tools/uboot-mp2/check.rows.
set -u
out=$("$(dirname "$0")/run.sh" 2>&1)
status=$?
printf '%s\n' "$out"
[ "$status" -eq 0 ] || exit "$status"
printf '%s\n' "$out" | grep -q '^run.sh: skip:' && exit 77
printf '%s\n' "$out" | grep -Eq '^run.sh: [0-9]+ ok, 0 failed' || {
  echo "uboot-mp2 qemu: no 'run.sh: N ok, 0 failed' line"
  exit 1
}
