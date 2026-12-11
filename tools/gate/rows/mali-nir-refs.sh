#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# nir_refs.py (tools/mali/nir_refs.sh: Mesa's NIR per reference pair at two
# points, cut from the shim's prints and normalised) on fbload_fbload's
# streams against copies normalised by hand (tools/mali/testdata/nir_refs),
# the committed fbload_fbload.nir.sha, and small dumps and streams. The row
# requires the 19 planned tests.
# gate-row: row: run     mali nir_refs self-test
# gate-row: run: tools/gate/rows/mali-nir-refs.sh
# gate-row: scope: mali
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_nir_refs.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 19 tests in ' || { echo "nir_refs: not the 19 planned tests"; exit 1; }
