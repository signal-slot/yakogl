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
| a uniform step, `vec2(u, 0.0)` | gm2_texmulti_4; c549's `1.0 / resolution.x` | the vector of a uniform lane, and the paired products of two taps (`FMA.v2f16` of `(3u, 2u)`): not measured. c549's reciprocal step: section 4 |
| an affine coordinate `u * v + w` | 4d26's `uRepeatOverlay * vUv + uOffset` | measured since, section 4 |
| a step the colour also reads | none in glmark2 | no reference |
| both lanes stepped, `vec2(t, t)` | none in glmark2 | no reference |

## 4. Terrain fs c549 and 4d26 (plan #508 study-tex-terrain, fix-tex-terrain)

The two other terrain shaders with several look-ups stop at TexCount
before any tilt-shift rule applies. c549 is the normal-from-height pass:
three taps of the height map, two stepped by `1.0 / resolution`, and the
colour `0.5 * normalize(vec3(dx, dy, height)) + 0.5`. 4d26 is the lit
terrain. It makes five look-ups: four at `uvOverlay = uRepeatOverlay * vUv
+ uOffset` (detail, two diffuse, specular) and the displacement at `vUv`.
Then come the tangent frame, one point light and the ambient term. The
references are Mesa 26.2.1 on drm-shim, drawn with `--uniform-values`
(`tools/mali/deqp_ref.sh <pair> tools/mali/testdata/gm2_terrtex_N
--instrument shim`). They are original reductions, not glmark2 text:

| Reference | Shape | Stands for |
|---|---|---|
| gm2_terrtex_1 | three taps of one map: the centre at the varying, then `v + vec2(1.0 / u.x, 0.0)` and `v + vec2(0.0, 1.0 / u.y)`; the colour is texel differences and constants | c549's look-ups |
| gm2_terrtex_2 | _1's taps; the colour `0.5 * normalize(vec3(a - b, a - c, h)) + 0.5` | c549 whole |
| gm2_terrtex_3 | two look-ups at `st = u_tile * v + u_shift`, one at `v`; the colour `vec4(vec3(1.0), alpha) * mix(g, r, 1.0 - t)` | 4d26's overlay coordinate and its blend |
| gm2_terrtex_4 | _3 and a normal map at `st`, `* 2.0 - 1.0`, `.xy` scaled by a uniform, normalised, turned by `mat3(t, b, n)` of three varyings | 4d26 without the light |
| gm2_terrtex_5 | 4d26's whole shape: five look-ups (four at `st`), the tangent frame, a light loop of one with its range test on a uniform, a `highp` light vector, `pow`, the ambient term | 4d26 whole |

Mesa's listing of glmark2's c549 itself (with terrain vs 8b69) has the same
instructions as gm2_terrtex_2. Its listing of 4d26 (with vs 18bc) has the
same instructions as gm2_terrtex_5. Only the uniform words differ. The
vertex shader of _3 to _5 computes its five varyings from matrices, as
vs 18bc does. An earlier draft copied swizzles of one attribute, and
Mesa's link then packed the varyings differently and moved the fragment
loads.

### 4.1 Where the walk refuses

Both shaders take the TEX_MULTI route (`multi16`). 4d26's light loop of one
is unrolled and its range test is a select by the time `multi16` is
asked, so the shader has no `if` or loop left.

- **c549** (gm2_terrtex_1, _2): `pair_coords` already makes both
  coordinates: `tilt_pair` builds `vec2(t, 0.0)` and `vec2(0.0, t)` for
  `t = frcp(u.x)` as it does for a tilt step. `multi_forms` then refuses
  the step. A step node must be an fp16 `fadd`, `fmul`, `fabs` or `fneg`,
  and the step's `frcp` and its uniform lane are neither
  (`coords16.rs`, the `step` check and the final `!ok`).
- **4d26** (gm2_terrtex_3 to _5): `coord_pair` returns None in
  `pair_coords`. The lanes `fadd(fmul(u_tile.x, v.x), u_shift.x)` and
  `fadd(fmul(u_tile.y, v.y), u_shift.y)` pair as alike operations down to
  their leaves. A leaf pair of two fp16 uniform lanes, the two halves of
  one `vec2` uniform, is no leaf `coord_pair` knows.

The general route (`select`) does not take these shapes either. A lone
look-up at `u * v + w` or at `v + vec2(1.0 / u.x, 0.0)` is TexCoord there.
With every look-up moved to the varying, _2's colour is TexLanes (a texel
lane alone) and _5's is FRAGCOLOR_LANE. The fix belongs on the TEX_MULTI
route.

