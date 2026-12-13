#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# sweep-shrink-selftest.py: the --delta records are ordered by run date, so
# a sweep reports no SHRINK that is only an older record read last; on
# synthetic records. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali sweep_shrink self-test
# gate-row: run: tools/gate/rows/mali-sweep-shrink.sh
# gate-row: scope: mali
# gate-row: reads: tests/* tools/cts/log/* tools/cts/log/*/*.log tools/cts/log/*/*/*.log
# gate-row:   tools/cts/log/*/20261130-184922-t6-uboot-reads/uart.log
# gate-row:   tools/cts/log/*/20261201-113400-t6-uboot-reads/uart.log
# gate-row:   tools/cts/log/*/20261204-164107-t6-uboot-go/image.log
# gate-row:   tools/cts/log/*/20261204-164107-t6-uboot-go/uart.log
# gate-row:   tools/cts/log/*/20261208-053457-t6-uboot-reads/uart.log tools/cts/log/*/console/*.log
# gate-row:   tools/cts/log/*/run/kmsg/*.log tools/cts/log/*/sweep-1.verdicts.txt
# gate-row:   tools/cts/log/*/sweep-2.verdicts.txt tools/mali/*.txt
# gate-row:   tools/mali/sweep-shrink-selftest.py tools/mali/sweep_passsets.py
set -u
out=$(python3 -I tools/mali/sweep-shrink-selftest.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "sweep_shrink: unittest did not end in OK"; exit 1; }
