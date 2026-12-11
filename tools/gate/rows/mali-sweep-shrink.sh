#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# sweep-shrink-selftest.py: the --delta records are ordered by run date, so
# a sweep reports no SHRINK that is only an older record read last; on
# synthetic records. The row requires the 13 planned tests.
# gate-row: row: run     mali sweep_shrink self-test
# gate-row: run: tools/gate/rows/mali-sweep-shrink.sh
# gate-row: scope: mali
set -u
out=$(python3 -I tools/mali/sweep-shrink-selftest.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 13 tests in ' || { echo "sweep_shrink: not the 13 planned tests"; exit 1; }
