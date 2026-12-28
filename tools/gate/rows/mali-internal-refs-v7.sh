#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Mesa's internal arch-7 programs (tools/mali/testdata/v7/internal: the frame
# preloads and the blend shaders, which preload_bifrost_tests.rs compares
# with) are what tools/mali/panfrost/internal_ref.py draws on the drm-shim's
# Mali-G31, byte for byte and both ways. Without a shim with
# tools/mali/mesa-drm-shim-g31.patch (MESA_SHIM_WORK, tools/cts/deps.toml)
# the row is a gap (--probe).
# gate-row: row: run     mali internal refs v7 == internal_ref.py (MESA_SHIM_WORK)
# gate-row: run: tools/gate/rows/mali-internal-refs-v7.sh
# gate-row: gap-unless: tools/gate/rows/mali-internal-refs-v7.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  why=$(tools/gate/rows/mali-nir-refs-v7.sh --probe) && exit 0
  echo "mali internal refs v7: ${why#mali nir refs v7: }"
  exit 1
fi
dir=build/mali-check/internal-v7
rm -rf "$dir" && mkdir -p "$dir" || exit 1
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/panfrost/internal_ref.py "$MESA_SHIM_WORK" \
  --out "$dir" 2>&1) || { printf '%s\n' "$out" | grep -v '^WROTE ' | tail -30; exit 1; }
diff -r "$dir" tools/mali/testdata/v7/internal ||
  { echo "tools/mali/testdata/v7/internal: not what internal_ref.py draws"; exit 1; }
printf '%s\n' "$out" | tail -1
