#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mesa_pan_check.sh <pan_shc|snir-tables|snir-folds>: the Mali rows that read
# a Mesa 26.2.1 tree, MESA_PAN_TREE (made by tools/mali/build_pan_shc.sh; the
# rows of tools/mali/check.rows, gaps without it). Run from anywhere; works
# in the checkout's top directory. Exit 77 without MESA_PAN_TREE.
#
#   pan_shc      pan_shc, the Mali-G610 reference shader tool
#                (tools/mali/README-pan_shc.md), built from this checkout
#                inside MESA_PAN_TREE and run on the board's two reference
#                programs (tools/mali/testdata/tri*.vert/.frag). Each program
#                region must be byte-equal to what Mesa 26.2.1's own GL driver
#                made for the same source on drm-shim
#                (tools/mali/testdata/*.expect.json, by
#                tools/mali/drm_shim_ref.sh and pan_ref_diff.py extract). The
#                row requires pan_shc's build line, no compiler warning in its
#                sources, a build line equal to `pan_shc: build <git describe
#                of this checkout> mesa 26.2.1`, and pan_ref_diff's count line
#                for both programs: 5 regions compared, 0 differ. Then the
#                blend shader references and blend_nir_rules.rs.
#                glslangValidator is GLSLANG (default: on PATH).
#   snir-tables  the shader NIR's generated tables
#                (src/shaderc/online/mali/snir/) are what
#                tools/mali/gen_nir_tables.py makes from MESA_PAN_TREE's
#                Python files and headers (no build needed), byte for byte and
#                both ways: each file it writes equals the committed one, and
#                each committed file that names it as its generator is still
#                written. Then its tests (test_gen_nir_tables.py: the condition
#                evaluator gives gen_blend_nir_rules.py's hand table its
#                values, two runs write the same bytes); `OK` alone, so none
#                skipped.
#   snir-folds   the shader NIR's constant folds (snir/fold.rs) against
#                Mesa's: the vectors tools/mali/nir_fold_vectors.sh makes with
#                MESA_PAN_TREE's own nir_eval_const_opcode (its build-pan
#                libraries, so under the pan_shc row's lock) are the committed
#                tools/mali/testdata/nir_fold_vectors.txt, byte for byte; the
#                Rust test that folds them all is in the Mali test row. Then
#                the translator's tests (test_gen_nir_folds.py); `OK` alone,
#                so none skipped. fold.rs itself is compared by the snir
#                tables row.
set -u
cd "$(dirname "$0")/../.." || exit 2
if [ -z "${MESA_PAN_TREE:-}" ]; then
  echo "mesa_pan_check.sh: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  exit 77
fi

pan_shc_check() {
  local dir=build/mali-check p out n total=0 want got
  mkdir -p "$dir" || return 1
  # The tree at MESA_PAN_TREE is shared by every checkout on the host, and
  # --update copies THIS checkout's pan_shc sources into it and rebuilds
  # there; two gates at once (two worktrees, 2026-10-19) raced Meson's
  # regeneration ("Some other Meson process is already using this build
  # directory") and each other's build line. One gate at a time in it:
  # the lock is held from the update through the last pan_shc run.
  exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || return 1
  flock 8 || { echo "pan_shc: cannot lock $MESA_PAN_TREE/build-pan"; return 1; }
  if ! tools/mali/build_pan_shc.sh --update "$MESA_PAN_TREE" >"$dir/build.log" 2>&1; then
    tail -20 "$dir/build.log"
    return 1
  fi
  if grep -E 'pan_shc/[^ ]*\.[ch]:[0-9]+:[0-9]+: (warning|error)' "$dir/build.log"; then
    echo "pan_shc: the compiler warned on pan_shc's sources"
    return 1
  fi
  for p in tri tri_varying; do
    PAN_SHC=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc python3 tools/mali/glsl2pan.py \
      "tools/mali/testdata/$p.vert" "tools/mali/testdata/$p.frag" >"$dir/$p.json" 2>"$dir/$p.disasm" || {
      tail -5 "$dir/$p.disasm"
      return 1
    }
    # the build line must name THIS checkout (a stale tree built from another
    # commit prints another describe) and the Mesa the references come from
    want="pan_shc: build $(git describe --always --dirty 2>/dev/null || echo unknown) mesa 26.2.1"
    got=$(head -1 "$dir/$p.json")
    [ "$got" = "$want" ] || { echo "$p: build line '$got', expected '$want'"; return 1; }
    echo "$got"
    out=$(python3 tools/mali/pan_ref_diff.py diff "$dir/$p.json" "$dir/$p.disasm" \
      --expect "tools/mali/testdata/$p.expect.json") || { printf '%s\n' "$out"; return 1; }
    printf '%s\n' "$out" | grep -v '^pan_shc: build '
    n=$(printf '%s\n' "$out" | sed -n 's/^pan_ref_diff: \([0-9]*\) region(s) compared, 0 differ or missing$/\1/p')
    [ -n "$n" ] || { echo "$p: no pan_ref_diff count line"; return 1; }
    total=$((total + n))
  done
  [ "$total" -eq 5 ] || { echo "pan_shc: $total regions compared, 5 planned"; return 1; }
  echo "pan_shc: 5 regions compared (planned 5), 0 differ"
  # The blend shader references (README-pan_shc.md "Blend shaders"):
  # pan_shc --blend on every key of blend_deqp.words, blend_random.sha,
  # blend_u32.words and blend_min_f32.words gives their bytes again, and
  # blend_nir_rules.rs is what gen_blend_nir_rules.py makes from this
  # tree's NIR algebraic rules.
  local shc=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc
  python3 -I tools/mali/blend_deqp_ref.py list | "$shc" --blend >"$dir/blend_deqp.json" 2>/dev/null &&
    python3 -I tools/mali/blend_deqp_ref.py words "$dir/blend_deqp.json" | cmp - tools/mali/testdata/blend_deqp.words ||
    { echo "pan_shc --blend: not blend_deqp.words"; return 1; }
  python3 -I tools/mali/blend_deqp_ref.py random | "$shc" --blend >"$dir/blend_random.json" 2>/dev/null &&
    python3 -I tools/mali/blend_deqp_ref.py digest "$dir/blend_random.json" | cmp - tools/mali/testdata/blend_random.sha ||
    { echo "pan_shc --blend: not blend_random.sha"; return 1; }
  python3 -I tools/mali/blend_deqp_ref.py u32 | "$shc" --blend >"$dir/blend_u32.json" 2>/dev/null &&
    python3 -I tools/mali/blend_deqp_ref.py u32words "$dir/blend_u32.json" | cmp - tools/mali/testdata/blend_u32.words ||
    { echo "pan_shc --blend: not blend_u32.words"; return 1; }
  python3 -I tools/mali/blend_deqp_ref.py min_f32 | "$shc" --blend >"$dir/blend_min_f32.json" 2>/dev/null &&
    python3 -I tools/mali/blend_deqp_ref.py lines "$dir/blend_min_f32.json" | cmp - tools/mali/testdata/blend_min_f32.words ||
    { echo "pan_shc --blend: not blend_min_f32.words"; return 1; }
  echo "pan_shc --blend: blend_deqp.words, blend_random.sha, blend_u32.words and blend_min_f32.words made again, byte-equal"
  exec 8>&-
  PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_blend_nir_rules.py "$MESA_PAN_TREE" |
    cmp - src/shaderc/online/mali/blend_nir_rules.rs ||
    { echo "blend_nir_rules.rs: not what gen_blend_nir_rules.py makes from MESA_PAN_TREE"; return 1; }
  echo "blend_nir_rules.rs == gen_blend_nir_rules.py on MESA_PAN_TREE"
}

