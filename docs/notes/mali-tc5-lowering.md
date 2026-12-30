<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): TC-TC2b and TC-TC5 of the texture-coordinate steps: cases, texmisc dependencies, ordered steps, Mesa references

Plan #387, item `tc5-refs`, at `758a4bb0a`. Design and Mesa 26.2.1 references only: nothing under
`src/` changed, nothing ran on a board. Companion of
[`mali-texcoord-lowering.md`](mali-texcoord-lowering.md) (steps TC1-TC5; this note is its TC2b and TC5)
and [`mali-texmiscres-lowering.md`](mali-texmiscres-lowering.md) (steps `texmisc-lower-1..6`, TM1, TM2).
Neither note was edited. The references are `tools/mali/testdata/deqp_tc5_*`, pinned by
`tests/mali_deqp_d/mali_deqp_tc5.rs`.

```text
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d -- mali_deqp_tc5::
```

## 0. Summary

- **TC5 has no code of its own.** The bias arm of `walk_nodes` (`nir_fs.rs:9610`, the mediump
  `textureCube(s, dir, bias)` arm) checks, in this order: `cube_dir_measured` (`TexCoord`),
  `sampler_array_element` (`TexArrayElement`), `f.uniform_dword(bias).is_none()` (`TexKind`). The
  direction check is the one the implicit arm uses, so TC1/TC2/TC4 widen it for both arms. What is left
  to TC5 is the third check, which is the `TexKind` step 5 (`texmisc-lower-5`, TK3) of the texmisc design
  (it needs step 4's 8.8 pack, `texmisc-lower-4`). **TC5 is "TC4 and TK3 have both landed, then move
  the pins"**, not a step to write.
- Neither alone moves a case: until TC4 lands the bias cases stop at `TexCoord`, and until TK3 lands
  they stop at `TexKind` (a bias that is not a uniform lane). That is why the schedule marks TC5
  "0 pass".
- **TC2b is two things, and one of them has no texmisc step.** The harness over two or more look-ups is
  the `gl_FragColor`-lane family (fclane, `mali-fclane-lowering.md`). A cube array element other than
  the first (`TexArrayElement`) is in none of the texmisc steps: `grep TexArrayElement` finds it in
  neither texmisc note. It needs a step of its own, **TA1** here (section 4), ahead of nothing and
  behind TC2.
- New references: **10** `deqp_tc5_rnd_*` (the bias-arm shapes of `shaders.random.texture.fragment` that
  the three `deqp_texcoord_rnd_bias_*` did not cover), all refused today with the `TexCoord` text and
  pinned so.

## 1. TC5: the cases

The 16 cases of the texcoord note (site `:8671` at `56b5878a`) are `shaders.random.texture.fragment`
cases with a `textureCube(.., bias)`. A host measure of the 29 random-texture cases whose first refusal
on the Verdin iMX95 (`e63ab28e` slices) was `TexCoord` was run at `758a4bb0a`
(`tools/mali/deqp-host-measure.sh --cases <29> --slice <the six e63ab28e slices>`, HOST-ONLY: compile
outcomes only). All 29 are still refused on the host; the shaders are read from its `programs/`.
The cube look-ups with a bias (each is the first or only cube look-up of its shader unless said):

| Case `.N` | Look-up (direction; bias) | Reference | Bias form | Next site after TC4 (source reading) |
|--:|---|---|---|---|
| 0 | `vec3(e, d, c)` (int global, int uniform, float uniform); `b + b` | `deqp_texcoord_rnd_bias_ivec` | fp16 sum of a varying | `TexKind` (TK-C) |
| 8 | `d - vec3(0, c, b)`; `6.5` | `deqp_texcoord_rnd_bias_const` | constant | `TexKind` only if the constant is not read as a uniform word (a folded constant is FAU data: the arm asks `uniform_dword`) |
| 92 | `d * vec3(1, c, b)`; `b - b` | `deqp_texcoord_rnd_bias_mul` | folds to `0.0` | TM1 (a plain `cube.computed`, no bias word) |
| 20 | `c` (a vec3 that is a product-sum of constants and a constant swizzle: `vec3(-2,-2,-17)*vec3(1.5,-1.75,0.25)+vec3(true,-2,3).pts`); `float(b)` | `deqp_tc5_rnd_20` | a varying read whole | `TexKind` |
| 117 | `d + c` (two vec3 varyings); `float(b)` with `b = ivec4(o,n,true,2).a + ivec2(n,-2).t` | `deqp_tc5_rnd_117` | constant that folds to `0` (2 + -2) | TM1 for cube (not drawn by the texmisc note) |
| 135 | `vec3(-2, -5.25, m) - l`; `float(b)`, `b = 1.25` | `deqp_tc5_rnd_135` | constant `1.25` | as 8 |
| 148 | `g` (a global vec3 of constants times a constant); `float(f) - float(c)` | `deqp_tc5_rnd_148` | varying minus a constant (`c` is `true`) | `TexKind`; the shader's second look-up is a 2D `texture2D(a, vec2(d, c) * b)` |
| 149 | `vec3(g, int(f), e)` (int uniform, int global, int global); `float(d) * float(-10)` | `deqp_tc5_rnd_149` | varying times a constant | `TexKind` |
| 3 | `vec3(c, d, float(c))`; `b.g` | `deqp_tc5_rnd_3` | a varying component | `TexKind`; a dead 2D look-up of the same shader is skipped by the liveness pass |
| 39 | `vec3(f, float(false), int(e))`; `e` | `deqp_tc5_rnd_39` | a varying read whole | `TexKind` |
| 58 | `vec3(-1, 0, 6) + vec3(-3, false, l)`; `c - l` (`c = -10 + 6.5 = -3.5`) | `deqp_tc5_rnd_58` | constant minus a varying | `TexKind` |
| 74 | `vec3(b, float(e), -4)`; `vec4(d, 9, c, b).p` | `deqp_tc5_rnd_74` | a varying component | `TexKind` |
| 126 | two cube look-ups: `vec3(-3, h, j) + i` with the bias `vec4(h, g, f, true).s`, and `vec3(e, c, d)` with `float(c)` swizzled `.yxwz` | `deqp_tc5_rnd_126` | a varying; a second varying | `TexKind`, twice |

That is 13 cube-bias shapes, each with a Mesa reference (3 older, 10 new). The cases of the 16 that
the host measure shows past the bias arm: `.102`, `.73` and `.75` now meet `TexVertex`, a later
look-up of their shader ("fs a texture look-up other than texture2D(sampler2D, coordinate)"): their
first refusal moved, and they belong to texmisc steps 3-4 and TM1 (`tk_allf_*`,
`tk_rnd_bias_sum_dead_cubes`, `tk_rnd_bias_zero_dead_cube`); `.24` now meets the `gl_FragColor` lane
text (fclane, `tk_*` none: a 2-look-up shader whose first refusal moved). `.2` has a plain cube look-up
first (the implicit arm, TC4's) and a bias look-up second. Counting the biased look-ups of the
shaders, the 16 of the texcoord note are this table's 13 plus `.2`, `.24` and `.73`/`.75`/`.102` as they
were at `56b5878a`; the host measure cannot tell which of them were counted, so the 16 is **not
re-derived here** (the four outside the table are in other families' pins).

The three look-ups whose bias is constant (8, 117, 135) and the one that folds to zero (92) do **not**
need the 8.8 pack of step 4 at all: they need the constant as a FAU word (8, 135) or no bias word (92,
117). Only the nine with a varying or computed bias need step 4's pack (`FMA.f32.clamp_m1_1`,
`FMA.f32`, `F32_TO_S32.rtz`, `U16_TO_U32`).

## 2. TC2b: the cases

The texcoord note names five references and the texts they meet after TC2 (not re-measured; the compiler
is unchanged and TC2 is not implemented, so these are the note's, unverified readings):

| Reference | Meets after TC2 | Text's owner |
|---|---|---|
| `deqp_texcoord_uapi_struct_cube` | `gl_FragColor` lane | fclane (harness over a 2D and a cube look-up) |
| `deqp_texcoord_uapi_struct_cube_both` | the same (fragment) | fclane |
| `deqp_texcoord_uapi_unused_cube_elem` | `TexArrayElement` (`u_var.m3[1]`) | **no step: TA1** |
| `deqp_texcoord_uapi_array_in_struct` | `TexArrayElement` (and the lane harness) | TA1, then fclane |
| `deqp_texcoord_uapi_struct_in_array` | `TexArrayElement` (and the lane harness) | TA1, then fclane |

`TexArrayElement` is returned at `nir_fs.rs:9626` (bias arm) and `:9663` (implicit arm) by
`sampler_array_element(m, sampler)`. `docs/notes/mali-cube-textures.md` ("an element of a sampler array
other than the first", `fstex_cubeno_texarrayelement_{implicit,bias}`) gives the cause: Mesa numbers an
array's elements together, so `sa[1]` is descriptor index 1 (handle `0x20011801`), while our layout counts
the samplers read and gives index 0; `texture2D(ta[1], ..)` has the same defect on main. The texcoord
note's reading is that the correct word is another descriptor FAU word (`MOV.i32 r4, u3.w1`): that is
what `deqp_texcoord_uapi_unused_cube_elem` pins. No new reference is needed for TC2b: the five pairs
exist, and the two `fstex_cubeno_texarrayelement_*` pairs pin the arm's own shape.

## 3. Which texmisc step each depends on

| Need | texmisc step | In the texmisc note | Cases of this note |
|---|---|---|---|
| the 8.8 bias pack on `cube.computed_bias` | **step 5, TK3** (needs step 4's pack, TK1 bias, and fmaloc T1's cube sequence for a computed direction, train 4) | `mali-texmiscres-lowering.md` 4.2, section 6 order 5 | TC5: 20, 148, 149, 3, 39, 58, 74, 126, 0 (nine) |
| a bias that folds to `0.0` is a plain look-up (no bias word) | **TM1** (written for the 2D look-up; the cube arm needs the same fold) | 4.1 TK-Z | TC5: 92, 117 |
| a constant bias as a FAU word | none: `LodMode::ComputedBias` with the constant as a staging word, as `fm_tk_cube_bias` draws it | 4.3 | TC5: 8, 135 |
| the direction in the bias arm | none: TC1/TC2/TC4 (`cube_dir_measured`, shared with the implicit arm) | texcoord note section 4 | all 13 |
| cube array element | **none** (TA1, this note) | not in the note | TC2b: 3 uapi references |
| the harness over several look-ups | fclane (`mali-fclane-lowering.md`) | | TC2b: `uapi_struct_cube(_both)` and the tails of the other two |

TM1 for the cube arm and the constant-bias arm are the two things the texmisc note's step 5 does not say:
its `fm_tk_cube_bias`, `tm_tk_rnd_cube_bias`, `tk_rnd_cube_bias_const`, `tk_rnd_cube_bias_dead2d` and
`fcm_rnd_cube_bias_neg` are all computed biases. Whoever writes TK3 should add `deqp_tc5_rnd_117` and
`deqp_texcoord_rnd_bias_mul` (zero bias) and `deqp_tc5_rnd_135`, `deqp_texcoord_rnd_bias_const`
(constant bias) as its zero and constant forms.

## 4. Ordered steps

Each step moves its references from `REFUSED` to `LOWERED` or `DIFFERS` in the test that holds them in
the same commit (`mali_deqp_texcoord`, `mali_deqp_tc5`), and updates the note of its owner.

| # | Step | Needs | Moves | References |
|--:|---|---|--:|---|
| 1 | TC2 and TC4 (texcoord note; `cube_dir_measured` widened to constants, uniform words and per-lane conversions, for both arms) | train 4 / 5c as scheduled | the direction text of the bias cases | `deqp_texcoord_rnd_bias_*`, `deqp_tc5_rnd_*` now meet the next text |
| 2 | texmisc step 4 (2D pack, `LodMode::ComputedBias`) | the liveness pass (landed) | none of this note | the 2D references |
| 3 | texmisc step 5 (TK3), including the zero-bias and constant-bias forms of section 3 | steps 1 and 2 | the 13 bias shapes: pass if nothing else refuses | all 13 of section 1 (byte-compare targets) |
| 4 | **TA1** (new): a cube or 2D sampler-array element other than the first reads its own descriptor word; the same check at `:9626` and `:9663` | step 1's TC2 for the cube look-ups of the uapi cases | `uapi_unused_cube_elem` (to its next text), the other two uapi pairs with it | `deqp_texcoord_uapi_*`, `fstex_cubeno_texarrayelement_*` |
| 5 | fclane lane harness over several look-ups | fclane steps of `mali-fclane-lowering.md` | `uapi_struct_cube(_both)` | `deqp_texcoord_uapi_*` |

TA1 can be done any time after TC2; it does not depend on any texmisc step. Step 3 is the texmisc work the
schedule lists as "no item"; with this note its references are complete (no further reference is missing
for it). A schedule entry for TA1 is the planner's: `schedule-refresh-5`.

**Forecast (HOST-ONLY, a bound, not measured past the bias arm):** after steps 1-3, the 13 bias
shapes leave the `TexCoord` and `TexKind` texts. Most random shaders also have other statements (`.148`'s
second 2D look-up, `.126`'s second cube look-up with a swizzle, dead 2D look-ups); whether each then
compiles is the byte-compare of its pin. The texcoord note's "0 pass" for TC5 stays right until measured.
The 13 are the cases that `deqp_*` pairs can pin; the other three of the 16 are `.2`, `.24`, `.73`/`.75`/`.102`
in other families (above).

## 5. References drawn

`tools/mali/deqp_ref.sh <pair> tools/mali/testdata/deqp_tc5_rnd_<N> --instrument shim` from the
`programs/` of the host measure above, with Mesa 26.2.1's drm-shim built by
`tools/mali/drm_shim_ref.sh build` (G610, `--uniform-values`). `tools/mali/nir_refs.sh 'deqp_tc5_*'`
wrote the 10 `.nir.sha` files (0 errors). Each pair is the dEQP shader verbatim; the `.license` files name
the case.

| Reference | Case | `fs.fragment` words |
|---|--:|--:|
| `deqp_tc5_rnd_20` | `.20` | 22 |
| `deqp_tc5_rnd_117` | `.117` | 26 |
| `deqp_tc5_rnd_135` | `.135` | 21 |
| `deqp_tc5_rnd_148` | `.148` | 16 |
| `deqp_tc5_rnd_149` | `.149` | 28 |
| `deqp_tc5_rnd_3` | `.3` | 24 |
| `deqp_tc5_rnd_39` | `.39` | 26 |
| `deqp_tc5_rnd_58` | `.58` | 28 |
| `deqp_tc5_rnd_74` | `.74` | 27 |
| `deqp_tc5_rnd_126` | `.126` | 31 |

`mali_deqp_tc5` pins all 10 as refused with the `TexCoord` text, checks that each file parses and the word
counts, and, when a step lifts one, holds it in `LOWERED` or `DIFFERS`. G310: not drawn here; the G310 =
G610 rule (`mali-g310-vs-g610.md`) holds for texture sequences as for the other references, and
`tools/mali/g310_check.sh` can check these 10 (`g310-equiv-4`'s next pass).

## 6. Not in this note

- Which of the 13 shapes compile, and with what words, after steps 1-3: that is measured by the commit
  that lands the step (the pins are the check).
- The disassembly of the 10 new references (the words are in the `.expect.json`; the texmisc and
  texcoord notes give the sequence of the cube arm and the pack).
- The 16 cases' exact membership at the tip (section 1): a host measure with the tip's refusal order
  would be needed, and `deqp-host-measure.sh` gives first refusals only.
