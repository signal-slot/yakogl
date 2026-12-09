#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# sweep_passsets.py (sweep PASS sets across board records, corpus verdicts
# between revisions) on synthetic records. The row requires the 25 planned
# tests.
# gate-row: row: run     mali sweep_passsets self-test
# gate-row: run: tools/gate/rows/mali-sweep-passsets.sh
# gate-row: scope: mali
set -u
out=$(python3 -I tools/mali/test_sweep_passsets.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 25 tests in ' || { echo "sweep_passsets: not the 25 planned tests"; exit 1; }
