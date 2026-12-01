<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali: a vector divided by one of its lanes (vec-div, plan #367)

glmark2's shadow scene (scene 23) has fragment shader `cf4b`:

```glsl
vec4 sc_perspective = ShadowCoord / ShadowCoord.w;
sc_perspective.z += 0.1505;
vec4 shadow_value = texture2D(ShadowMap, sc_perspective.st);
```

Until plan #367 lower-train-4 the mediump selection refused it with
FRAGCOLOR_LANE (`MaliError::ColourForm`): `vectorise` met the pair
`(frcp(w), frcp(w))` and had no leaf for it. proto-post-train-2 drew the
lowering as `vec-div.diff`; that diff was not on the machine that landed
the train, so the step was written again from its handoff.

## What Mesa does

References (Mesa 26.2.1, drm-shim, G610): `gm2_nbshrf_3` (the divide and
a lone look-up), `gm2_nbshrf_5` and `gm2_fsarith2_1` (shadow's whole test),
`gm2_fsarith_7` (the same shader among the lit references).

- `fdiv(v, s.xxxx)` is `fmul(v, frcp(s))`: one `FRCP.f16` of the divisor's
  lane (`FRCP.f16 r1, r1^.h00`; `r1.h11` when z and w are converted
  together), read in both halves by the product of each of the dividend's
  pairs: `FMA.v2f16 r0, r0^, r1^.h00, 0x0.neg`.
- The look-up's coordinate is that product's two halves, widened
  (`F16_TO_F32` each) and moved into the staging pair.
- z's bias fuses into its product: `FMA.v2f16 r2, r1.h00, r2^.h00,
  0x34000000.h11`.

## The lowering (`src/shaderc/online/mali/nir_fs.rs`)

- `splat_rcp`: an `frcp` made by a wide IR instruction (the vector divide)
  that is not one of `vec_tree`'s forms. `vectorise`'s "one lane in both"
  arm takes it as the one-lane tree itself, read through `.h00`.
- `divided_pair` (in the `fmul` and `ffma` pair arms): the dividend beside
  such a splat must be the first aligned pair of one load, in order
  (`Leaf::Half { h: 0, swz: H01 }`). A swizzled dividend
  (`deqp_fclres_div_vec3_lp`, `v_in0.zxy / v_in1.x`: Mesa divides the
  load's pairs in their own order, then swizzles the quotients with
  `MKVEC.v2i16`) or a computed one stays refused as before.
- `divided_coord_tree` (in `select`'s computed-coordinate check): a
  coordinate that is such a product is admitted beside the existing
  gl_FragCoord and varying multiply-add trees.
- The ready-place guard in `select`'s event loop: an operation whose
  source operation has not been emitted yet is refused as FS_OPERAND, not
  left to fail later as a back-end defect (`IrIndex`). Phong's
  `normalize(k - vp.xyz / vp.w)` (`gm2_cprod_2`, fs `8a64`) reaches it:
  Mesa loads the second varying before the `FRCP`, which this selection
  does not order.

The sweep of every reference in `tools/mali/testdata` moved
`gm2_nbshrf_3`, `_5`, `gm2_fsarith2_1` to equal, `gm2_fsarith_7` to
compiled with its fragment program equal (its vertex program's attribute
numbering is a separate cause) and `gm2_cprod_2` from FRAGCOLOR_LANE to
FS_OPERAND. Nothing else moved.

## glmark2

Scene 23 (shadow) compiles clean. Phong (scene 7, fs `8a64`) moves from
FRAGCOLOR_LANE to FS_OPERAND, a later stage of the same shader. What it
needs (proto-post-train-2's study): the second varying loaded before the
`FRCP`, `reflect`'s `2 * dot` as `FADD x, x`, and the constant colour
terms as FAU operands.

## Pinned

`tests/mali_vec_div.rs` (byte-compares and the two refusals),
`tests/mali_texcoord2.rs` (nbshrf_3 and _5 now byte-equal),
`tests/mali_constprod_left.rs` (gm2_cprod_2's next family).
