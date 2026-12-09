#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pan_ref_diff.py and ref_cases.py without a Mesa tree: the committed
# pan_shc outputs (tools/mali/testdata/pan_shc-out) against the committed
# expect.json (exit 0), mutated copies of it (exit 1), the board's traces
# and the case list's syntax. The row requires the 11 planned tests.
# gate-row: row: run     mali pan_ref_diff and ref_cases self-test (no Mesa tree)
# gate-row: run: tools/gate/rows/mali-pan-ref-diff.sh
# gate-row: scope: mali
set -u
out=$(python3 tools/mali/test_pan_ref_diff.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 11 tests in ' || { echo "pan_ref_diff: not the 11 planned tests"; exit 1; }
