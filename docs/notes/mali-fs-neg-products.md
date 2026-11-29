<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: negated factors in a mediump fragment shader's products (plan #367, ARITH_CONST, fragment side)

glmark2's phong (fs `8a64`), cel (fs `fea0`) and refract (fs `3fae`) start
with `vec3 eye_direction = normalize(-vertex_position.xyz)`. In a mediump
fragment shader that stopped at ARITH_CONST ("a constant product in a
shape Mesa's algebraic rules move or fold ..."): `normalize(-v)` is `-v *
frsq(dot(-v, -v))`, and the walk refused a product of two negated factors
(`Fs::op`). The Mesa 26.2.1 drm-shim references are
`tools/mali/testdata/gm2_cprod_1` (`normalize(-vp.xyz)` as the colour) and
`gm2_cprod_3` (`refract` of that vector, a `const float` ratio), drawn
without `--uniform-values`. `nir_opt_algebraic.py` line numbers are Mesa
26.2.1's (`MESA_PAN_TREE`, `$CCFARM_DEPS_DIR/mesa-pan/mesa-26.2.1`).

## What Mesa does

gm2_cprod_1, `gl_FragColor = vec4(normalize(-vp.xyz), 1.0)`:

```
LD_VAR_BUF_IMM.f32 ... @r0:r1:r2:r3          vp
V2F32_TO_V2F16.discard r0, r0^, r1^          x, y to fp16
FADD.f32 r1.h0, r2^, 0x0.neg                 z to fp16
FMA.v2f16 r2, r1.h00, r1.h00, 0x0.neg        z * z           (no .neg)
FMA.v2f16 r2, r0.h11, r0.h11, r2^.h00        + y * y
FMA.v2f16 r2, r0.h00, r0.h00, r2^.h00        + x * x
FRSQ.f16 r2, r2^.h00
FMA.v2f16 r0, r0^, r2.h00, 0x0.neg           (x, y) * r
FMA.v2f16 r1, r1^.h00, r2^.h00, 0x0.neg      z * r
FADD.v2f16 r0, r0^.neg, 0x0.neg              -(x, y)
FADD.v2f16.wait0126 r1, r1^.neg.h00, 0x0.neg -z
ATEST ...
MKVEC.v2i16.wait r1, r1^.h0, u2.w0.h0        (-z, 1.0)
```

1. `fmul(fneg(a), b)` is `fneg(fmul(a, b))` (:2387, "propagate negation up
   multiplication chains"). Applied to both factors of `-v.z * -v.z` it
   leaves `fneg(fneg(fmul(v.z, v.z)))`, which `fneg(fneg(a))` folds. The
   dot product's products have no negation left.
2. The rule's replacement is `fmul(a, b)` with `a` the fneg's operand,
   matched on either side (`fmul` is commutative): the fneg's operand
   comes first.
3. The replacement's `fneg` is an instruction of its own after the
   product. `nir_lower_alu_width` splits the vec3 product and the vec3
   fneg separately, so every lane's product comes before every lane's
   negation.
4. The late rule `vec2(fneg@16(a), b)` -> `fmul(vec2(a, b), vec2(-1.0,
   1.0))` (:3872) matches only a `vec2` instruction. The colour is the
   store's `vec4`, which is no `vec2`, so `-z` beside 1.0 is its own
   `FADD.v2f16 .neg` then `MKVEC`. A pair that feeds further arithmetic is
   a `vec2`, which deqp_constop_op_minus draws as the product by
   `(-1.0, 1.0)`.

gm2_cprod_3 adds the shapes of `refract(e, n, Eta)` with `e` the negated
vector above:

5. In `dot(n, e)` each product `n.c * fneg(e'.c)` is `fneg(fmul(e'.c,
   n.c))` (2), and the fusion makes `ffma(fneg(e'.c), n.c, ..)`: the
   negated factor first (`FMA.v2f16 r4, r0.neg.h11, r2.h11, r4^.neg.h00`).
6. `eta * I` of `I = fneg(e')` is `fneg(fmul(e', eta))`, and in `eta * I -
   t * N` the late fusion takes that first product:
   `FMA.v2f16 r0, r0^.neg, u2.w1, r2^.neg`, with `t * N` computed before it.
7. `Eta * Eta * (1.0 - d * d)` of a `const float Eta` is the value first
   (`FMA.v2f16 r5, r5^.neg.h00, u2.w0, 0x3C000000.h11`), as for a literal
   ratio (gm2_nbshrf_6). The front end reads the `const float` as a local
   holding the constant, so the square is a product of one value by
   itself, not of two `ConstF32`s.

## The lowering (src/shaderc/online/mali/nir_fs.rs)

- `Fs::op`: `fmul(fneg(a), fneg(b))` is `fmul(a, b)`
  (`Fs::strip_neg_pair`), no longer `MaliError::ArithConstant`. With one
  fneg, the product is `fmul(a, other)` with the fneg's operand first on
  either side (2). It used to keep the operand's side. No reference
  depended on that order: the Mali unit tests, every `tests/mali_*` row of
  `tools/check.sh` and `tools/mali/corpus-verdicts.txt` are unchanged.
- The dot product's `ffma` chain (`walk_nodes`, the `Fdot` arm) orders each
  lane's factors with `Fs::dot_factors`: two fnegs dropped (1), one fneg's
  factor first (5).
- `select`'s event order: an fneg whose operand is a product of the same
  instruction sorts after that instruction's other nodes, in every pair
  (3). An fneg that a node of its own instruction reads stays where it
  is: `fract`'s `fadd(x, fneg(floor(x)))` (fsvec_fract_mediump) would
  otherwise be read before it is made.
- `vectorise`'s arm for a computed lane beside a constant: a negated lane
  in a word of the colour itself takes the lane-alone path (4).
- `refract`'s `ffma(fneg(t), N, eta * I)` takes an `eta * I` that the
  fneg rule made `fneg(fmul(..))` (6), and `const_square_step` takes `x *
  x` (7).

## What it moves

- `tests/mali_arith_const.rs`: gm2_cprod_1 and gm2_cprod_3 are byte-equal
  to their references, and gm2_cprod_2, _4 and _5 stay refused, each by
  its refusal.
- `tests/fixtures/mali_glmark2_verdicts.txt` (glmark2 22c527cb): phong fs
  `8a64` now stops at FRAGCOLOR_LANE (`vec4(vec3(s), 1.0)` of `s = pow(..)`,
  as gm2_cprod_2), cel fs `fea0` at FS_OPERAND, refract fs `3fae` at
  TEX_MULTI (its three dependent look-ups). No scene became compile-clean
  (23 of 33, as before). Each of the three now stops at a family that
  other scenes also wait on.
- gm2_cprod_6 (a vertex shader, `vf = fcol.rgb * vec3(fcol.a * f)`)
  compiled before this change and still differs from its reference in its
  varying program. That gap is not in this change and no glmark2 shader is
  that shader.
