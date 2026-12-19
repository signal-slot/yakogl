<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): look-ups beside another at a mediump computed coordinate (TEX_MULTI)

**Status: gm2_texmulti_1..3, _5, _6 and gm2_constfold_1..3 byte-equal;
gm2_texmulti_4 stays refused** (_5 and _6, terrain's tilt-shift:
mali-tilt-shift.md) (plan #367 lower-fma, issues #32/#33). The TEX_MULTI family of
docs/notes/mali-glmark2-forecast.md: the Mali online compiler
(`src/shaderc/online/mali/`) took several fragment look-ups only at a vec2
varying read whole or two constants (`MaliError::TexCount`, "a fragment
shader texture look-up beside another in a form only a lone look-up takes").
glmark2's desktop blur passes (fs 68af, 7f17), the effect2d kernels and
terrain's tilt-shift (fs 8c86, bbba, bdfd, e043) sample one texture at the
varying plus offsets. The references are Mesa 26.2.1 on drm-shim
(`tools/mali/testdata/gm2_texmulti_*`, drawn with `--uniform-values`, from
plan #367 results-row, 2e6b574c; `gm2_constfold_*`, without, from
lower-const-fold). The host test is `tests/mali_tex_multi.rs`; the pan_shc
verdicts are in `tools/mali/testdata/cases.txt`. Background:
mali-texture-lookups.md (several look-ups, their handles and staging),
mali-texture-refusals.md (the family list), mali-tex-swizzle.md (the
look-up's texel words).

## 1. What Mesa draws

gm2_texmulti_2 (`texture2D(s, v + vec2(-0.25, 0.0)) * 0.375 +
texture2D(s, v + vec2(0.25, 0.0)) * 0.625`), the final listing:

```
LD_VAR_BUF_IMM.f32.slot0.v2.src_f32.center.store.wait0 @r0:r1, r61^, index:0x0
V2F32_TO_V2F16 r0, r0^, r1^                        the varying converted once
FADD_IMM.v2f16 r1, r0, #0xB400                     tap 1: v + (-0.25, 0.0), one vec2 op
F16_TO_F32 r2, r1.h0 ; F16_TO_F32 r1, r1^.h1      both halves widened
MOV.i32 r3, r1^ ; MOV.i32 r4, u2.w0 ; MOV.i32 r5, 0x0
TEX_SINGLE.slot1.skip.reserved.16.rgb.2d.computed @r2:r3, @r2:r3, [r4^:r5^]
FADD_IMM.v2f16 r0, r0^, #0x3400                    tap 2: v + (0.25, 0.0)
F16_TO_F32 ... TEX_SINGLE.slot2 ...
FMA.v2f16.discard r0, r0^, u2.w1, 0x0.neg          the colour over the texel words
FMA.v2f16 r0, r2^, u3.w0, r0^ ...
```

- **Each coordinate is one fp16 vector operation.** GLSL's `v + vec2(c,
  0.0)` stays a vec2 `fadd` in NIR: `nir_lower_alu_width` keeps 16-bit
  vectors of two (`bi_vectorize_filter`), and `fadd(a, 0.0)` is not folded
  per lane (the rule needs the constant in every lane it reads,
  nir_search.c). So `x + 0.0` survives (`#0x34000000` of gm2_texmulti_1) and
  two taps that share a lane (`y + 0.0` of both taps of gm2_texmulti_2) are
  two operations. Our walk is lane-wise and CSEs the shared lane into one
  node, which `vectorize16` would pair once only.
- **The varying is converted at its first fp16 reader.** lower_precision
  puts the `f2fmp` in the expression that reads the varying; a look-up at
  the varying itself before it reads the fp32 load as it is (gm2_texmulti_1:
  the first `TEX_SINGLE @r0:r1`, then `V2F32_TO_V2F16 r0, r0, r1`; in _3 the
  first tap is computed, so the conversion follows the load).
- **The look-ups stand in program order among the nodes**, each after its
  coordinate's operation and widening.
- **The colour is fp16 pairs over the look-ups' words**: `FMA.v2f16 r0,
  r0^, u2.w1, ..` reads the look-up's first word whole.
- A centre tap at `v + vec2(0.0, 0.0 * k)` is the varying itself (GLSL IR
  folds an add of a zero vector), read as loaded (gm2_texmulti_3's
  `TEX_SINGLE.slot0 ... @r0:r1, @r0:r1`).

## 2. The lowering (`nir_fs.rs`)

A mediump shader whose straight-line code makes several 2D look-ups, one at
least at a computed coordinate (`multi16`), takes the highp route
(`select_highp`, as `bool_colour` and the kept branches of `kept16` do;
`mod.rs` `compile_stage`):

1. `convert_inputs16` converts the varying lanes the fp16 operations read
   (`V2F32_TO_V2F16` of a pair).
2. `pair_coords` moves each such conversion to just before its first reader
   in the order, then makes each computed coordinate the look-up's own
   two-lane operation (`coord_pair`, recursive: two constants one word of
   fp16 halves, an aligned pair of one value its word, two alike one-lane
   operations a new two-lane one over their sources' pairs), inserted before
   the look-up. The walk's shared lanes are left to the dead code.
3. `multi_forms` admits only what the references draw: each coordinate
   `fadd(<converted pair>, <constant pair>)`, the colour sums and products
   of texels and constants. Anything else is `TexCount` as before; a
   product of a constant product with another constant that reaches this
   check is the constant-product gap, `ArithConstant`. (gm2_constfold_4's
   `t * K1 * K1`, which Mesa folds to one inexact constant, no longer
   reaches it: the walk reassociates the pair, mali-fsunires-lowering.md
   section 8.)
4. `vectorize16` pairs the colour's lanes; two texels of one look-up word
   are read through a `vec2` of that word (`Fs::vec16`'s form, no
   instruction).
5. The colour is re-read from its stores after the pairing (a lane paired
   is the pair's half). The look-ups are node events in program order
   (`inline`), and `move_loads` counts a look-up at the varying as the
   load's reader, so the load stays before it.
6. `tex_highp` widens both halves of the coordinate (`F16_TO_F32`) into the
   staging words, as for cflow_148_texbranch.

Byte-equal: gm2_texmulti_1, _2, _3; gm2_constfold_1 (desktop blur's
separable pass, 7f17's shape), _2 (the effect2d Laplace kernel, 3c3d), _3
(its -0.0 weight).

## 3. What stays refused

| Reference | Shape | Mesa | Why not here |
|---|---|---|---|
| gm2_texmulti_4 | 7 taps stepped by a mediump uniform | `(3u, 2u)` as one `FMA.v2f16` of `(3.0, 2.0)` by `u.h00`, `vec2(3u, 0)` by `U16_TO_U32`, the tap `FMA.v2f16 (3u, 0), (-1, 1), v` | `vec2(fneg(a), 0.0)` folded into an `ffma` by `(-1, 1)`, and products of two taps paired: not in the walk's rules |
| gm2_texmulti_5 | terrain's tilt-shift, the step from `v_uv.y`, 5 vertical taps | `abs`, a product pair, `MKVEC.v2i16 0x0.h0, s.h1`, taps as `FMA.v2f16` | byte-equal since proto-terrain-fs (mali-tilt-shift.md) |
| gm2_texmulti_6 | the tilt-shift at tilt 0.0, 3 horizontal taps | the centre tap (at the varying) scheduled first, the `-s` tap last | byte-equal since proto-terrain-fs (mali-tilt-shift.md) |
| gm2_constfold_4 | the non-separable blur, `t * K1 * K1` | the two constants folded into one (inexact in fp16) | byte-equal since plan #387 mali-train-fsunires (the walk's `fmul(#a, fmul(b, #c))` on a pair, nir_opt_algebraic.py:2406; mali-fsunires-lowering.md section 8) |

So desktop blur's separable passes and effect2d's Laplace kernel compile,
and terrain's four tilt-shift shaders do since proto-terrain-fs
(mali-tilt-shift.md: the step arithmetic of _5, and the `ffma(vec, (1, -1),
v)` of a negated step); the non-separable blur and gm2_texmulti_4's uniform
step stay refused.

## 4. effect2d's kernels (plan #367 lower-nonfinite-const, step effect2d)

effect2d fs `3c3d` still stopped at TEX_MULTI after the Laplace kernel of
gm2_constfold_2 compiled. glmark2 normalises the kernel it writes into
`3c3d`: the four edge taps are 0.25 and the centre is -1.0. The references
gm2_fx2d_1..3 (study-effect2d) reduce effect-2d-convolution.frag as
scene-effect-2d.cpp fills it, three ways: Laplace, sharpen (`-1.0` edges,
`5.0` centre) and emboss.

What the walk did not take was a kernel's `-1.0`. `texel * -1.0` is an
fneg of the texel (nir_opt_algebraic.py:296). Mesa folds it into the sum
that reads it as a source modifier:

- gm2_fx2d_2: `FADD.v2f16 r3, r4^.neg, r6^.neg` of two taps, then
  `FMA.v2f16 r0, r0^, u2.w1, r3^` of the centre by 5.0;
- gm2_fx2d_3: `FMA.v2f16 r3, r4^, 0x40000000.neg.h11, r6^.neg` of the
  emboss `-2.0` tap.

`multi_forms` now admits an fp16 negation of a texel, both as a node and as
a colour operand. The pair graph already makes the modifier. Nothing else
changed: the zero taps fold away (CONST_FOLD, done), the centre tap reads
the varying as it is loaded, and every other tap is an `FADD_IMM.v2f16` of
the converted pair.

Results (`tests/mali_effect2d_tex.rs`): gm2_fx2d_1, _2 and _3 are
byte-equal. The reference sweep shows no other change. glmark2: `3c3d`
compiles, so scene 12 is compile-clean (21 to 22 of 33).
`tools/mali/corpus-verdicts.txt` does not move.

## 5. A highp coordinate (plan #367 lower-train-3 step 4, proto-scene11-77c5)

bump fs `77c5` (scene 11) is mediump but declares its coordinate varying
highp (`HIGHP_OR_DEFAULT`). Its taps `v + vec2(k, 0.0)` are fp32
arithmetic: lower_precision lowers nothing that reads a highp varying.
Mesa (gm2_hpmulti_1, _2):

- keeps each moved lane one `FADD_IMM.f32` of the loaded word
  (`FADD_IMM.f32 r0, r0, #0x3E800000`);
- folds the other lane's `+ 0.0` to the loaded word, because 32-bit NIR
  vectors are scalar by then (`bi_vectorize_filter`), so the scalar
  `fadd(a, 0.0)` folds;
- reads the words with no conversion (`TEX_SINGLE ... @r0:r1`;
  `tex_highp` already skips `F16_TO_F32` for fp32 lanes). The texels and
  the colour stay fp16.

`pair_coords` leaves such a coordinate unpaired and folds the zero lane;
`multi_forms` admits `fadd(highp lane, constant)` at 32 bits. Both cases
are byte-equal (`tests/mali_77c5.rs`), and no other reference of
`tools/mali/testdata` changes. 77c5 does not compile yet: it next stops,
with the same TEX_MULTI text, at its lit colour, which reads other varyings
beside the look-ups (`NormalEye - height_factor * dh.x * TangentEye`, then
normalize, dot, max and pow). That form has no reference; admitting it as
it is reaches a back-end defect (`IrIndex`), so it stays refused and is
pinned in the test.

## 6. 77c5's lit colour beside the taps (plan #508 study-tex-bump)

Section 5 made 77c5's three taps byte-equal (gm2_hpmulti_2). The shader
still stops at `TexCount` in `multi_forms` (`nir_fs/coords16.rs`), at the
colour. The form of bump fs `77c5` (scene 11, `bump:bump-render=height`):

- a mediump shader, its coordinate varying highp, the others mediump
  `vec3` (a normal, a tangent and a bitangent);
- three plain 2D look-ups of one texture: one at the varying, two at
  `fadd(highp lane, 0.000977)`. The x texel of each is read, and two
  differences `dx`, `dy` are taken;
- a bent normal `n - 13.0 * dx * t - 13.0 * dy * b`, normalised;
- two clamped dots with constant unit vectors: a light `normalize(20, 20,
  10)` and a half vector. The second is raised to the constant power 100.0;
- the colour: a constant base, plus a highlight colour that is a product
  of two constants (`0.2 * 0.8`) times the highlight, plus `0.8` times the
  Lambert term. No uniform other than the sampler.

The references are Mesa 26.2.1 on drm-shim (`tools/mali/drm_shim_ref.sh`,
`--uniform-values`). They are original reductions; no glmark2 text is
committed:

| Reference | What it adds | Words |
|---|---|---|
| gm2_bumph_1 | the taps and the bent normal, written as it is | 37 |
| gm2_bumph_2 | normalised, one clamped Lambert dot, a constant base | 48 |
| gm2_bumph_3 | the half-vector dot, `pow(.., 100.0)`, the two-constant colour: 77c5's whole form | 63 |

gm2_bumph_3's fragment program is 77c5's. Mesa was drawn once with the
corpus text of 77c5 and its vertex shader 270a
(`tools/hostharness/glmark2/run.sh`, not committed). The fragment words,
the FAU words, the register count and the preload are equal. So
byte-equal on gm2_bumph_3 is byte-equal on 77c5.

### 6.1 What Mesa draws (gm2_bumph_3, the fragment program)

```
 0 LD_VAR_BUF_IMM.f32.slot0.v4 ... @r0:r1:r2:r3, index:0x0   uv.xy and n.xy: one packed fp32 load
 3 TEX_SINGLE.slot1 ... .r.2d.computed @r4, @r0:r1, ..      tap 0 at the load's words
 4 FADD_IMM.f32 r5, r0, #0x3A800EAE                         tap x: section 5's form
 9 TEX_SINGLE.slot2 ... @r5, @r6:r7, ..
10 FADD.v2f16 r5, r5^.h00, r4.neg.h00                        dx at once after its look-up
11 FADD_IMM.f32 r1, r1^, #0x3A800EAE                         tap y
14 TEX_SINGLE.slot0 ... @r0, @r0:r1, ..
15 FADD.v2f16.discard r0, r0^.h00, r4^.neg.h00               dy
16 V2F32_TO_V2F16 r1, r2^, r3^                               (n.x, n.y)
17 LD_VAR_BUF_IMM.f32.slot1.v4 ... index:0x10                n.z, t.xyz
18 V2F32_TO_V2F16 r2, r6^, r7^                               (n.z, t.x)
19 FMA.v2f16 r3, u2.w1, r5^.h00, 0x0.neg                     13.0 * dx, 13.0 a pushed pair (0x4A804A80)
20 V2F32_TO_V2F16 r4, r8^, r9^                               (t.y, t.z)
21 MKVEC.v2i16 r5, r2.h1, r4.h0                              (t.x, t.y) across two conversions
22 FMA.v2f16 r1, r3.neg.h00, r5^, r1^                        n.xy - s * t.xy
23 FMA.v2f16 r2, r3^.neg.h00, r4^.h11, r2^.h00               n.z  - s * t.z
24 FMA.v2f16 r0, u2.w1, r0^.h00, 0x0.neg                     13.0 * dy
25 LD_VAR_BUF_IMM.f32.slot2.v3 ... index:0x20                b.xyz
26 V2F32_TO_V2F16 r3, r4^, r5^                               (b.x, b.y)
27 FADD.f32 r4.h0, r6^, 0x0.neg                              b.z narrowed alone
28 FMA.v2f16 r1, r0.neg.h00, r3^, r1^                        N.xy
29 FMA.v2f16 r0, r0^.neg.h00, r4^.h00, r2^.h00               N.z
30 FMA.v2f16 r2, r0.h00, r0.h00, 0x0.neg                     dot(N, N): z, then y, then x
31 FMA.v2f16 r2, r1.h11, r1.h11, r2^.h00
32 FMA.v2f16 r2, r1.h00, r1.h00, r2^.h00
33 FRSQ.f16 r2, r2^.h00
34 FMA.v2f16 r1, r1^, r2.h00, 0x0.neg                        N.xy * rsq
35 FMA.v2f16 r0, r0^.h00, u3.w0, 0x0.neg                     N.z * (H.z, L.z) first ...
36 FMA.v2f16 r0, r0^, r2^.h00, 0x0.neg                       ... then * rsq
37 FMA.v2f16 r0, r1.h11, u3.w1, r0^                          both dots as one pair: .h0 H, .h1 L
38 FMA.v2f16.clamp_0_inf r0, r1^.h00, u3.w1, r0^             max(.., 0.0) a clamp modifier
39 F16_TO_F32 r1, r0.h0                                      pow(.h0, 100.0), fp32 ...
40-48 FREXPE.f32.log, S32_TO_F32, FADD_LSCALE.f32, FLOGD.f32, FMA.f32,
      MOV r2, u4.w1, FMA_RSCALE.f32 r1, u4.w0 (100.0), .., F32_TO_S32, FEXP.f32
49 FADD.f32 r1.h0, r1^, 0x0.neg                              ... narrowed
50 FMA.v2f16 r2, u5.w0, r1.h00, 0x2E660000.h11               rg: 0.16 * hl + 0.1
52 FMA.v2f16 r1, u5.w1, r1^.h00, r3^                         ba: (0.16, 1.0) * hl + (0.1, 1.0)
53 FMA.v2f16 r2, u6.w1, r0.h11, r2^                          + 0.8 * lam
54 FMA.v2f16 r0, u7.w0, r0^.h11, r1^                         + (0.8, 1.0) * lam
55 ATEST ... r0.h1                                           alpha from the colour's .h1
```

The parts, and what each one already matches:

- **Taps, words 0-15.** These are gm2_hpmulti_2's words 0-15 with two
  changes. The slot-0 load is `v4`, because Mesa packs the varyings
  (`uv` 2 lanes, then `n`, `t` and `b` 3 lanes each, into three slots).
  The registers move up two, because n.xy holds r2:r3. Our walk is
  byte-equal on gm2_hpmulti_2 (section 5).
- **The bend, words 16-29.** Each fp16 varying pair is converted where it
  is first read, as Mesa's packed lanes: (n.x, n.y), (n.z, t.x), (t.y, t.z),
  (b.x, b.y). The lone b.z is narrowed with `FADD.f32 rX.h0, .., 0x0.neg`.
  Our walk's conversion nodes are these pairs already: for gm2_bumph_1 it
  made `f2f16(n.x, n.y)`, `f2f16(n.z, t.x)`, `f2f16(b.x, b.y)` and lone
  `f2f16` of t.y, t.z and b.z. In Mesa, t.y and t.z are one pair. `13.0 *
  dx` is one product by the pushed pair `u2.w1`. `n - s * t` is one
  `FMA.v2f16` with `.neg` on the scalar, for xy and for z. The t.xy pair
  across two conversions is a `MKVEC.v2i16`.
- **Normalise and the two dots, words 30-38.** These are word for word the
  form of gm2_texswz_8's words 12-20 (bump-normals 487d's lighting,
  `tests/mali_487d.rs`). Both dots are vectorised into one fp16 pair: the
  half vector in .h0 and the light in .h1, their constants pushed as pairs.
  `max(x, 0.0)` is `.clamp_0_inf` on the last `FMA`. Word 35-36 is
  `(N.z * C) * rsq`, not `(N.z * rsq) * C`: nir_opt_algebraic.py:2394,
  "Propagate constants up multiplication chains". This is the reorder at
  which gm2_texswz_8 first differs on our side (word 17, the constant-product
  family that `tests/mali_487d.rs` pins).
- **pow and the colour, words 39-55.** The same instructions as gm2_texswz_8's
  words 21-37, and the same FAU words except the highlight colour.
  `0.2 * 0.8` folds in fp32 to `0x311E` (a literal 0.16 is `0x311F`).

gm2_bumph_1 and gm2_bumph_2 are the steps toward this:

- gm2_bumph_1 (no normalise) orders differently. The conversion of n.xy, the
  slot-1 load and its conversion come between the first and second look-up,
  and the y tap after the x term of the bend. This is the order of Mesa's
  scheduler for that graph: the fix must reproduce it, not assume
  gm2_bumph_3's order. Alpha is `MKVEC.v2i16 r2, r0^.h0, u3.w0.h0` of a
  pushed `(1.0, 1.0)`.
- gm2_bumph_2 (one dot) takes `normalize` out of the dot. The dot runs on
  the unnormalised N, and rsq is the last product:
  `FMA.v2f16.clamp_0_inf r0, r2^.h00, r0^.h00, 0x0.neg`. This is the same
  constant propagation as above.

### 6.2 Where our walk refuses

77c5 takes the `multi16` route (`mod.rs` `compile_stage`: several plain
2D look-ups, one computed, no `if`, loop or discard) and then
`select_highp`, `pair_coords` and `multi_forms`. All three references are
refused there with `TexCount`.

The first node refused is `fmul(13.0 * dx, f2f16 lane of t.x)`. The
`colour1` check of `multi_forms` admits only a constant, a texel, or an
fp16 add or mul over those. A converted varying lane is not a colour
operand. Past it, the route has none of the tail's forms:

- an `ffma` with a negated product;
- `frsq`;
- a dot vectorised over two constant vectors;
- `fmax(x, 0.0)` as a clamp;
- the fp32 `fpow` island.

Section 5 found that admitting the colour as it is reaches `IrIndex`. The
`Alu::Fpow` arms of `nir_fs/operands.rs` take only a raw varying lane or
a constant as their source.

The lone-look-up route (`nir_fs::select`, the last arm of
`compile_stage`) already draws this whole tail. On it, gm2_texswz_8 is
byte-equal up to word 16. It does not take 77c5 because its guard
(`nir_fs/selection.rs`, "more than one look-up ... a computed coordinate
... has no reference") refuses several look-ups when one is computed.

### 6.3 The rule the lowering needs

A mediump shader is 77c5's form when:

- it has several plain 2D look-ups;
- every computed coordinate is section 5's highp form (each lane the
  loaded word or `FADD_IMM.f32` of it and a constant, no fp16 coordinate
  arithmetic);
- it has no `if`, loop or discard.

Such a shader needs nothing that `multi16` adds for fp16 coordinates:
`convert_inputs16` placement for a coordinate, `coord_pair`, the
tilt-shift step. Its look-ups are section 5's. Its colour is the
lone-look-up route's fp16 arithmetic over texel lanes and converted
varying lanes.

The fix gives that colour to the arithmetic that already draws it. It
should not make `multi_forms` a second list of every lit form. Concretely,
it should do one of the following, decided by which one leaves gm2_hpmulti_1
and _2 byte-equal:

1. Let `nir_fs::select` take several look-ups whose computed coordinates
   are all section 5's highp form. The look-ups stand in program order
   among the nodes, each `FADD_IMM.f32` and its staging `MOV`s before its
   look-up. gm2_hpmulti_1 and _2 then move to this route and must stay
   byte-equal.
2. Or keep `multi16` and widen `multi_forms` to the forms that the
   gm2_bumph references show. For each, the route's emitters must draw
   what `select` draws:
   - a converted varying pair or lane as an fp16 operand, with the
     cross-conversion `MKVEC.v2i16` pair;
   - `ffma(fneg(s), v, n)` with the scalar's `.neg`;
   - `frsq` of a dot of three lanes ordered z, y, x;
   - two dots with constant vectors as one pair;
   - `fmax(x, 0.0)` as `.clamp_0_inf`;
   - `fpow` by a constant as the fp32 island.

Either way:

- **The constant up the chain.** gm2_bumph_2 and _3 need the
  constant-up-the-chain reorder of `(x * rsq) * C` to `(x * C) * rsq`
  (nir_opt_algebraic.py:2394), as gm2_texswz_8 does. Until that lands,
  their test can only be "byte-equal up to that word", pinned like
  `tests/mali_487d.rs`. 77c5 then compiles (scene 11's verdict moves),
  with that one difference.
- **The order of gm2_bumph_1.** gm2_bumph_1 does not reach that reorder.
  It is the reference whose word order (section 6.1) decides how the
  look-ups and the varying loads interleave.

### 6.4 What was done (plan #508 fix-tex-bump)

The second way of section 6.3: 77c5 keeps the `multi16` route. A shader
of this form is `lit_taps` (`nir_fs/coords16.rs`): several plain 2D
look-ups of one texture, every computed coordinate section 5's highp
lanes, and fp16 arithmetic that reads a converted varying lane. For it:

- **Admission.** `multi_forms` admits the lit colour's one-lane fp16
  operations: sums, products, multiply-adds, negations, `inversesqrt` and
  `max(x, 0.0)` over constants, texels, converted varying lanes and each
  other. Nothing else is admitted, so `multi_forms` is not a second list
  of the lone route's forms.
- **The order (gm2_bumph_1 against _2 and _3).** The two orders of section
  6.1 are two facts of GLSL's tree grafting, read from the drm-shim's NIR:
  - Written to the colour as it is, the whole sum is grafted into the
    store, and `dx` into the sum. glsl_to_nir then visits the tree,
    children first and left to right: `v_n`, the look-up of `dx`, `v_t`.
    `order_keys` gives every node of such a nested graft one key, so they
    stood in the order the IR made them (the taps first). `graft_order`
    puts the nodes of one key in the tree's order: each IR operation's
    lanes together, after every lane's operands.
  - Under `normalize` nothing is grafted into the argument: the three
    look-ups and both differences stand before `v_n`'s conversion. The
    shim shows the same for one tap, and shows the graft happening for
    `abs`, `max` and `dot` of the same sum. `order_keys` now leaves a
    local that makes a look-up ungrafted when its read is in the argument
    of a call that reads its parameter twice (`call_argument_locals`,
    `nir_fs/order.rs`). Other locals under such an argument are not
    measured and keep their place.
  `graft_order` also puts the nodes in the order of their keys before the
  pairing, so that the pairing meets the two dots as NIR has them: the
  highlight's, read first by the colour, is the pair's low lane.
- **The conversions.** A varying whose first lane was converted beside the
  slot before's last lane has its next two lanes converted as one pair
  (`convert_inputs16`: t.y and t.z). They stand where the tree reads the
  varying, not at their first reader (`pair_coords`).
- **The pair across two conversions.** A vector operation's first two
  lanes that read two conversions (t.x, t.y) are one operation of two
  lanes over their `vec2` (`conv_pair16` in `vectorize16`): `MKVEC.v2i16`,
  then `FMA.v2f16` with the scalar's `.neg`.
- **`pow`.** The fp16 `pow` by a constant becomes the widened base, the
  fp32 power and the narrowing (`lit_pow32`), which the highp rows draw.

gm2_bumph_1 is byte-equal in every region. gm2_bumph_2 and _3 are
byte-equal up to the constant up the chain (section 6.3), their first
differing words pinned in `tests/mali_gm2_bump_height.rs`. After that word
two more differences wait, neither of this family:

- the constant-product reorder itself (`tests/mali_487d.rs`'s family);
- the colour words. Mesa keeps `rg` and `ba` two operations of two lanes
  (`FMA.v2f16 r2, u5.w0, r1.h00, 0x2E660000.h11`, then the `ba` one). Our
  walk makes r, g and b one lane and writes it with `IADD.v2u16 r1,
  r0.h00, 0x0`. The values are equal.

77c5 compiles and links with its vertex shader 270a
(`tests/mali_glmark2_corpus.rs`, scene 11).

### 6.5 What stays refused

These keep `TexCount` as today. No gm2_bumph reference draws them:

- a fp16 (mediump) computed coordinate beside a lit colour;
- a uniform in the colour beside several look-ups;
- a cube or a bias among the look-ups;
- several textures.

The first, second and fourth are checked in
`tests/mali_gm2_bump_height.rs`.
