#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# valhall_src_info.py (Mesa's valhall.c table as the facts the Mali test
# compares bir.rs with) on small tables written in the test: it reads the
# table's layout in full or fails naming the line. The row requires the 7
# planned tests.
# gate-row: row: run     mali valhall_src_info self-test
# gate-row: run: tools/gate/rows/mali-valhall-src-info.sh
# gate-row: scope: mali
set -u
out=$(python3 -I tools/mali/test_valhall_src_info.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 7 tests in ' || { echo "valhall_src_info: not the 7 planned tests"; exit 1; }
