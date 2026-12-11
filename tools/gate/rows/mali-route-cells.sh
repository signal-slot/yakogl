#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# route_cells.py (tools/mali/route.sh compare: the two landing rules of the
# product route, main -> tip) on synthetic rows. The row requires the 8
# planned tests.
# gate-row: row: run     mali route_cells self-test
# gate-row: run: tools/gate/rows/mali-route-cells.sh
# gate-row: scope: mali
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_route_cells.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 8 tests in ' || { echo "route_cells: not the 8 planned tests"; exit 1; }
