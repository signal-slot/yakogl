#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/mali/isa-ref/bifrost-programs.mesa-26.2.1.txt holds programs Mesa
# 26.2.1 compiled for the Mali-G31 (Bifrost, arch 7), which the clause
# packer's test unpacks and packs again byte for byte
# (src/shaderc/online/mali/bifrost_isa/clause_tests.rs, layer 3, in the Mali
# row of the declared tests). This row compiles each of them again with
# pan_shc --gpu-id 70930000 (tools/mali/bifrost_programs.py check), built from
# this checkout against MESA_PAN_TREE (a Mesa 26.2.1 tree made by
# tools/mali/build_pan_shc.sh, only read here), and requires every line byte for byte. Without
# MESA_PAN_TREE the row is a gap (--probe). glslangValidator is GLSLANG
# (default: on PATH).
# gate-row: row: run     mali bifrost-programs fixture == pan_shc arch 7 (MESA_PAN_TREE)
# gate-row: run: tools/gate/rows/mali-bifrost-programs-ref.sh
# gate-row: gap-unless: tools/gate/rows/mali-bifrost-programs-ref.sh --probe
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${MESA_PAN_TREE:-}" ] && exit 0
  echo "mali bifrost-programs fixture == pan_shc arch 7: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  exit 1
fi
dir=build/mali-check
mkdir -p "$dir" || exit 1
# MESA_PAN_TREE is shared and only read: pan_shc is built in this row's own
# directory (as tools/gate/rows/mali-pan-shc.sh).
own=$(mktemp -d "${TMPDIR:-$PWD/$dir}/mali-bifrost-programs.XXXXXX") || exit 1
trap 'rm -rf "$own"' EXIT
if ! tools/mali/build_pan_shc.sh --out "$own" "$MESA_PAN_TREE" >"$dir/bifrost-build.log" 2>&1; then
  tail -20 "$dir/bifrost-build.log"
  exit 1
fi
python3 -I tools/mali/bifrost_programs.py check "$own/pan_shc.bin" \
  tools/mali/isa-ref/bifrost-programs.mesa-26.2.1.txt
