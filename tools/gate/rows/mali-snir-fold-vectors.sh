#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The shader NIR's constant folds (snir/fold.rs) against Mesa's: the
# vectors tools/mali/nir_fold_vectors.sh makes with MESA_PAN_TREE's own
# nir_eval_const_opcode (its build-pan libraries, so under the pan_shc
# row's lock) are the committed tools/mali/testdata/nir_fold_vectors.txt,
# byte for byte; the Rust test that folds them all is in the Mali test
# row. Then the translator's tests (test_gen_nir_folds.py); `OK` alone, so
# none skipped. fold.rs itself is compared by the snir tables row. Without
# MESA_PAN_TREE the row is a gap (--probe).
# gate-row: row: run     mali snir fold vectors == nir_fold_vectors.sh, the translator's tests (MESA_PAN_TREE)
# gate-row: run: tools/gate/rows/mali-snir-fold-vectors.sh
# gate-row: gap-unless: tools/gate/rows/mali-snir-fold-vectors.sh --probe
# gate-row: scope: mali
# gate-row: reads: src/shaderc/online/mali/snir/* tools/mali/*
# gate-row:   tools/mali/testdata/nir_fold_vectors.txt
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${MESA_PAN_TREE:-}" ] && exit 0
  echo "mali snir fold vectors == nir_fold_vectors.sh: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  exit 1
fi
dir=build/mali-check/snir-fold
mkdir -p "$dir" || exit 1
exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || exit 1
flock 8 || { echo "nir_fold_vectors: cannot lock $MESA_PAN_TREE/build-pan"; exit 1; }
TMPDIR=$PWD/$dir tools/mali/nir_fold_vectors.sh "$MESA_PAN_TREE" >"$dir/nir_fold_vectors.txt" || { exec 8>&-; exit 1; }
exec 8>&-
cmp "$dir/nir_fold_vectors.txt" tools/mali/testdata/nir_fold_vectors.txt ||
  { echo "nir_fold_vectors.txt: not what nir_fold_vectors.sh makes from MESA_PAN_TREE"; exit 1; }
echo "nir_fold_vectors.txt == nir_fold_vectors.sh on MESA_PAN_TREE ($(grep -vc '^#' "$dir/nir_fold_vectors.txt") cases)"
out=$(PYTHONDONTWRITEBYTECODE=1 MESA_PAN_TREE=$MESA_PAN_TREE python3 -I tools/mali/test_gen_nir_folds.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -3
grep -qx 'OK' <<<"$out" || { echo "test_gen_nir_folds: not OK, or a test skipped"; exit 1; }
