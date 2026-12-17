<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: textureGrad on 2D and 2D array samplers as an explicit level

Design note of plan #432, item fix-gc-texgrad-2d: how the GC7000UL online
compiler (`src/shaderc/online/select/tex_grad.rs`) selects `textureGrad` on
`sampler2D`, `isampler2D`, `usampler2D` and their 2D array forms. It works the
level of detail out of the two gradients in the shader and samples at that
level with the explicit-level look-up `textureLod` already uses; it uses no
gradient instruction. Cube and 3D samplers take `texldd` instead (section 3);
shadow samplers and `textureProjGrad` are not covered here. **HOST-ONLY**: the host checks what
the compiler emits; the mip level the texture engine then samples is seen on
the board only.

## 1. What Mesa does

Mesa's `nir_lower_tex` has an option, `lower_txd`, that turns every
`nir_texop_txd` into a `nir_texop_txl` (`nir_lower_tex.c`, `lower_gradient`):

```text
size = vec2(textureSize(s, 0))                    // base level; a layer has no gradient
rho  = max(length(dPdx * size), length(dPdy * size))
lod  = log2(rho)
textureLod(s, P, lod)
```

This family follows that lowering. It is the ES 3.00 level formula
(section 3.8.10, eq. 3.17 with the "max of lengths" choice for rho) before the
sampler's clamp; the clamp to `TEXTURE_MIN_LOD` / `MAX_LOD` and the base and
max level are the texture engine's for an explicit level, as for
`textureLod`.

## 2. The selection

`Sel::tex_grad` reads the coordinate and hands it to `Sel::tex_grad_at(id,
op, coord)`, which takes the coordinate as an already selected operand (the
same shape as `Sel::tex_offset_at`), so that a projective form can hand on its
divided coordinate later. `tex_grad_at`:

1. refuses everything but `TexLod::Grad` on a float, non-shadow,
   offset-free look-up (`GRAD_NOT_SELECTED`), and cube and 3D samplers
   (`GRAD_SHAPE_NOT_SELECTED`, "a GC7000 gradient look-up (textureGrad) on a
   cube or 3D sampler is not selected yet");
2. reads the base level's width and height from the driver's per-draw
   constants (`Sel::base_size`, the registers `textureSize` reads:
   `SHC_VIV_CONST_TEXTURE_WIDTH` / `_HEIGHT`), `i2f`;
3. scales both gradients by it (`mul`, lanes xy), takes their squared lengths
   (`dp2`), the larger one (`max`), its `log`, and halves it (`mul` by 0.5):
   `0.5 * log2(max(|dPdx*size|^2, |dPdy*size|^2))` is `log2(rho)` without a
   square root;
4. emits `texldl` with the coordinate in SRC0 and the level in SRC1
   (`Sel::lookup`, through `builtins::tex_instr`), as `textureLod` does.

The arithmetic helpers (`calc`, `base_size`, `lookup`) are the offset family's
(`select/tex_offset.rs`), shared, not repeated.

An integer sampler arrives here with the float result type
(`vivante/int_tex.rs`), so `isampler2D` and `usampler2D` take the same path. A
2D array's coordinate keeps its layer in lane z; the gradients have two lanes
for both shapes.

A zero gradient gives `log2(0)`, minus infinity: a magnified look-up at the
base level, as Mesa's lowering gives it too.

## 3. What is not done here

- Cube and 3D samplers are not lowered to a level: a cube's gradients are
  in direction space and would need the face projection before the size
  scale, a 3D sampler the depth in the size and three gradient lanes.
  `Sel::tex_grad` hands them to the gradient instruction instead, as Mesa
  26.2.1's etnaviv selects `nir_texop_txd` on a HALTI core (two `add`s and
  one `texldd`, SRC1 = coord + dPdx, SRC2 = coord + dPdy; the module comment
  of `select/tex_grad.rs`, tests/es3_texfn_grad_gc.rs). `tex_grad_at` still
  refuses them by name, for a projective form handed on later. Transcribed,
  not measured on the GPU.
- `textureProjGrad` without an offset: `tex_proj.rs` still refuses it; the
  entry it needs is `tex_grad_at` after its divide (item fix-gc-proj-grad).
- `textureGradOffset` and `textureProjGradOffset` are the offset family's
  (`tex_offset.rs`, `texldd`), unchanged.
- A 128-bit sampler: the wide128 join (`vivante/wide128.rs`, `split_planes`)
  refuses a gradient look-up on a keyed binding by its own name.

## 4. Tests

`tests/es3_texgrad_gc.rs` (its own gate row): the dEQP-shaped 2D and 2D array
shaders, fragment and vertex, float and integer, compile to one `texldl` after
a `dp2` and a `log`, with no `texldd`; the level is a computed temporary in
SRC1; every cube and 3D form is one `texldd` whose SRC1 and SRC2 an `add`
wrote; the dEQP programs compile and link
through the GL core on the Vivante back end. The host harness's OSAL draws
nothing, so the picture (which mip level the gradient chose) is the board's:
the `texturegrad` cases of `tools/cts/x2-gles3-families/gc-texfunc-grad.txt`
on the next Armadillo-X2 run.
