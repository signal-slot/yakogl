<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the negation of a negation in a mediump product (plan #367, glmark2 phong, cel, refract)

Three glmark2 fragment shaders stopped at the `ARITH_CONST` refusal ("a
constant product in a shape Mesa's algebraic rules move or fold (..., a
negation of a negation, ...)"): shading phong `8a64`, shading cel `fea0`
and refract `3fae`. Each one computes `normalize(-vertex_position.xyz)` (the
eye direction) or a like `normalize` of a negated vector. The front end
expands `normalize(v)` into `v * inversesqrt(dot(v, v))`, so the dot
product multiplies `fneg(p.c)` by `fneg(p.c)` in every lane. The mediump walk
(`Fs::op` in `src/shaderc/online/mali/nir_fs.rs`) refused a product of two
negations.

## What Mesa does

Measured on Mesa 26.2.1's panfrost on the drm-shim
(`tools/mali/drm_shim_ref.sh`, G610), references
`tools/mali/testdata/gm2_negneg_1..3`:

- `fmul(fneg(a), b)` is `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387,
  "Propagate negation up multiplication chains"). On `fmul(fneg(a),
  fneg(b))` it applies twice. The second time it matches the commutative
  operation with its sources swapped: `fneg(fmul(a, fneg(b)))` becomes
  `fneg(fneg(fmul(b, a)))`, and `fneg(fneg(x))` is `x`. So the product is
  **`fmul(b, a)`**, with no negation left and `b` first. gm2_negneg_3:
  `(-p.x) * (-n.x)` is `FMA.v2f16 r2, r1.h00, r0.h00, 0x0.neg` (the normal's
  lane before the position's). A product with one negation keeps its order:
  `(-p.y) * n.y` is `fneg(fmul(p.y, n.y))`.
- A dot product's lanes are `fmul` lanes before the late fusion makes the
  `ffma` chain, so each lane is `b` times `a` too. gm2_negneg_2's `dot(-p,
  -n)` is `FMA.v2f16 r1, r3.h00, r1^.h00, 0x0.neg` of z, then `.. r2.h11,
  r0.h11, r1^.h00` of y and `.. r2.h00, r0^.h00, r1^.h00` of x.
- `normalize(-v)` is `fneg(fmul(v, frsq(dot)))`. The vector `fmul` comes
  before the vector `fneg`, so after `nir_lower_alu_width` both pairs'
  products come before both negations (gm2_negneg_1: `FMA.v2f16 r0` of x
  and y, `FMA.v2f16 r1` of z, then `FADD.v2f16 r0, r0^.neg, 0x0.neg` and
  `FADD.v2f16 r1, r1^.neg.h00, 0x0.neg`).
- The colour word `vec2(fneg(z), 1.0)` keeps its negation as an operation of
  its own, and `MKVEC.v2i16 r1, r1^.h0, u2.w0.h0` packs the 1.0 beside it.
  nir_opt_algebraic.py:3871's late rule (`vec2(fneg@16(a), b)` is
  `fmul(vec2(a, b), vec2(-1.0, 1.0))`) does not fire. It matches a `vec2`
  instruction used only as a float, and this word is two lanes of the
  `vec4` that `blend_pan` stores. When the pair is the operand of a two-lane
  operation, the rule does fire (deqp_constop_op_minus, unchanged).

## The lowering

All of it is in `src/shaderc/online/mali/nir_fs.rs`:

- `Fs::op`: `fmul(fneg(a), fneg(b))` is the node `fmul(b, a)`. It was
  `MaliError::ArithConstant`.
- the mediump `Fdot` arm: a lane's `ffma` whose two factors are both
  negations takes their sources, `b` first.
- `select`: an output word `vec2(fneg(x), c)` with `c` a constant other than
  0.0 and `x` a tree of `vec_tree`'s forms is the lane's own tree with the
  constant's half packed (`neg_lane_word`), not the `(-1.0, 1.0)` product.
- the pair events: the `fneg` that the rule moves out of a product is placed
  after every pair's operations of its IR instruction. An `fneg` that an
  operation of the same instruction reads (a fusion's) stays where it was.

## Results

- gm2_negneg_1, _2 and _3 are byte-equal (`tests/mali_arith_const.rs`).
- The unit tests of `src/shaderc/online/mali` and the test binaries of
  `tools/check.sh`'s mali rows pass. `tools/mali/corpus-verdicts.sh
  --check` gives 265 ok against 265 ok, with no regression.
- glmark2 (`tests/fixtures/mali_glmark2_verdicts.txt`): `8a64`, `fea0` and
  `3fae` move past the double negation to their next refusals:
  `FRAGCOLOR_LANE`, `FS_OPERAND` and `TEX_MULTI`. No scene became clean, so
  the count stays at 23 of 33 (`docs/notes/mali-glmark2-forecast.md`
  sections 1 and 2).

## What it does not cover

- A one-negation lane inside a dot product (`dot(-a, b)`) keeps the
  walk's earlier form. No reference here draws it.
- `vec2(fneg(x), 0.0)` as an output word, and an `x` outside
  `vec_tree`'s forms, keep `vectorise`'s arms. Neither has a reference.
- The vertex walk (`nir.rs`) is not changed. Jellyfish's vertex shader
  `08a2` is a vertex `ARITH_CONST` shape of its own.
