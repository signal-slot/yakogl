<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): terrain's tilt-shift look-ups (TEX_MULTI, tilt form)

**Status: gm2_texmulti_5 and _6 byte-equal; glmark2 terrain fs 8c86, bbba,
bdfd and e043 compile** (plan #367 proto-terrain-fs, issues #32/#33). This
is a form of the TEX_MULTI family (docs/notes/mali-tex-multi.md). glmark2's
terrain scene (22) blurs its scene with four tilt-shift passes, two at tilt
0.5 (9 taps) and two at tilt 0.0 (5 taps), each pass vertical or horizontal.
Each tap samples at the varying plus `k * s`, and the step
`s = Step * abs(Tilt - v.y) / abs(1.0 - Tilt)` is computed from the varying.
The compiler took only a constant offset beside another look-up, so all
four shaders stopped at `MaliError::TexCount`. The references are Mesa
26.2.1 on drm-shim, `tools/mali/testdata/gm2_texmulti_5` (tilt 0.5, 5
vertical taps) and `_6` (tilt 0.0, 3 horizontal taps), from plan #367
results-row, and `gm2_tilt_1..4` (proto-terrain-fs): original reductions of
the four terrain shapes, with 9 or 5 taps, glmark2's `0.0 * st` centre and
its trailing `+ 0.0`. The host test is `tests/mali_terrain_fs.rs`.

## 1. What Mesa draws

gm2_texmulti_5:

```
V2F32_TO_V2F16 r2, r0, r1                    the varying converted once
FADD.v2f16 r3, 0x38000000.h11, r2.neg.h11    0.5 - y
FADD.v2f16 r3, r3^.abs.h00, 0x0.neg          abs
IADD_IMM.i32 r4, 0x0, #0x24192019            (0.008, 0.016): Step / 0.5, and 2x that
FMA.v2f16 r3, r4^, r3^.h00, 0x0.neg          (s, 2s) as one product
MKVEC.v2i16 r4, 0x0.h0, r3.h1                vec2(0.0, 2s)
FMA.v2f16 r5, r4, u2.w0, r2                  tap -2s: vec * (1, -1) + v
... TEX_SINGLE
MKVEC.v2i16 r3, 0x0.h0, r3^.h0               vec2(0.0, s)
FMA.v2f16 r5, r3, u2.w0, r2                  tap -s
... TEX_SINGLE at the varying (the centre)
FADD.v2f16 r3, r2, r3^                       tap +s: v + vec
FADD.v2f16 r2, r2^, r4^                      tap +2s
```

- **The step is one product.** GLSL IR divides by the constant 0.5 as a
  product by 2.0. Its `reassociate_constant` (opt_algebraic.cpp) then folds
  `(Step * a) * 2.0` and `k * (Step * a * 2.0)` at fp32, and the constant
  is rounded to fp16 once. `1.0 * s` is `s` (nir_opt_algebraic.py), and the
  `0.0 * s` of the centre tap folds, so that tap is at the varying. The
  equal products are one (`nir_opt_cse`), and the vectorizer pairs `s` and
  `2s` (`(0.008, 0.016) * abs.h00`).
- **Each offset is a vector shared by the `+k` and `-k` taps**: `vec2(0.0,
  t)` is `MKVEC.v2i16 0x0.h0, t`, and `vec2(t, 0.0)` is `U16_TO_U32 t.h0`
  (gm2_texmulti_6, opt.rs). A `+k` tap is `FADD.v2f16 v, vec`. A `-k` tap is
  `FMA.v2f16 vec, (1, -1), v`, with the factor -1.0 in the negated lane.
- Tilt 0.0 (gm2_texmulti_6): `abs(0.0 - y)` is `abs(y)`
  (`FADD.v2f16 r3, r2.abs.h11, 0x0.neg`), and the division by 1.0 goes.
  Mesa's scheduler takes the centre look-up first. Our scheduler already
  does the same, so no change was needed for it.

## 2. The lowering (`nir_fs.rs`)

On the TEX_MULTI route (`multi16`), before `pair_coords`:

1. `tilt_steps` rewrites only the one-lane fp16 nodes under the computed
   coordinates whose readers are coordinates too. `fmul(x, 1.0)` becomes
   `x`. A product of a product with a constant by another constant becomes
   one product, the constant folded at fp32 and kept only when it is a
   finite fp16. Equal nodes are then one node. The colour's products keep
   the walk's form. (gm2_constfold_4 was ArithConstant for that reason
   until the walk reassociated a pair's `fmul(#a, fmul(b, #c))` itself,
   plan #387 mali-train-fsunires: mali-fsunires-lowering.md section 8.)
2. `coord_pair` (from `pair_coords`) first tries `tilt_pair` on a
   coordinate whose lanes are `(v.x + 0.0, v.y + g)` or `(v.x + g, v.y +
   0.0)` over the converted pair. For `g = t` it builds the `Vec2` of `t`
   beside 0.0, one per step at the first tap that reads it, then
   `fadd(v, vec)`. For `g = -t` it builds `ffma(vec, (1, -1), v)`.
3. `multi_forms` takes the step nodes (fp16 `fadd`, `fmul`, `fabs`, `fneg`
   read only by the step or its vector), the vector, and the two coordinate
   forms. Everything else is TexCount, as before.

`vectorize16`, the scheduler and the colour's pairing are unchanged.

Results (plan #367 lower-train-3 step 5, measured at its commit):
gm2_texmulti_5, _6 and gm2_tilt_1..4 are byte-equal; the four gm2_tilt
references were redrawn on a Mesa 26.2.1 drm-shim and have the prototype's
bytes. Over every reference of tools/mali/testdata
(`tests/mali_corpus_diff.rs`, before and after) only gm2_texmulti_5 and _6
moved, REFUSED to EQUAL. tools/mali/corpus-verdicts.txt does not move.
glmark2: terrain fs 8c86, bbba, bdfd and e043 compile, and their programs
with vs 8b69 link (`tests/fixtures/mali_glmark2_verdicts.txt`: 57 of 69
shaders, 36 of 36 pairs). Scene 22 is not clean yet: fs 1637 stops at
fragment ARITH (`floor`), and 4d26 and c549 at the TEX_MULTI forms of
section 3.

## 3. What stays refused

| Shape | Where | Why |
|---|---|---|
| a uniform step, `vec2(u, 0.0)` | gm2_texmulti_4; c549's `1.0 / resolution.x` | the vector of a uniform lane, and the paired products of two taps (`FMA.v2f16` of `(3u, 2u)`): not measured |
| an affine coordinate `u * v + w` | 4d26's `uRepeatOverlay * vUv + uOffset` | no reference |
| a step the colour also reads | none in glmark2 | no reference |
| both lanes stepped, `vec2(t, t)` | none in glmark2 | no reference |
