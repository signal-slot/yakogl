<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a vertex `pow(a, 2.0)` (VS_POW2)

Plan #367 lower-train-5. The family behind glmark2 jellyfish's vertex shader
`08a2` (scene 21). It was the shader's only refusal: `ALGEBRAIC_FORM`, "a
shape Mesa's algebraic rules rewrite without a reference".

## The shape

jellyfish's light falloff is `pow(max(1.0 - distance(l, p) / r, 0.0), 2.0)`.
The front end makes `pow(a, b)` as `exp2(log2(a) * b)`. The vertex walk
(`src/shaderc/online/mali/nir.rs`, the `Fexp2` arm of the lane lowering)
then makes that `Alu::Fpow` again. Before this change, the exponents that
`nir_opt_algebraic.py:1882-1886` rewrites (1.0, 2.0, 3.0, 4.0) were refused,
because there was no reference for them.

Mesa's GLSL path emits `fpow` directly. `nir_opt_algebraic.py:1883`,
`(('fpow(contract)', a, 2.0), ('fmul', a, a))`, turns it into a product. The
product is then fused like any other: `FMA.f32 r0, r1^, r1^, 0x0.neg` when
it stands alone, or the `FMA.f32` of the sum or product that reads it.

## The lowering

For a lane that is not mediump-built (`!medium`), `exp2(log2(a) * 2.0)` is
`Alu::Fmul(a, a)`. Nothing else changes. The product reaches the same
fusion and scheduling rules as a written `a * a`. The `log2` node left
behind has no reader and is not emitted.

Still refused:

- The exponents 3.0 and 4.0. Mesa rewrites them only as inexact
  (`~fpow`), and there is no reference.
- The exponent 1.0 when it reaches this arm.
- A mediump-built lane (`medium`). Mesa computes it at fp16, as
  `FMA.v2f16`, and there is no reference here. A shader declaring
  `precision mediump float` in the vertex stage stops earlier at the
  precision-class refusal.

## References

Mesa 26.2.1 on drm-shim (`tools/mali/deqp_ref.sh --instrument shim`, with
`--uniform-values`). Each is an original reduction with no glmark2 text. All
four compile byte-equal to Mesa in every region
(`tests/mali_lower5_vspow.rs`):

| reference | shape | Mesa's words for the square |
|---|---|---|
| `gm2_vspow_1` | jellyfish's falloff times an attribute's lanes | `FMA.f32 r0, r0^, r0^, 0x0.neg` after the clamped `FMA.f32.clamp_0_inf`, then three products with `col` |
| `gm2_vspow_2` | `pow(pos.y, 2.0) + k` | one `FMA.f32 r0, r1^, r1^, u13.w1`: the square fused into the sum |
| `gm2_vspow_3` | `pow(1.0 - pos.x, 2.0)` scaled by a uniform's lanes | `FMA.f32 r0, r0^, r0^, 0x0.neg`, then the products by `c.a` and `c.rgb` |
| `gm2_vspow_4` | `pow(y, 2.0)` of a mediump local copied from an attribute's lane | `FMA.f32 r0, r1^, r1^, 0x0.neg` (fp32: the copy keeps the attribute's width) |

## Effect on glmark2

On the host, with MALI_CONFIG and glmark2 `22c527cb`, jellyfish vs `08a2`
compiles, and its program `08a2+22fc` links (the scene's other program,
`14ac+8ee5`, already did). Scene 21 is
compile-clean, which makes 27 of 33 scenes
(`tests/fixtures/mali_glmark2_verdicts.txt`). No verdict in
`tools/mali/corpus-verdicts.txt` moves, and `sweep_passsets --delta` is
unchanged.

What is still not Mesa's in `08a2` is the FAU order of jellyfish's
`smoothstep` constants (`gm2_fma_4`, `tests/mali_vs_fma.rs`: 3.0 and 1/12
pushed in the other order). Like the other compiled glmark2 shaders, the
whole shader has no reference of its own (GPL text, never committed).
