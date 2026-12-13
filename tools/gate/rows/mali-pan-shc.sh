#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pan_shc, the Mali-G610 reference shader tool (tools/mali/README-pan_shc.md),
# built from this checkout inside MESA_PAN_TREE (a Mesa 26.2.1 tree made by
# tools/mali/build_pan_shc.sh) and run on the board's two reference programs
# (tools/mali/testdata/tri*.vert/.frag). Each program region must be
# byte-equal to what Mesa 26.2.1's own GL driver made for the same source on
# drm-shim (tools/mali/testdata/*.expect.json, by tools/mali/drm_shim_ref.sh
# and pan_ref_diff.py extract). The row requires pan_shc's build line, no
# compiler warning in its sources, a build line equal to
# `pan_shc: build <git describe of this checkout> mesa 26.2.1`, and
# pan_ref_diff's exit status for both programs (0 differ or missing; no
# region count is pinned).
# Then the blend shader references and blend_nir_rules.rs (below). Without
# MESA_PAN_TREE the row is a gap (--probe). glslangValidator is GLSLANG
# (default: on PATH).
# gate-row: row: run     mali pan_shc == Mesa 26.2.1 GL driver on the tri pair, the blend references, blend_nir_rules.rs (MESA_PAN_TREE)
# gate-row: run: tools/gate/rows/mali-pan-shc.sh
# gate-row: gap-unless: tools/gate/rows/mali-pan-shc.sh --probe
# gate-row: scope: mali
# gate-row: reads: src/shaderc/online/mali/* tools/mali/* tools/mali/*/blend_deqp.words
# gate-row:   tools/mali/*/blend_min_f32.words tools/mali/*/blend_random.sha
# gate-row:   tools/mali/*/blend_u32.words tools/mali/*/pan_context.h tools/mali/*/pan_shader.h
# gate-row:   tools/mali/*/tri.expect.json tools/mali/*/tri.frag tools/mali/*/tri.vert
# gate-row:   tools/mali/*/tri_varying.expect.json tools/mali/*/tri_varying.frag
# gate-row:   tools/mali/*/tri_varying.vert tools/vivante/es100.py
set -u
if [ "${1-}" = --probe ]; then
  [ -n "${MESA_PAN_TREE:-}" ] && exit 0
  echo "mali pan_shc on the tri pair, the blend references and blend_nir_rules.rs: no MESA_PAN_TREE (tools/mali/build_pan_shc.sh makes one)"
  exit 1
fi
dir=build/mali-check
mkdir -p "$dir" || exit 1
# The tree at MESA_PAN_TREE is shared by every checkout on the host, and
# --update copies this checkout's pan_shc sources into it and rebuilds
# there: two gates at once would race Meson's regeneration and each other's
# build line. One gate at a time in it: the lock is held from the update
# through the last pan_shc run.
exec 8>>"$MESA_PAN_TREE/build-pan/.yakogl-pan_shc.lock" || exit 1
flock 8 || { echo "pan_shc: cannot lock $MESA_PAN_TREE/build-pan"; exit 1; }
if ! tools/mali/build_pan_shc.sh --update "$MESA_PAN_TREE" >"$dir/build.log" 2>&1; then
  tail -20 "$dir/build.log"
  exit 1
fi
if grep -E 'pan_shc/[^ ]*\.[ch]:[0-9]+:[0-9]+: (warning|error)' "$dir/build.log"; then
  echo "pan_shc: the compiler warned on pan_shc's sources"
  exit 1
fi
for p in tri tri_varying; do
  PAN_SHC=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc python3 tools/mali/glsl2pan.py \
    "tools/mali/testdata/$p.vert" "tools/mali/testdata/$p.frag" >"$dir/$p.json" 2>"$dir/$p.disasm" || {
    tail -5 "$dir/$p.disasm"
    exit 1
  }
  # the build line must name this checkout (a stale tree built from another
  # commit prints another describe) and the Mesa the references come from
  want="pan_shc: build $(git describe --always --dirty 2>/dev/null || echo unknown) mesa 26.2.1"
  got=$(head -1 "$dir/$p.json")
  [ "$got" = "$want" ] || { echo "$p: build line '$got', expected '$want'"; exit 1; }
  echo "$got"
  out=$(python3 tools/mali/pan_ref_diff.py diff "$dir/$p.json" "$dir/$p.disasm" \
    --expect "tools/mali/testdata/$p.expect.json") || { printf '%s\n' "$out"; exit 1; }
  printf '%s\n' "$out" | grep -v '^pan_shc: build '
  n=$(printf '%s\n' "$out" | sed -n 's/^pan_ref_diff: \([0-9]*\) region(s) compared, 0 differ or missing$/\1/p')
  [ -n "$n" ] || { echo "$p: no pan_ref_diff count line"; exit 1; }
done
echo "pan_shc: tri pair regions compared, 0 differ"
# The blend shader references (README-pan_shc.md "Blend shaders"):
# pan_shc --blend on every key of blend_deqp.words, blend_random.sha,
# blend_u32.words and blend_min_f32.words gives their bytes again, and
# blend_nir_rules.rs is what gen_blend_nir_rules.py makes from this
# tree's NIR algebraic rules.
shc=$MESA_PAN_TREE/build-pan/src/panfrost/pan_shc/pan_shc
python3 -I tools/mali/blend_deqp_ref.py list | "$shc" --blend >"$dir/blend_deqp.json" 2>/dev/null &&
  python3 -I tools/mali/blend_deqp_ref.py words "$dir/blend_deqp.json" | cmp - tools/mali/testdata/blend_deqp.words ||
  { echo "pan_shc --blend: not blend_deqp.words"; exit 1; }
python3 -I tools/mali/blend_deqp_ref.py random | "$shc" --blend >"$dir/blend_random.json" 2>/dev/null &&
  python3 -I tools/mali/blend_deqp_ref.py digest "$dir/blend_random.json" | cmp - tools/mali/testdata/blend_random.sha ||
  { echo "pan_shc --blend: not blend_random.sha"; exit 1; }
python3 -I tools/mali/blend_deqp_ref.py u32 | "$shc" --blend >"$dir/blend_u32.json" 2>/dev/null &&
  python3 -I tools/mali/blend_deqp_ref.py u32words "$dir/blend_u32.json" | cmp - tools/mali/testdata/blend_u32.words ||
  { echo "pan_shc --blend: not blend_u32.words"; exit 1; }
python3 -I tools/mali/blend_deqp_ref.py min_f32 | "$shc" --blend >"$dir/blend_min_f32.json" 2>/dev/null &&
  python3 -I tools/mali/blend_deqp_ref.py lines "$dir/blend_min_f32.json" | cmp - tools/mali/testdata/blend_min_f32.words ||
  { echo "pan_shc --blend: not blend_min_f32.words"; exit 1; }
echo "pan_shc --blend: blend_deqp.words, blend_random.sha, blend_u32.words and blend_min_f32.words made again, byte-equal"
exec 8>&-
PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/gen_blend_nir_rules.py "$MESA_PAN_TREE" |
  cmp - src/shaderc/online/mali/blend_nir_rules.rs ||
  { echo "blend_nir_rules.rs: not what gen_blend_nir_rules.py makes from MESA_PAN_TREE"; exit 1; }
echo "blend_nir_rules.rs == gen_blend_nir_rules.py on MESA_PAN_TREE"
