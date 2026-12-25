#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The arch-7 references of the shader NIR pipeline (tools/mali/testdata/v7:
# Mesa 26.2.1's prints on the Mali-G31, which the pipeline's tests
# the_pipeline_on_the_arch_7_references and
# the_fragment_pipeline_on_the_arch_7_references compare with) are what
# tools/mali/nir_refs.sh --gpu g31 draws on the drm-shim, byte for byte and
# both ways: every pair of the directory, drawn again into a scratch
# directory, gives the same files and no other. Without a shim with
# tools/mali/mesa-drm-shim-g31.patch (MESA_SHIM_WORK, tools/cts/deps.toml)
# the row is a gap (--probe).
# gate-row: row: run     mali nir refs v7 == nir_refs.sh --gpu g31 (MESA_SHIM_WORK)
# gate-row: run: tools/gate/rows/mali-nir-refs-v7.sh
# gate-row: gap-unless: tools/gate/rows/mali-nir-refs-v7.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  w=${MESA_SHIM_WORK:-}
  # the shim library (lib64, or lib/<multiarch> on Debian-style hosts) of a
  # tree with the G31 patch
  if [ -n "$w" ] && compgen -G "$w/inst/lib*/libpanfrost_noop_drm_shim.so" >/dev/null ||
    { [ -n "$w" ] && compgen -G "$w/inst/lib/*/libpanfrost_noop_drm_shim.so" >/dev/null; }; then
    grep -qs 'PAN_GPU_ID=7093' "$w"/mesa-*/src/panfrost/drm-shim/panfrost_noop.c && exit 0
  fi
  echo "mali nir refs v7: no MESA_SHIM_WORK with the Mali-G31 drm-shim (tools/cts/deps.toml MESA_SHIM_WORK)"
  exit 1
fi
dir=build/mali-check/nir-v7
rm -rf "$dir" "$dir.scratch" && mkdir -p "$dir" "$dir.scratch" || exit 1
out=$(PYTHONDONTWRITEBYTECODE=1 tools/mali/nir_refs.sh --gpu g31 --build-dir "$MESA_SHIM_WORK" \
  --sha-dir "$dir" --scratch "$dir.scratch" --jobs 4 2>&1) ||
  { printf '%s\n' "$out" | grep -v '^WROTE ' | tail -30; exit 1; }
printf '%s\n' "$out" | tail -1
# the BIR prints and the bytes there are mali-bir-refs-v7.sh's; internal/
# holds Mesa's internal programs (the frame shaders), which no pair draws.
# Its generator (tools/mali/panfrost/internal_ref.py) comes with the driver
# half (src/mali/jm/), not this tree, and so does the row that draws it both
# ways; until then the directory is held by preload_bifrost_tests.rs alone.
diff -r -x '*.bir' -x '*.code' -x internal "$dir" tools/mali/testdata/v7 ||
  { echo "tools/mali/testdata/v7: not what nir_refs.sh --gpu g31 draws"; exit 1; }
rm -rf "$dir.scratch"
