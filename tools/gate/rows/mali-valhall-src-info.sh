#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# valhall_src_info.py (Mesa's valhall.c table as the facts the Mali test
# compares bir.rs with) on small tables written in the test: it reads the
# table's layout in full or fails naming the line. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali valhall_src_info self-test
# gate-row: run: tools/gate/rows/mali-valhall-src-info.sh
# gate-row: scope: mali
# gate-row: reads: tools/mali/test_valhall_src_info.py tools/mali/valhall_src_info.py
set -u
out=$(python3 -I tools/mali/test_valhall_src_info.py 2>&1) || { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "valhall_src_info: unittest did not end in OK"; exit 1; }