Plan #494's merged texture work (`git log -i --grep=U12 --grep='texture
residue' -- src/shaderc/online/mali`: integer division, run-time vec4
array reads, 2D array textures, the 16-bit `feq_pan` rows) has nothing for
these forms.

### 4.2 What Mesa draws

gm2_terrtex_1 (c549's look-ups):

```
LD_VAR_BUF_IMM.f32.slot0.v2 ... @r0:r1             the varying, fp32
TEX_SINGLE.slot1 ... .16.r.2d.computed @r2, @r0:r1  the centre, read as loaded
FRCP.f16 r3, u2.w1.h00                             1.0 / u.x, from the FAU half
FRCP.f16 r4, u2.w1.h11                             1.0 / u.y
V2F32_TO_V2F16 r0, r0, r1                          the varying converted once
U16_TO_U32 r1, r3^.h0                              vec2(t, 0.0)
FADD.v2f16 r1, r0, r1                              v + vec
F16_TO_F32 r3, r1.h0 ; F16_TO_F32 r1, r1.h1 ; MOV.i32 ... TEX_SINGLE.slot2
FADD.v2f16 r1, r2.h00, r1^.neg.h00                 here - east
MKVEC.v2i16 r3, 0x0.h0, r4^.h0                     vec2(0.0, t)
FADD.v2f16 r0, r0^, r3^ ... TEX_SINGLE.slot0
FADD.v2f16 r0, r2^.h00, r0^.neg.h00                here - north
```

- NIR loads `u_texels` once (`16x2 load_ubo`) and takes both `frcp`s
  before the varying's `f2f16`, so both `FRCP.f16` read the FAU word's
  halves at the top of the program.
- Each step vector is the tilt form of section 1 (`U16_TO_U32 t.h0`,
  `MKVEC.v2i16 0x0.h0, t.h0`), and each coordinate is `FADD.v2f16 v, vec`.

gm2_terrtex_2 (c549 whole) has the same words up to the second
difference. The colour then reads:

```
FMA.v2f16 r2, u2.w0.h00, u2.w0.h00, 0x0.neg        h * h
FMA.v2f16 r2, r0.h00, r0.h00, r2^.h00              + dy * dy
FMA.v2f16 r2, r1.h00, r1.h00, r2^.h00              + dx * dx
FRSQ.f16 r2, r2^.h00
MKVEC.v2i16 r0, r1^.h0, r0^.h0                     (dx, dy)
FMA.v2f16 r0, r0^, 0x38000000.h11, 0x0.neg         (dx, dy) * 0.5
MOV.i32 r1, 0x0
FMA.v2f16 r1, u2.w0.h00, 0x38000000.h11, r1^.neg   h * 0.5, the -0.0 addend in a register
FMA.v2f16 r0, r0^, r2.h00, 0x38000000.h11          * rsq + 0.5
FMA.v2f16 r1, r1^.h00, r2^.h00, 0x38000000.h11
ATEST ... ; MKVEC.v2i16 r1, r1^.h0, u3.w1.h0       (z, 1.0)
```

- `normalize(n) * 0.5` reaches NIR as `fmul(fmul(n, rsq), 0.5)`. "Propagate
  constants up multiplication chains" (nir_opt_algebraic.py:2394,
  `fmul(fmul(a, b), #c)` with the inner product read once and neither of
  its operands constant) makes it `fmul(fmul(n, 0.5), rsq)`. The `+ 0.5`
  then fuses as `ffma(n * 0.5, rsq, 0.5)`, and the vectorizer pairs the x
  and y lanes (`16x2 fmul %32, 0.5.xx`, `16x2 ffma %34, %31.xx, 0.5.xx`).
- The dot product is an `ffma` chain from the last lane to the first, the
  uniform lane `h` first.
- In `h * 0.5` the FAU word and the constant take both FAU slots, so the
  zero addend is a register (`MOV.i32 r1, 0x0`, `r1^.neg`).

