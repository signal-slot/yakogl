#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# blobs_repro.sh: tests/reference/blobs.rs is what tools/glsl2usc.sh makes
# from tools/shaders/precompiled.list with the toolchain the table records
# (PCO_SHC; GLSLANG; GLSL2USC_CACHE keeps a rerun at about 3.5 minutes),
# byte for byte but for the `// toolchain:` line. That line names the
# pco_shc and glslang BINARIES (the first 12 hex digits of their SHA-256),
# and two hosts' builds of one Mesa source differ in that hash while every
# USC row is the same (build_pco_shc.sh here, 2026-10-07 vs 2026-10-10). So
# the ids are printed as provenance and the rows are compared byte for byte;
# a pco_shc whose rows differ still fails here. The gate's row is in
# check.rows here (a gap without PCO_SHC).
set -u
cd "$(dirname "$0")/../.." || exit 2
repro() {
  local out=build/mesa-repro/blobs.rs log=build/mesa-repro/glsl2usc.log
  mkdir -p build/mesa-repro && rm -f "$out"
  if ! env -u GLSL2USC_NEW_REFERENCE GLSL2USC_OUT="$PWD/$out" tools/glsl2usc.sh >"$log" 2>&1; then
    tail -20 "$log"
    return 1
  fi
  # The rows are the reference. The header's `// toolchain:` line names the
  # pco_shc and glslang BINARIES (the first 12 hex digits of their SHA-256),
  # and two hosts' builds of one Mesa source differ in that hash while every
  # USC row is the same (tools/pco_shc/build_pco_shc.sh, 2026-10-07 vs
  # 2026-10-10). So the ids are printed as provenance and the rows are
  # compared byte for byte; a pco_shc whose rows differ still fails here.
  local recorded here
  recorded=$(grep -m1 '^// toolchain: ' tests/reference/blobs.rs | cut -c15-)
  here=$(grep -m1 '^// toolchain: ' "$out" | cut -c15-)
  cmp <(grep -v '^// toolchain: ' "$out") <(grep -v '^// toolchain: ' tests/reference/blobs.rs) || {
    echo "the table glsl2usc.sh makes from precompiled.list is not tests/reference/blobs.rs (log: $log)"
    echo "  recorded toolchain: $recorded"
    echo "  this host:          $here"
    return 1
  }
  echo "$(grep -c '^    ShcBlob {$' "$out") rows, byte for byte (recorded $recorded; this host $here)"
}

repro
