#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# nir_refs.py (tools/mali/nir_refs.sh: Mesa's NIR per reference pair at two
# points, cut from the shim's prints and normalised) on fbload_fbload's
# streams against copies normalised by hand (tools/mali/testdata/nir_refs),
# the committed fbload_fbload.nir.sha, and small dumps and streams. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali nir_refs self-test
# gate-row: run: tools/gate/rows/mali-nir-refs.sh
# gate-row: scope: mali
# gate-row: reads: tools/mali/nir_refs.py tools/mali/test_nir_refs.py tools/mali/testdata/*.frag
# gate-row:   tools/mali/testdata/*.vert tools/mali/testdata/fbload_fbload.nir.sha
# gate-row:   tools/mali/testdata/fbload_fbload.stderr tools/mali/testdata/nir_refs/**
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_nir_refs.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "nir_refs: unittest did not end in OK"; exit 1; }