gm2_terrtex_3 (4d26's coordinate):

```
V2F32_TO_V2F16 r2, r0, r1
FMA.v2f16 r2, u2.w0, r2^, u2.w1                    u_tile * v + u_shift, both uniforms whole FAU words
F16_TO_F32 r3, r2.h0 ; F16_TO_F32 r2, r2^.h1       widened once
MOV.i32 r4, r3 ; MOV.i32 r5, r2 ... TEX_SINGLE.slot1 @r4:r5
MOV.i32 r6, r3^ ; MOV.i32 r7, r2^ ... TEX_SINGLE.slot2 @r6:r7   the same words, copied
... TEX_SINGLE.slot0 ... @r0:r1, @r0:r1             the look-up at the varying, last, as loaded
FADD.v2f16 r0, 0x3C000000.h11, r0^.neg             1.0 - t
FADD.v2f16 r2, r2^, r4.neg ; FMA.v2f16 r0, r0^, r2^, r4^   mix: (r - g) * (1 - t) + g
MOV.i32 r2, u3.w0
MKVEC.v2i16 r2, u5.w0.h0, r2^.h0                   (1.0, alpha): the constant word's half and the uniform's
FMA.v2f16 r1, r2^, r1^, 0x0.neg                    the (b, a) pair times it; x, y and z times 1.0 fold
```

- The coordinate is one NIR value that all four `st` look-ups read
  (`nir_opt_cse`). It is one `FMA.v2f16` and one widening, and each
  look-up's staging words are `MOV.i32` copies of the widened pair.
- gm2_terrtex_4 and _5 open the same way. _5 (4d26 whole) goes on with the
  normal map's normalize (an `FMA.v2f16` chain, `FRSQ.f16`, as in _2),
  the tangent frame (the other varyings' loads and conversions among the
  colour's operations), the light vector in fp32 (`F16_TO_F32` of the
  sum, `FMA.f32`, `FRSQ.f32`), `pow` as `FMA_RSCALE.f32` and `FEXP.f32`,
  the range as `FRCP.f32` and `FMIN.f32` selected by `FCMP_OR.v2f16.lt`
  of the uniform and `MUX.v2i16`, and the look-ups at `st` other than the
  detail map scheduled late (after the light's fp32 part).

### 4.3 The rules

Rules 1 to 3 are on main, and so is what rule 4 left refused (plan #508
fix-tex-terrain; sections 4.5 and 4.6 say where). The measurements quoted
under the rules are the study's scratch ones.

1. **A reciprocal step (c549).** The `multi_forms` step set also takes an
   fp16 `frcp` of a step operand and the fp16 uniform lane it reads, when
   only steps or step vectors read them. `pair_coords` and `tilt_pair`
   already build the vectors. With only this admitted, gm2_terrtex_1 is
   byte-equal, words and facts. The `FRCP.f16` instructions stand where
   Mesa has them.
2. **A uniform pair leaf, one coordinate for all its look-ups (4d26).**
   `coord_pair` takes two fp16 uniform lanes that are one FAU word (the
   halves of one `vec2` uniform, the walk's adjacent uniform dwords) as
   that word, a leaf of a two-lane node. With the alike-operation rule,
   `fadd(fmul(u, v), w)` becomes one pair `ffma(u, v, w)`, and the late
   fusion gives Mesa's `FMA.v2f16 r2, u2.w0, r2^, u2.w1`. The look-ups that
   read the same coordinate lanes must share one pair node and one
   widening. Today `coord_pair` inserts a new node for each look-up, so it
   needs a memo, or a CSE after the pairing. `multi_forms` admits the
   coordinate `ffma(<uniform pair>, <converted pair>, <uniform pair>)`.
3. **The colour forms of these shaders.** `multi_forms`' colour admits
   only sums and products of texels and constants. c549 and 4d26 need:
   - an `ffma` of colour operands (`mix`, the normalize's dot chain);
   - a uniform lane as a colour operand (c549's `h`, 4d26's `alpha`);
   - `frsq` of a colour value (normalize);
   - nir_opt_algebraic.py:2394 on the colour's `fmul(fmul(a, b), #c)`.
     The walk has this rule for narrower cases (`fs_rules.rs`, the
     position product; `glsl.rs`, `neg_products`), so it can be widened
     to the multi16 colour rather than written again.

   Measured with the colour check let through (scratch): gm2_terrtex_2
   compiles and is equal up to the normalize's tail. The walk keeps
   `fmul(n, rsq)` and fuses `ffma(0.5, ., 0.5)` lane by lane, with x and y
   unpaired, where Mesa has `(dx, dy) * 0.5` and then `ffma(., rsq,
   0.5)`. With `st` replaced by an already admitted `v + vec2(0.25, 0.5)`
   (scratch copies against their own scratch Mesa references), _3's
   shape is equal up to the `(1.0, alpha)` pair. Mesa builds it as
   `MKVEC.v2i16 u5.w0.h0, r2.h0` from a `MOV.i32` of the uniform word, and
   the walk reads the uniform half as an fp32 conversion
   (`FADD.f32 r2.h0, u2.w0.h0, 0x0.neg`). _4's shape is equal through the
   normal map's normalize up to the same pair.
4. **What stays refused.**
   - The tangent frame: three `vec3` varyings read by the colour beside
     the look-ups. This is the colour of bump 77c5
     (docs/notes/mali-tex-multi.md section 5) and the FS_OPERAND step of
     docs/notes/mali-varying-load.md.
   - The light. With the colour check let through and a constant-offset
     coordinate, _5's shape reaches the back-end defect `IrIndex`, as
     77c5's lit colour does.

   So rules 1 to 3 make c549 compile (gm2_terrtex_1, _2). They move 4d26
   past its coordinate to the lit colour, the gap 77c5 has. gm2_terrtex_4
   and _5 are its references once that gap closes.

### 4.4 Checks

The new pairs go through `tests/shaderc71_mali_testdata.rs` (the V3D back
ends) like every pair of tools/mali/testdata. They are not in
tools/mali/testdata/cases.txt, the pan_shc control list.

### 4.5 What is lowered (plan #508 fix-tex-terrain)

gm2_terrtex_1 to _4 are byte-equal, words and facts, and so is the
fragment stage of gm2_terrtex_5 (`tests/mali_gm2_terrain_tex.rs`). c549
and 4d26 compile and link (`tests/fixtures/mali_glmark2_verdicts.txt`).
Section 4.6 is the lit colour, which rule 4 had left refused.

- **Rule 1** (`nir_fs/coord_chain.rs`, `nir_fs/coords16.rs`). `uniform_rcp`
  is the fp16 `frcp` of a uniform's lane. It is no link of a refract chain
  (`coord_chain`), and `multi_forms` takes it as a step operation. A
  uniform's fp16 lanes are admitted when only such reciprocals read them,
  or when no step and no coordinate reads them (the colour's `h`).
- **Rule 2** (`nir_fs/coords16.rs`). `uniform_word` is the leaf: two fp16
  uniform lanes that are the low and the high half of one word of the
  uniform block. `pair_coords` keeps a memo of the coordinates
  `uniform_coord` recognises (`fadd(fmul(<word>, <converted pair>),
  <word>)`), so every look-up reading the same two lanes shares one node
  and one widening. `multi_forms` admits that coordinate and its product,
  nothing wider: a product by a uniform alone, or by one uniform lane
  twice, stays refused.
- **Rule 3** (`nir_fs/multi_colour.rs`, called from `select_highp`).
  `colour_products` is nir_opt_algebraic.py:2394 on the one-lane fp16
  products no coordinate reads. It is its own pass rather than a wider
  `fs_rules.rs` or `glsl.rs` rule, because those run before the walk knows
  which products are a coordinate's. `pair_built` makes the x and y lanes
  of a constructor's two scalars times one constant a single operation of
  two lanes over their `vec2` (`MKVEC.v2i16 r0, r1^.h0, r0^.h0`).
  `pair_scaled`, after `vectorize16`, does the same for a (constant,
  uniform lane) pair times the two lanes of one value (`MKVEC.v2i16 r2,
  u5.w0.h0, r2^.h0`). `multi_forms`' colour takes a one-lane fp16 `ffma`
  and `frsq`, a uniform's fp16 lane, and those `vec2`s.
- **Still refused** (the last test of that file): a step's uniform lane the
  colour reads too, a reciprocal step of a varying's lane, a coordinate
  that is a product by a uniform alone, and one lane or two of a varying
  the colour reads beside the look-ups.

### 4.6 The lit colour of 4d26 (gm2_terrtex_4, _5)

The references' NIR below is Mesa 26.2.1's on the drm-shim
(`tools/mali/drm_shim_ref.sh run`, the `.stderr`; with `NIR_DEBUG=print_fs`
the `.stdout` has the shader after each pass).

**The tangent frame (gm2_terrtex_4).** The link packs `v_uv` and the three
`vec3`s into three slots: `(uv, t.xy)`, `(t.z, b.xyz)`, `(n.xyz)`. Mesa
converts each loaded vector by its aligned pairs, where
`mat3(v_t, v_b, v_n)` names the varyings, before the first product:

```
16x2   %51 = f2f16 %2.zw            t.xy
32x4   %53 = @load_var_buf_pan (0x10)
16x2   %54 = f2f16 %53.xy           (t.z, b.x)
16x2   %55 = f2f16 %53.zw           (b.y, b.z)
32x4   %56 = @load_var_buf_pan (0x20)
16x2   %57 = f2f16 %56.xy           n.xy
16x2   %59 = vec2 %54.y, %55.x      b.xy
16x2   %60 = fmul %59, %25.yy
16     %61 = fmul %55.y, %25.y
```

- `convert_inputs16` pairs a `vec3`'s y and z when its x went beside the
  lane before it in the slot (`vector16.rs`, `partner`).
- `pair_coords` leaves a conversion right after its load unless a look-up
  reads the varying as loaded. Only then does the conversion stand at its
  first reader (gm2_texmulti_1).
- A varying's x and y that are lanes of two conversions are one `vec2`,
  made once before the first operation of two lanes that reads it
  (`frame16` in `multi_colour.rs`, read by `vectorize16`'s `same` and its
  sources). The lanes of one conversion pair as before.
- `multi_forms` admits this colour when `lit_colour` holds: every varying
  the colour reads, through a conversion no coordinate reads, is a `vec3`
  read whole. One lane or two of a varying stay refused.

**The light (gm2_terrtex_5).** 4d26 declares `lVector` `highp`
(`HIGHP_OR_DEFAULT`). Mesa keeps the tree that reads it at fp32:

- The fp16 sum stored to the local is widened at the assignment, lane by
  lane (`f2f32 %108.x`, `%108.y`, `%109`). The walk's `StoreLocal` arm
  makes those nodes roots of an island (`Fs::hp_local`), which `Fs::hp32`
  follows. `FsPrecision` no longer has to call such a shader mixed
  (`highp_locals_copy` in `walk.rs` takes the widened sum).
- An operation of the island reads fp16 values beside it widened
  (`instr_alu.rs`: the arm that took a highp varying's island with
  constants only also takes fp16 lanes once a local's island exists).
  `length(l) / u_lrange[k]` is `frcp(f2f32(u))`, not the widening of an
  fp16 reciprocal. A mediump local read by the island (`eye`, `n`) is
  widened in lane order in a statement of its own before the statement
  that reads it (`lower_variables_visitor::handle_rvalue`'s `lowerp`
  temporary, lower_precision.cpp:1256-1279, `base_ir->insert_before`),
  which no later grafting moves: `eye`'s three `f2f32` stand where `h`'s
  statement stood, though `h` itself is computed in `spe`'s statement
  (`Fs::hp_reads`; its key is set in `walk` after `order_keys`).
- A mediump variable that takes an island value narrows it (`f2f16`, the
  walk's existing rule). The narrowed value is an fp16 lane like any other
  from then on (the arm for gl_FragCoord's narrowed pair is not taken).
- `pow(nh, u_gloss)` of two fp16 lanes is NIR's `fpow` at fp32 between
  two widenings and a narrowing (`pow16` in `multi_colour.rs`, on this
  route only; the pair graph has its own rows).
- The island is drawn on the TEX_MULTI route alone, where `multi_forms`
  checks its nodes. A shader with such a local on any other route is
  mixed, as it was (`island_route`, asked in `mod.rs` once the layout
  knows the look-ups' coordinates): terrain fs 1637 keeps its refusal.

**The order of the light's pass.** Mesa's NIR has the pass in GLSL's order
after `opt_tree_grafting`, and a copy of the shader without the loop gives
the same NIR. `h`, `nh` and `sw` are read once, so `normalize(l + eye)`,
the dot and the `pow` are computed inside `spe`'s statement, after
`fall * u_lcol[k] * u_spe`. `nl` is read twice and keeps its statement.

- In a shader with a local's island, a loop of one pass keeps each node at
  its own instruction (`walk_loop`); several passes in that order have no
  reference and keep the loop's last instruction, as before.
- `grafted_locals` grafts a local whose assignment and read stand in one
  straight run of a node list, in such a shader (`in_runs`). A local
  assigned before the loop and read in it (`shine`) keeps its statement.
- `order_keys` does not make a built-in's argument a statement of its own
  there (`substituted`). Mesa's first NIR has `l + lowerp` three times,
  once for each read of `normalize`'s parameter, and `nir_opt_cse` leaves
  the first, inside the grafted tree. femtovg's `length(max(d, 0.0))`,
  which measured the other rule, has no local's island and keeps it.

With that order `bi_pressure_schedule` (sched.rs) finds the same schedule
as Mesa's: the look-ups at `st` other than the detail map after the
light's fp32 part, and the two `MOV.i32` before `BLEND`.

**Not this section's.** The vertex stage of gm2_terrtex_5 differs from its
reference in the FAU words of its varying program: `v_eye = -p.xyz` reads
`u_mv`, whose columns Mesa loads four words wide there (the position
program needs `p.w`) and the vertex compiler loads three wide. The
words that differ read other FAU indices. glmark2's vs 18bc has the same
shape, and its pair with 4d26 differs from Mesa's in the same way, the
fragment stage being equal. The test compares gm2_terrtex_5's fragment
stage only.
