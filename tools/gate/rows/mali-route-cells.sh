#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# route_cells.py (tools/mali/route.sh compare: the two landing rules of the
# product route, main -> tip) on synthetic rows. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali route_cells self-test
# gate-row: run: tools/gate/rows/mali-route-cells.sh
# gate-row: scope: mali
# gate-row: reads: tools/mali/route_cells.py tools/mali/test_route_cells.py
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_route_cells.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "route_cells: unittest did not end in OK"; exit 1; }
