#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The arch-7 BIR references (tools/mali/testdata/v7/*.bir and *.code: Mesa
# 26.2.1's BIR prints of the arch-7 reference programs on the Mali-G31 and
# the programs' bytes, which yakogl-mali-bi-ir's tests read back, print
# again and pack) are what tools/mali/bir_refs.sh draws on the drm-shim,
# byte for byte and both ways: every pair, drawn again into a scratch
# directory, gives the same files and no other. Without a shim with
# tools/mali/mesa-drm-shim-g31.patch (MESA_SHIM_WORK, tools/cts/deps.toml)
# the row is a gap (--probe).
# gate-row: row: run     mali bir refs v7 == bir_refs.sh (MESA_SHIM_WORK)
# gate-row: run: tools/gate/rows/mali-bir-refs-v7.sh
# gate-row: gap-unless: tools/gate/rows/mali-bir-refs-v7.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  why=$(tools/gate/rows/mali-nir-refs-v7.sh --probe) && exit 0
  echo "mali bir refs v7: ${why#mali nir refs v7: }"
  exit 1
fi
dir=build/mali-check/bir-v7
rm -rf "$dir" "$dir.scratch" && mkdir -p "$dir" "$dir.scratch" || exit 1
out=$(PYTHONDONTWRITEBYTECODE=1 tools/mali/bir_refs.sh --build-dir "$MESA_SHIM_WORK" \
  --out-dir "$dir" --scratch "$dir.scratch" --jobs 4 2>&1) ||
  { printf '%s\n' "$out" | grep -v '^WROTE ' | tail -30; exit 1; }
printf '%s\n' "$out" | tail -1
diff <(cd "$dir" && ls) <(cd tools/mali/testdata/v7 && ls -- *.bir *.code) >/dev/null ||
  { echo "tools/mali/testdata/v7: not the .bir and .code files bir_refs.sh draws"; diff <(cd "$dir" && ls) <(cd tools/mali/testdata/v7 && ls -- *.bir *.code); exit 1; }
for f in "$dir"/*; do
  cmp -s "$f" "tools/mali/testdata/v7/${f##*/}" ||
    { echo "tools/mali/testdata/v7/${f##*/}: not what bir_refs.sh draws"; exit 1; }
done
rm -rf "$dir.scratch"
