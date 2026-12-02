<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: `pow(x, 2.0)` in a vertex shader (plan #367 lower-train-5)

glmark2's jellyfish scene (scene 21) has vertex shader `08a2`, whose light
falloff is a square written with `pow`:

```glsl
float lightFalloff = pow(max(1.0 - (distance(uLightPos, vWorld.xyz) / uLightRadius), 0.0), 2.0);
```

Until this step the vertex walk refused it with `MaliError::AlgebraicForm`
("a shape Mesa's algebraic rules rewrite without a reference"): the front
end's `pow(a, b)` is `fexp2(fmul(flog2(a), b))`, the walk rebuilds Mesa's
one `fpow` from it, and for the exponents 1.0, 2.0, 3.0 and 4.0 Mesa makes
no `fpow`. It was `08a2`'s only refusal and scene 21's only refused shader.

## What Mesa does

`nir_opt_algebraic.py:1876`: `fexp2(fmul(flog2(a), 2.0))` is `fmul(a, a)`
(and `:1883`, `fpow(a, 2.0)` is `fmul(a, a)`). References (Mesa 26.2.1,
drm-shim, G610, drawn without `--uniform-values`):

| case | shape | the square in `vs.varying` |
|---|---|---|
| `gm2_pow2_1` | `pow(max(1.0 - distance(l, w.xyz) / r, 0.0), 2.0)`, jellyfish's falloff | `FMA.f32.clamp_0_inf r0, r0^.neg, r1^, 0x3F800000`, then `FMA.f32 r0, r0^, r0^, 0x0.neg` |
| `gm2_pow2_2` | `col * pow(wgt, 2.0)` of an attribute | `FMA.f32 r0, r0^, r0^, 0x0.neg` after the load |
| `gm2_pow2_3` | `pow(tint * gain, vec3(2.0))` | the three `tint * gain` products, then the three squares, lane by lane |
| `gm2_pow2_4` | `gm2_pow2_2` with `attribute mediump float wgt` | the same fp32 `FMA.f32` (the product with the highp uniform is highp) |

No `FPOW_SC_DET` kernel is left. The product is an `FMA.f32` with the
`-0.0` addend, as every fp32 `fmul` is.

In a shader whose arithmetic is mediump (`precision mediump float;` before
`gm2_pow2_2`'s text; drawn with the drm-shim, not committed) lower_precision
makes the `pow` 16-bit, and the square is `FADD.f32 r0.h0, r0^, 0x0.neg`
(the narrowing) and `FMA.v2f16 r0, r0^.h00, r0^.h00, 0x0.neg`.

## The lowering

`src/shaderc/online/mali/nir.rs`, the vertex walk's `AluOp::Fexp2` arm:
where the operand is `fmul(flog2(a), b)` and `b` is the constant 2.0, the
value is `vs.alu(Alu::Fmul, a, a)` in place of `Alu::Fpow`.

Guards, each a refusal by name (`AlgebraicForm`), as before the step:

- a shader with a value the front end classes mediump
  (`Nir::medium_build`, the guard of the constant products' fold,
  `mali-constprod-lowering.md` section 9.1): Mesa's square is the fp16 pair
  above, which this fp32 walk does not make. The front end classes `pow`'s
  expansion highp whatever its arguments (`precision.rs`
  `pow_s_expansion_is_full_width`), so the class of the `fexp2` itself does
  not tell; the build's does;
- the exponents 3.0 and 4.0 (`fmul(fmul(a, a), a)`, `fmul(fmul(a, a),
  fmul(a, a))`): no reference.

The fragment selection has its own arm (`nir_fs.rs`, `Val::Const(F32_TWO)`)
and is not changed.

## Result

- `gm2_pow2_1` .. `_4` are byte-equal in every region
  (`tests/mali_lower5_pow2.rs`); `pow(wgt, 2.0)` compiles to the words of
  `wgt * wgt`.
- `tools/mali/route.sh measure tools/mali/testdata` before and after:
  2533 pairs, the four new cases move from REFUSED to EQUAL, no other row
  moves (`route.sh compare`: rule 1 0, rule 2 0).
- glmark2 on the host (`tests/mali_glmark2_corpus.rs`): 69 shaders, 60
  compiled, 39 pairs linked, **27 of 33 scenes compile-clean**; scene 21
  moves to clean.

## jellyfish's whole program against Mesa

Drawn with the drm-shim, not committed (the shader texts are GPL-3.0):

- `08a2` with a fragment shader that only multiplies its five varyings:
  `vs.position` 92 words and `vs.varying` 194 words, each equal to Mesa's
  but for one word, the `FADD.f32 r5, u11.w1, r1` whose two operands Mesa
  has in the other order. That is `gm2_cprod_5`'s pinned commutative sum
  (`tests/mali_constprod_left.rs`), older than this step.
- `08a2` with glmark2's own fragment shader `22fc`: Mesa's linker
  (`nir_opt_varyings`) moves `22fc`'s caustics coordinate, a linear
  expression of `vWorld` and `uCurrentTime`, into the vertex shader, so its
  `vs.varying` is 199 words with two more `FMA.f32` and its fragment program
  loads the finished coordinate. Ours computes the coordinate in the
  fragment shader (195 and 34 words against 199 and 35): the same values,
  another split between the stages. `motion.rs` moves the shapes its
  references draw; this one is not among them.
