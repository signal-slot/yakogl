#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# sweep_passsets.py (sweep PASS sets across board records, corpus verdicts
# between revisions) on synthetic records. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali sweep_passsets self-test
# gate-row: run: tools/gate/rows/mali-sweep-passsets.sh
# gate-row: scope: mali
# gate-row: reads: tools/mali/sweep-host-fixed.txt tools/mali/sweep-record-dates.txt
# gate-row:   tools/mali/sweep_passsets.py tools/mali/test_sweep_passsets.py
set -u
out=$(python3 -I tools/mali/test_sweep_passsets.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "sweep_passsets: unittest did not end in OK"; exit 1; }
