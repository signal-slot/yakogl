#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pan_ref_diff.py and ref_cases.py without a Mesa tree: the committed
# pan_shc outputs (tools/mali/testdata/pan_shc-out) against the committed
# expect.json (exit 0), mutated copies of it (exit 1), the board's traces
# and the case list's syntax. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali pan_ref_diff and ref_cases self-test (no Mesa tree)
# gate-row: run: tools/gate/rows/mali-pan-ref-diff.sh
# gate-row: scope: mali
# gate-row: reads: tools/mali/pan_ref_diff.py tools/mali/ref_cases.py
# gate-row:   tools/mali/test_pan_ref_diff.py tools/mali/testdata/*.frag tools/mali/testdata/*.vert
# gate-row:   tools/mali/testdata/board-25.0.7/* tools/mali/testdata/cases.txt
# gate-row:   tools/mali/testdata/pan_shc-out/tri.disasm tools/mali/testdata/pan_shc-out/tri.json
# gate-row:   tools/mali/testdata/pan_shc-out/tri_varying.disasm
# gate-row:   tools/mali/testdata/pan_shc-out/tri_varying.json tools/mali/testdata/shim-25.0.7/**
# gate-row:   tools/mali/testdata/tri.expect.json tools/mali/testdata/tri_varying.expect.json
set -u
out=$(python3 tools/mali/test_pan_ref_diff.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "pan_ref_diff: unittest did not end in OK"; exit 1; }