snir_tables_check() {
  local dir=build/mali-check/snir f out
  rm -rf "$dir" && mkdir -p "$dir" || return 1
  PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_nir_tables.py "$MESA_PAN_TREE" --out "$dir" || return 1
  for f in "$dir"/*; do
    cmp "$f" "src/shaderc/online/mali/snir/${f##*/}" ||
      { echo "snir/${f##*/}: not what gen_nir_tables.py makes from MESA_PAN_TREE"; return 1; }
  done
  for f in $(grep -l '^// [a-z_]*\.rs - GENERATED by tools/mali/gen_nir_tables\.py' src/shaderc/online/mali/snir/*.rs); do
    [ -f "$dir/${f##*/}" ] || { echo "$f: gen_nir_tables.py no longer makes it"; return 1; }
  done
  out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_gen_nir_tables.py 2>&1) ||
    { printf '%s\n' "$out" | tail -30; return 1; }
  printf '%s\n' "$out" | tail -3
  printf '%s\n' "$out" | grep -qx 'OK' || { echo "test_gen_nir_tables: not OK, or a test skipped"; return 1; }
  out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_gen_nir_rules.py 2>&1) && printf '%s\n' "$out" | tail -3 && printf '%s\n' "$out" | grep -qx 'OK' || { printf '%s\n' "$out" | tail -30; echo "test_gen_nir_rules: not OK, or a test skipped"; return 1; }
}

snir_fold_vectors_check() {
  local dir=build/mali-check/snir-fold out
  mkdir -p "$dir" || return 1
  exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || return 1
  flock 8 || { echo "nir_fold_vectors: cannot lock $MESA_PAN_TREE/build-pan"; return 1; }
  TMPDIR=$PWD/$dir tools/mali/nir_fold_vectors.sh "$MESA_PAN_TREE" >"$dir/nir_fold_vectors.txt" || { exec 8>&-; return 1; }
  exec 8>&-
  cmp "$dir/nir_fold_vectors.txt" tools/mali/testdata/nir_fold_vectors.txt ||
    { echo "nir_fold_vectors.txt: not what nir_fold_vectors.sh makes from MESA_PAN_TREE"; return 1; }
  echo "nir_fold_vectors.txt == nir_fold_vectors.sh on MESA_PAN_TREE ($(grep -vc '^#' "$dir/nir_fold_vectors.txt") cases)"
  out=$(PYTHONDONTWRITEBYTECODE=1 MESA_PAN_TREE=$MESA_PAN_TREE python3 -I tools/mali/test_gen_nir_folds.py 2>&1) ||
    { printf '%s\n' "$out" | tail -30; return 1; }
  printf '%s\n' "$out" | tail -3
  printf '%s\n' "$out" | grep -qx 'OK' || { echo "test_gen_nir_folds: not OK, or a test skipped"; return 1; }
}

case "${1-}" in
pan_shc) pan_shc_check ;;
snir-tables) snir_tables_check ;;
snir-folds) snir_fold_vectors_check ;;
*)
  echo "usage: tools/mali/mesa_pan_check.sh <pan_shc|snir-tables|snir-folds>" >&2
  exit 2
  ;;
esac
