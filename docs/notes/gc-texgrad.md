<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: textureGrad as an explicit level

Design note of plan #432, items fix-gc-texgrad-2d and fix-gc-texgrad-cube:
how the GC7000UL online compiler (`src/shaderc/online/select/tex_grad.rs`)
selects `textureGrad` on 2D, 2D array, 3D and cube samplers (float, `isampler`
and `usampler`). It works the level of detail out of the two gradients in the
shader and samples at that level with the explicit-level look-up `textureLod`
already uses; it uses no gradient instruction. Shadow samplers (the shadow
family's `texldgpcf`, `select/tex_shadow.rs`) and `textureProjGrad` are not
covered here. **HOST-ONLY**: the host checks what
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
`textureLod`. A 3D sampler takes the same formula over three lanes, the
base level's depth in the size.

A cube has its own arm, `lower_gradient_cube_map`. A cube look-up samples
the face of the coordinate's major axis at the face coordinate, the two
minor axes over the major one, in [-1, 1]. The gradients are in direction
space, so they are first carried onto that face:

```text
Q, dQdx, dQdy = P, dPdx, dPdy reordered so the major axis is lane z:
                as is if |z| >= max(|x|, |y|), else .xzy if |y| >= max(|x|, |z|), else .yzx
t   = Q.xy / Q.z                                  // the face coordinate
dx  = (dQdx.xy - t * dQdx.z) / Q.z                // its derivative, the quotient rule
dy  = (dQdy.xy - t * dQdy.z) / Q.z
lod = 0.5 * log2(L * L * max(dot(dx, dx), dot(dy, dy))) - 1   // L = the face size
```

The `- 1` is the face's span: it is 2 wide in `t`, so a texel is `2 / L`,
half the `1 / L` a 2D size scale assumes. The face choice is the one the
look-up's own face selection makes (`|z|` first, then `|y|`, then `|x|` on a
tie); the order of the two minor axes does not matter, since only the
lengths are used.

## 2. The selection

`Sel::tex_grad` reads the coordinate and hands it to `Sel::tex_grad_at(id,
op, coord)`, which takes the coordinate as an already selected operand (the
same shape as `Sel::tex_offset_at`), so that a projective form can hand on its
divided coordinate later. `tex_grad_at`:

1. refuses everything but `TexLod::Grad` on a float, non-shadow,
   offset-free look-up (`GRAD_NOT_SELECTED`); every sampler shape is taken;
2. 2D, 2D array and 3D (`grad_level_rho`): reads the base level's size from
   the driver's per-draw constants (`Sel::base_size`, the registers
   `textureSize` reads: `SHC_VIV_CONST_TEXTURE_WIDTH` / `_HEIGHT` /
   `_DEPTH`), `i2f`, scales both gradients by it (`mul`; lanes xy, or xyz for
   3D), takes their squared lengths (`dp2`, `dp3` for 3D), the larger one
   (`max`), its `log`, and halves it (`mul` by 0.5):
   `0.5 * log2(max(|dPdx*size|^2, |dPdy*size|^2))` is `log2(rho)` without a
   square root;
3. cube (`cube_grad_level`): `|P|` into a register of its own (`select`, the
   `max`, passes its sources through as bits), the two face tests
   (`max` and a compare), the reorder of `P`, `dPdx` and `dPdy` by two
   `select`s each (`major_axis_last`; the swizzles `.xzy` and `.yzx` are
   operand swizzles), `rcp` of `Q.z`, the two face gradients (`mul`, the
   negated product, `add`, `mul`), their `dp2`, the `max`, the face width
   squared times it, the `log`, and `mad` by 0.5 and -1;
4. emits `texldl` with the coordinate in SRC0 and the level in SRC1
   (`Sel::lookup`, through `builtins::tex_instr`), as `textureLod` does; a
   cube's coordinate goes in as written, the texture engine picks the face.

The arithmetic helpers (`calc`, `base_size`, `lookup`) are the offset family's
(`select/tex_offset.rs`), shared, not repeated.

An integer sampler arrives here with the float result type
(`vivante/int_tex.rs`), so `isampler*` and `usampler*` take the same path. A
2D array's coordinate keeps its layer in lane z; its gradients have two
lanes, as a 2D sampler's do.

A zero gradient gives `log2(0)`, minus infinity: a magnified look-up at the
base level, as Mesa's lowering gives it too. A cube coordinate of zero
length has no face; `rcp(0)` makes the level infinite or NaN, which is as
undefined as the look-up itself.

## 3. What is not done here

- `textureProjGrad` without an offset: `tex_proj.rs` still refuses it; the
  entry it needs is `tex_grad_at` after its divide (item fix-gc-proj-grad).
- `textureGradOffset` and `textureProjGradOffset` are the offset family's
  (`tex_offset.rs`, `texldd`), unchanged.
- Shadow samplers with a gradient are the shadow family's (`texldgpcf`),
  unchanged.
- A 128-bit sampler: the wide128 join (`vivante/wide128.rs`, `split_planes`)
  refuses a gradient look-up on a keyed binding by its own name.

## 4. Tests

`tests/es3_texgrad_gc.rs` (its own gate row): the dEQP-shaped 2D, 2D array,
3D and cube shaders, fragment and vertex, float and integer, compile to one
`texldl` after a `log`, with no `texldd` (2D and 2D array after a `dp2`, 3D
after a `dp3`, a cube after the reorder's `select`s and an `rcp`); the level
is a computed temporary in SRC1; the dEQP programs compile and link through
the GL core on the Vivante back end. For 3D and cube the level itself is
run: the compiled vertex shader goes through the GC host interpreter
(`tests/common`, `run_mem`) up to its `texldl`, and SRC1 is compared with
the level worked out independently (ES 3.00's rho over three lanes for 3D;
for a cube, the face coordinate differentiated numerically, every major axis
and sign). `tests/es3_texfn_grad_gc.rs` pins that the dEQP cube and 3D forms
reach the family. The host harness's OSAL draws nothing, so the picture
(what the texture engine samples at that level) is the board's:
the `texturegrad` cases of `tools/cts/x2-gles3-families/gc-texfunc-grad.txt`
on the next Armadillo-X2 run.
