<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: the product of two negations in a mediump fragment shader (plan #367, step NEGNEG)

glmark2's lit fragment shaders (shading phong `8a64`, shading cel `fea0`,
refract `3fae`) take `normalize(-vertex_position.xyz)` for the eye
direction. `normalize(x)` is `x * inversesqrt(dot(x, x))`, so the shader
holds `dot(-p, -p)`: three lane products whose two operands are both an
`fneg`. The fragment walk refused `fmul(fneg(a), fneg(b))` as
`ARITH_CONST` ("a constant product in a shape Mesa's algebraic rules move or
fold (..., a negation of a negation, ...)"), and the three scenes stopped
there. The Mesa 26.2.1 drm-shim references are
`tools/mali/testdata/gm2_negneg_1` .. `_4` (original reductions, made with
`tools/mali/deqp_ref.sh`, shim instrument, `--uniform-values`; none has a
uniform). The test is `tests/mali_negneg.rs`.

## 1. What Mesa does

gm2_negneg_1, `vec3 e = -p.xyz; gl_FragColor = vec4(dot(e, e));`:

```
FADD.f32 r1.h0, r2^, 0x0.neg                  p.z to fp16
FMA.v2f16 r1, r1^.h00, r1^.h00, 0x0.neg       z * z
FMA.v2f16 r1, r0.h11, r0.h11, r1^.h00         y * y + ..
FMA.v2f16.wait0126 r0, r0^.h00, r0^.h00, r1^.h00   x * x + ..
```

No negation is left. `nir_opt_algebraic.py`:

- `fmul(fneg(a), b)` -> `fneg(fmul(a, b))` (:2387, "Propagate negation up
  multiplication chains"), twice for two negated operands, then
  `fneg(fneg(x))` -> `fcanonicalize(x)` (:230), which leaves nothing for a
  product. The operands end up swapped: the second rewrite binds `a` to the
  second operand's inner value. gm2_negneg_4 (`-p.x * -n.y`) shows it:
  `FMA.v2f16 r0, r1^.h00, r0^.h00, 0x0.neg`, `n.y` first.
- `ffma(fneg(a), fneg(b), c)` -> `ffma(a, b, c)` (:2389), for the lanes of a
  dot product after the first (gm2_negneg_1's y and x lanes).

## 2. The lowering

`src/shaderc/online/mali/nir_fs.rs`:

1. `Fs::op`: `fmul(fneg(a), fneg(b))` is the node `fmul(b, a)` (the order
   of section 1), in place of the `ARITH_CONST` refusal.
2. The mediump dot product (`Fdot2..4`, `nir_lower_alu_width`'s chain): an
   `ffma` lane whose two operands are both `fneg` takes their inner values.
3. `select`: a colour word that is a negated lane and a constant other than
   0.0 (`vec4(normalize(-p), 1.0)`'s z and w) is the lane alone and the
   constant's half packed (`FADD.v2f16 r1, r1^.neg.h00, 0x0.neg`, then
   `MKVEC.v2i16 r1, r1^.h0, u2.w0.h0`, gm2_negneg_2). The late rule
   `vec2(fneg@16(a), b)` -> `fmul(vec2(a, b), vec2(-1.0, 1.0))`
   (nir_opt_algebraic.py:3871) that `vectorise` applies is
   `is_only_used_as_float`, which the `blend_pan` store is not. Before this
   step a colour word of that form was the `(-1.0, 1.0)` product
   (`FMA.v2f16 r1, r1^, u2.w1, 0x0.neg` and a FAU word `0x3c00bc00` Mesa does
   not have). A constant 0.0 beside the negation keeps the product: no
   reference draws that colour word.

gm2_negneg_1 and gm2_negneg_4 are byte-equal.

## 3. Defect NEGNEG-ORDER (pinned, ignored)

gm2_negneg_2 (`vec4(normalize(-p.xyz), 1.0)`) and gm2_negneg_3 (phong's
`max(0.0, dot(normalize(n), normalize(-p)))`) compile to the same words as
Mesa's in another order, and are `#[ignore]`d in `tests/mali_negneg.rs`:

- gm2_negneg_2: Mesa's NIR is `fmul %3.xy, %8` and `fmul %4, %8` (both
  pairs' products), then `fneg %9` and `fneg %10`. Each `fneg` follows the
  whole vector product it came from. Ours selects pair 0's `fmul` and `fneg`,
  then pair 1's, because both nodes stand at the IR instruction of the
  product (`Fs::key`): words [8] and [9] are swapped.
- gm2_negneg_3: Mesa computes `normalize(n)` before `normalize(-p)` (ours
  follows the source), and its dot product's lane carries the negation on
  the other multiplicand (`FMA.v2f16 r1, r2.neg.h11, r0.h11`, ours
  `r2.h11, r0.neg.h11`).

Both are the same arithmetic. Independent instructions run in another order,
and the sign of a product is exact whichever operand carries it, so the
picture does not change. The single-negation rule (`fmul(fneg(a), b)`, the
arm after step 1) was admitted before this step and makes the order. A
shader that writes `normalize(-p)` out
(`-p * inversesqrt(dot(p, p))`, with `vec4(e.xy, e.z * 0.5, 1.0)`) compiled
before this step too and did not match its shim reference either. That
reduction was measured once and not committed, because it also meets the
reassociation of `(x * y) * 0.5`, a separate gap. A fix orders an `fneg` that the rewrite made after
every lane of its product, and the dot product's operands as Mesa's
`nir_lower_alu_width` leaves them. It needs these two references and no
other.

## 4. What it moves

`tests/fixtures/mali_glmark2_verdicts.txt`: `8a64` now stops at
`FRAGCOLOR_LANE`, `fea0` at `FS_OPERAND`, `3fae` at `TEX_MULTI`. No scene
becomes clean: each shader meets a later family
(`docs/notes/mali-glmark2-forecast.md` sections 1 and 2).
`tools/mali/corpus-verdicts.txt` does not move (no source under
`tools/shaders` has the shape).

## 5. How to redo it

```sh
MESA_SHIM_WORK="$CONNECTED_DEPS_DIR/mesa-shim" \
  tools/mali/deqp_ref.sh tools/mali/testdata/gm2_negneg_1.vert \
  tools/mali/testdata/gm2_negneg_1.frag "$TMPDIR/ref/gm2_negneg_1"
cmp tools/mali/testdata/gm2_negneg_1.expect.json "$TMPDIR/ref/gm2_negneg_1.expect.json"
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_negneg
```
