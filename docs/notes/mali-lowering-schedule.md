<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): one schedule of every lowering step, with case forecasts (plan #387, items lower-schedule, schedule-refresh)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `224cc3f7`, `224cc3f77f4a`, `e24a0d1d`, `cbb6b45b`, `81b3ce19`, `ae2fe717c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: planning note, no code.** Plan #387 has many lowering items that all edit
`src/shaderc/online/mali/**` and so run one at a time. This note puts the steps of every
merged lowering design into one table (section 2), proposes one serial order (section 3), and
lists the steps two designs claim (4a), the steps with no item (4b) and the per-text
forecast against the 100-case line of criterion c2 (4c). It changes nothing under `src/`,
`tests/` or `tools/`, and edits none of the design notes.

Item owners refreshed at the integration tip (`c0142485`): since `lower-schedule` merged at
`f0a8d2af` the plan added the lowering items `fclane-lower-3`, `arith-lower-2/3/4a/4b/5/6`,
`unif2-lower-2`, `constprod-lower-2/3`, `mixcol-lower-2`, `ctrlflow-lower-1`,
`fmaloc-lower-1` and the reference/design items `intval4-ref`, `mali-ref-struct`,
`unif2-struct-redraw`, `libm-fold-design`, `loops3-ref`, `audit-ref`, `texmisc-lower-design`
and the per-design `*-sites` items; the loop, fmaloc and intval-rest designs merged; and the
item `posvary-lower` was repurposed (it now draws the vs16 section-7 references). Case counts
are unchanged from what `lower-schedule` wrote (the designs' own numbers; section 4c's text
counts from `mali-deqp-families.md` 18.2 at `9ac31f30`); a remeasure is `remeasure-tip`'s
item, not this note's refresh. **Section 5 (schedule-refresh-2) adds the post-train families
unifmp, vsunif, vsuarr, opform, mixprec2 and nonfin, with the proposed Train 3.**

## 0. Sources, and what the numbers are

Read: `mali-intval-vs16-lowering.md`, `mali-arith-lowering.md`, `mali-fclane-lowering.md`,
`mali-posvary-lowering.md`, `mali-unif2-lowering.md`, `mali-mixcol-lowering.md`,
`mali-constprod-lowering.md`, `mali-loops-lowering.md`, `mali-fmaloc-lowering.md`,
`mali-intval-rest-lowering.md` (all merged designs), `mali-deqp-families.md` section 18 (the
ranked table), and, where **no `*-lowering` design is merged yet**, the reference notes
`mali-deqp-cfold2.md` section 4 (its steps A, C, D, B), `mali-deqp-ctrlflow.md` section 5
(its steps 1-6), `mali-deqp-negzero.md` section 4, `mali-deqp-intval.md`,
`mali-deqp-texmisc.md` section 4, `mali-deqp-misc2.md` section 4,
`mali-deqp-defects.md` and `mali-deqp-compiled-audit.md` (fix candidates D1, V1, F1, S1).
No `mali-cfold-lowering.md` or `mali-ctrlflow-lowering.md` exists: CF1's and CT1's step split
are the reference notes' own, and a design that lands may move it. `mali-deqp-loops.md` and
`mali-deqp-fmaloc.md` stay read for the case tables; their step splits were superseded by the
merged designs. Rows built on a reference note are marked **(ref note)**: their step split is
that note's, and the design that lands may move it.

- **Forecast cases** are the design's own number: cases whose **first refusal** is the text
  and that the step moves. They are an **upper bound of cases that leave the text**, not
  passes: a case then meets its next refusal, and a random program finishes only when
  every operation in it is lowered. Where a design says "cases whose shader then compiles"
  the row says so; none of the merged designs forecasts passes, except where noted.
- The text counts of section 4c start from `mali-deqp-families.md` 18.2 (host, `9ac31f30`;
  Fail + NS + Pass of the 10,597 refused-at-`37305608` cases). They are **not** the board's
  must-pass counts. The 100-case line is applied to these counts; the board rerun
  (`board-rerun-1`) re-ranks.
- Text abbreviations: A `Arithmetic`, C `ColourForm`, UT `UniformType`, UP `UniformPrecision`,
  AC `ArithConstant`, LM `LoopMediump`, LV `LoopVertex`, FU `FsUniform`, IV `IntValue`,
  CF `ConstantFold`, UA `UniformArray`, IR `Defect(IrIndex)`, TC `TexCoord`, MP `MixedPrecision`,
  FO `FsOperandForm`, FMA `FusedMultiplyAdd`, NZ `NegZeroShared`.

## 1. How the rows are named

`IR1` irindex-fix; `V1..V4` intval vs16 sessions; `R1` intval-rest steps 1-4 (the design's step 0 is its
step 1 session's first hour, references by `intval4-ref`); `F1`, `F2B`, `F2D`, `F2C`, `F2E` fclane (the design's
two steps; the plan split its mechanism C and E out as `fclane-lower-3`); `A1a..A8` arith; `P1..P5` posvary (no
item today: the plan item `posvary-lower` was repurposed to draw the vs16 section-7 references);
`U1..U9` unif2 (the design's step numbers; it labels its step 1 `U0` and step 2 `D1`); `MX0..MX5` mixcol (its step
numbers); `K0..K8` constprod (its S0..S8); `N1..N3` negzero; `A0`, `LS1..LS11` loops (`LSn` = `mali-loops-lowering.md`'s S1..S11,
formerly the ref note's); `T1`, `T2` fmaloc (`T1` = its ranked steps 1, 4, 7; `T2` is not in the fmaloc design);
`CF1`'s parts `CF-A`, `CF-C`, `CF-D`, `CF-B` (`mali-deqp-cfold2.md` 4); `CT1`'s steps 1-6 (`mali-deqp-ctrlflow.md` 5);
`DF1` and `MISC` the texts whose fixes have no lowering item.

## 2. Every step of every design

Item column: the plan #387 item id that owns the step (done / in review / running / ready /
todo), or **no item**. "Needs" lists prerequisite steps (section 3 turns them into the order).
Each design's first action now has a `*-sites` item (running or ready: `vs16-sites`,
`arith-sites`, `constprod-sites`, `fclane-sites`, `loops-sites`, `mixcol-sites`, `unif2-sites`,
`posvary-sites`, `fmaloc-sites`, `misc2-sites`, `ctrlflow-sites`) that measures each pinned
reference's refusal site at the tip and maps it to the step; it is named once per family.

### 2.1 Integer and boolean (intval, irindex)

| Id | Design step | Text(s) | Forecast cases (kind) | Un-ignores / refs | Needs | Item |
|---|---|---|---|---|---|---|
| IR1 | `Defect(IrIndex)` (families 18.4; `FsPrecision::of` re-parse of a bvec/bool source, unconfirmed) | IR | 187 (first refusal; 185 direct + 2 link errors; groups swizzles 108, conversions 45) | none known (`mali-deqp-irindex.md` landed: irindex-ref done) | - | irindex-fix (ready) |
| V2 | vs16 M5 + M6: the two gates (`UniformPrecision` for a mediump int, `UniformType` for an int uniform) and the `vs_is_uniform_word` bool-by-type fix | UT, UP | UT 346 (`vs_int_uniform`) + UP 99 first refusals; **a gate, not a pass count** (the cases move to loops/indexing/random). `vs_struct_uniform` 116 is UT too; whether M6 takes it is open (4c assumes it does not) | none; moves pinned refusals in `mali_deqp_loops.rs`/`mali_deqp_uniarray.rs` | - | intval-vs16 (vs16-2; ready) |
| V1 | vs16-1: M1 narrow mediump operands, M2 `fmin`/`fmax` rule and 16-bit mask, M3 arm for scalar and `bvec3` | A (board: IntValue) | 8 + a few (first refusal) | `opvs_logical_and` DIFFERS->LOWERED, `opvs_not_equal_bvec3` REFUSED->LOWERED | - (V2 independent) | intval-vs16 (vs16-1; ready) |
| V2b | vs16 section 10: the width-two (four after R9) 32-bit bool reduction `LSHIFT_OR/AND.i32 ... .not` for bool uniform words | A (`vs_reduce`) | 179 (`uniform_api.bool_compare` vs; first refusal) | `deqp_arith_uniform_api_bool_compare_vs_none` and its siblings (R9, the width-four bool uniform shape, is being drawn by `posvary-lower`'s new deliverable, in review) | V2 (bool word by type); unif2 D1 for the `.not` forms (U2) | intval-vs16 (design 10: the vs16-2 session adds this arm; its item title does not name it yet - 4a) |
| V3 | vs16-3: M3 widths 2 and 4, whole-vector `==`/`!=`, `ior`/`ixor`/`not`, the `float_compare` vector forms | A | about 70 of the 87 named mediump vertex operator cases (first refusal; 86 = arith step 6's overlap, 8 of them in V1 -> 78) | the section-7 references R1-R10: being drawn by `posvary-lower` (in review: `deqp_vs16ref_*`, `tests/mali_deqp_e/mali_deqp_vs16ref.rs`) | V1; the section-7 references | intval-vs16-3 (todo) |
| V4 | vs16 M4: mediump compare results into a colour; fp16 uniform operands (`vsapi_mat2`, `vsapi_struct`, `ck_lane_mediump`, `rnd_vs_mediump_kept`) | A | not counted by the design (4 DIFFERS references) | those 4 references | V3 | intval-vs16-3 ("3b: the rest of M3 and M4"; vs16 6 keeps a vs16-4 only if it does not fit) |
| R1 | intval-rest steps 1-4: fragment int/bool shapes (design merged: `mali-intval-rest-lowering.md`; counts from families 18.3) | IV | 271 first refusals (`int_uniform` 101, `ivec_operator` 72, `random_mixed` 40, `bool_uniform` 31, `step_sign` 21, other 6); +146 `isok_int_round` (A/FO, arith X2) | the fs `deqp_intval_*` references; the 22 `deqp_intrest_*` pairs of the design's section 7 (`intval4-ref`, in review) | - (fs step 1 `ab9cde96` landed); step 3 needs the U1 redraw, U2 (unif2 D1) and fclane C, and shares the array layout work with U3 | intval-rest (step 1 only, todo); steps 2-4 **no item** (4b) |

### 2.2 `gl_FragColor` lane sources (fclane design)

| Id | Design step | Text | Forecast cases (kind) | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| F1 | step 1, mechanism A: computed fp32 lane narrowed alone, `MKVEC`/`U16_TO_U32`, mirrored `(0.0, lane)` word, `FMA.v2f16` post-step | C | 406 (first refusal) | `op_pair_{yz,xyz,xyzw,x}`, `mat_cols_sum`, `mat_elem_pairs`, `mat4_swz_sum`, `mat_vec_lanes` (8 refs) | - (`fclane-sites` measures each reference's site first) | fclane-lower-1 (todo) |
| F2D | step 2, mechanism D: fp16 vector trees over converted pairs (`.hN` swizzles, `Leaf::Straddle`) | C | 138 (`tex_coord_ramp` 20, `vec3_local` 52, `rnd_vec4` 66: the last is not promised whole) | those 3 refs | F1 | fclane-lower-2 (todo) |
| F2B | step 2, mechanism B: two halves of different sources (`varying_merged`, `struct_fields`, `tex_zw_lane`) | C | 36 | those 3 refs | F1 | fclane-lower-2 (todo) |
| F2C | step 2, mechanism C: broadcast of a computed bool-float lane (`bcast_compare_*`, `bcast_const`) | C | 233, of which 94 read a struct uniform (the references are now drawable: `gl_ref.py` struct members landed with `fclane2-struct`, and `mali-ref-struct` (running) computes struct-member values in `tests/mali_ref`); 139 checkable | `bcast_compare_{int,bool,float,array}`, `bcast_const` | R1 steps 1-2 and A1a/A1b (the mask lowerings) | fclane-lower-3 (todo; the plan split mechanism C out of fclane-lower-2) |
| F2E | step 2, mechanism E: `op_pair_other` (bvec2 round trips) | C | 8 | `op_pair_other` | R1 steps 1-2, F1 | fclane-lower-3 (todo) |

### 2.3 Arithmetic built-ins (arith design; counts are arith section 3, `Moves`)

| Id | Design step | Text | Forecast cases (first refusal) | Refs | Needs | Item |
|---|---|---|---|---|---|---|
| A1a | 1a: fs `a / b` (`Frcp` of a lane, `mod`, `smoothstep`, matrix `/`) | A | 179 (107 operator suite + 54 matrix) | 12 | - | arith-lower-1 (ready) |
| A1b | 1b: fs fp32 transcendental kernels (`sin cos tan log log2 pow`, `exp2`) | A | 187 | 17 | - | arith-lower-1 (ready) |
| A2 | 2: vs fp32 built-ins, `vs_clamp` of two computed operands | A | 189 | 21 | A1b (`transc32`) | arith-lower-2 (todo) |
| A3 | 3: fs `floor ceil sign`, float `!=`, `sqrt`/`inversesqrt` random | A | 141 | 14 | - (its float `!=` is also the audit cause F1: `ctrlflow-design` + `audit-ref` land the fp32 two-varying compare) | arith-lower-3 (todo) |
| A4a | 4(a): pair trees, `min max clamp` and the add/sub/mul family | FO + A | 216 for step 4 as a whole (`FsOperandForm` 152 assumed to be all in step 4, the other 64 in A) | 26 (a+b) | - (widest risk: `mali_fs_arith.rs`, glmark2 corpus) | arith-lower-4a (todo) |
| A4b | 4(b): `mix reflect cross`, matrix `+`, `storeoutput` | FO + A | rest of step 4 | (in the 26) | A4a | arith-lower-4b (todo) |
| A5 | 5: fs `bcsel` of computed arms; `indexing.dynamic_select` 60 is the local-array mechanism | A | 96 | 6 | - | arith-lower-5 (todo) |
| A6 | 6: vs fp16 forms of mediump ops (`exp log tan ceil sign min max clamp`, `vs_reduce`) | A | 159, **of which 86 are V1+V3's** (see 4a): 73 are this step's | 20 | V2, V3 | arith-lower-6 (todo) |
| A7 | 7: composites `acos asin atan atan2 faceforward refract` (fs) | A | 48 | 12 | A1a, A3, A4 | **no item** (4b) |
| A8 | 8: `do_rebalance_tree` chains (`Rebalance`, a separate text, 12) | `Rebalance` | 12 | 1 | - (`mali-deqp-misc2.md` 4 step 4 gives this step the references its own one does not cover) | **no item** (4b) |
| X1, X2 | constant folds 75; integer/bool 325 (179 = V2b, 146 = R1) | A | 400 | - | not this family's | X1 -> CF1 (`cfold-design` for CF-A; **no item** for CF-C/D/B); X2 -> V2b (intval-vs16), R1 |

Items 1a and 1b are `arith-lower-1`: two commits in one session or two sessions (design 4).
Design 6's first action - printing each pinned reference's refusal site at the tip - is the
item `arith-sites` (running), and the arith steps start from its mapping.

### 2.4 Posvary (posvary design; 42 cases, HOST-ONLY)

| Id | Design step | Text | Forecast cases | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| P1 | step 1: M3, a varying the vertex shader never writes (filter outputs with no store) | `VaryingForm`/`PositionLane` | 4 | `unwritten_{not_declared,declared_unused,declared_dead_read,negative_vs}` | - | **no item** (4b; the plan id `posvary-lower` was repurposed to the vs16 section-7 references, in review) |
| P2 | step 2: M2, `fract` of a local copy (`Undef` lane of `Ffract`) | `PositionLane` | 6 (up to 22 with 16 `FMA` cases of the same shader) | the six `fract_*` | - | **no item** (4b) |
| P3 | step 3: M1a (dead lanes leave the reads) + M1b (`pack_lanes`, scalar flat after a smooth vec4) | `VaryingNotFromAttribute` | 16 (part of 31) | `flat_sep_rnd13`, `flat_sep_kau_bs26` | - | **no item** (4b) |
| P4 | step 4: M1c (the fill, one record per run, `.v3` shrink) + M1d (`tex_uniform_w`) | same | 15 (rest of 31) | `flat_sep_vec4_bs51`, `flat_lane_vec4_v86`, `flat_lane_vec4_c30`, `tex_uniform_w{,_array}` | P3 | **no item** (4b) |
| P5 | step 5: M4, a loop's phi in a varying (`loop_phi_array`) | same | 1 (NotSupported) | `loop_phi_array` | LS-array/int-uniform loop (no posvary step owns it) | **no item** (4b) |

(`posvary-sites`, running, measures each posvary/varylink2 reference's site at the tip first.)

The design says the 29 + 2 cases of M1 "can move to another refusal after this" (random shaders most).

### 2.5 Uniform types and arrays (unif2 design; counts of `mali-deqp-unif2.md`)

| Id | Design step | Text | Forecast cases | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| U1 | step 1 (`U0`): `gl_ref.py --uniform-values` for arrays and struct members, redraw | none | 0 (tools) | none | - | done as `fclane2-struct` (`gl_ref.py`); the redraw is `unif2-struct-redraw` (running). `unif2-lower-1` is titled "step 1" = this step, which it can no longer change: retitle it to steps 2+3 (4a) |
| U2 | step 2 (`D1`): the bool word (`fau.rs`, `select.rs`, `program.rs`, `frame.rs`; GL stores 1, Mesa `~0`) | none | 0 | none | must land with U3, before U6 | unif2-lower-1 (ready, after the 4a retitle) |
| U3 | step 3: M1, int/bool/ivec/bvec array element rule, top-level arrays, both stages | UA, FU | 226 (`arr_bool_array` 95, `arr_int_array` 46, `fs_int_uniform` 52, `fs_bool_uniform` 33); families' texts: UA 137, FU 76 | the `arr_*`, `fs_int_uniform`, `fs_bool_uniform` refs (first as the prerequisites land) | U2; V2 (vertex), R1 and F1 (fragment compare and lane) | unif2-lower-1 (ready, after the 4a retitle) |
| U4 | step 4: host forecast of M1 | none | 0 (a measure) | none | U3 | **no item** (a measure, not a lowering; `remeasure-tip` and the board reruns are the other measures) |
| U5 | step 5: M3, struct uniforms (leaf rows, member arrays, nested) | UT, FU, UA | 191 (`vs_struct_uniform` 134, `fs_struct_uniform` 55, `arr_struct_array` 2) | `vs_struct_uniform`, `fs_struct_uniform`, `arr_struct_array` (redrawn by `unif2-struct-redraw`, running) | U1, U3, V2 (vertex int members) | unif2-lower-2 (todo) |
| U6 | step 6: M4, vs bvec/bool compare chain (`.not` first lane) | A | 67 (`vs_bool_uniform`) | `vs_bool_uniform` | U2, V2b (shared `vs_reduce`) | **no item** (4b) |
| U7 | step 7: M5, two uniform words as one fp16 pair (`fs_other`) | FU | 7 | `fs_other` | F1 | **no item** (4b) |
| U8 | step 8: M6, a mat3 array element, fp16 | UA | 1 | `arr_mat_array` | - | **no item** (4b) |
| U9 | step 9 (`M2` check): `fs_mat_uniform` 119, `vs_mediump_struct` 53, `vs_mediump_array` 25 = 197): **check only**, the lane is fclane's | C (FU) | 197 owned by fclane | those 3 refs | F1 | fclane-lower-1/2 (todo; no unif2 session) |

(`unif2-sites`, running, measures each unif2/uniarray reference's site at the tip first.)

### 2.6 Mixprec and colourpair (mixcol design; 243 cases)

| Id | Design step | Text | Forecast cases | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| MX0 | step 0: make the site a measured fact | none | 0 | none | - | `mixcol-sites` (running; it also maps each mixcol reference to its step, as design 5 orders steps 1, 2, 4, 3, 5) |
| MX1 | step 1: M4, the pair as an operand, the operator harness | `ColourPair` etc. | 18 | `ck_scale`, `ck_scale_highp`, `lz_scale` | - (shares `vectorise` with F1: serialise) | mixcol-lower-1 (ready) |
| MX2 | step 2: M4, random sums and products | `ColourPair`, `ColourZeroHalf` | 59 | `ck_sum`, `ck_rnd_other`, `lz_rnd`, `lz_rnd_other`, 6 of colourpair | MX1 | **no item** (4b) |
| MX3 | step 3: M3, a declared highp value in a mediump shader | MP | 64 (only 9 compile alone: 55 also need F1..F2C) | `hp_param`, `hp_seq`, `hp_loop` | F1, F2C | **no item** (4b) |
| MX4 | step 4: M1, an fp32 expression reading a raw mediump lane or uniform | MP | 68 | `int_uniform`, `f2i_seq` | - | mixcol-lower-2 (todo) |
| MX5 | step 5: M2, width judged on live nodes only | MP | 34 | `f2i_rnd`, `f2i_dead` | - | **no item** (4b) |

### 2.7 Constant products (constprod design; 533 cases = AC 386 + FMA 139 + `AlgebraicForm` 8)

| Id | Design step | Text | Forecast cases (first refusal) | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| K0 | S0: probe that makes the sites measured | none | 0 | none | - | constprod-sites (running; the design's 7 "what this design does not know" is exactly its open site-measure, over the constprod **and fmaloc** references) |
| K1 | S1: negated literal first in a scalar product (`neg_products`, `Alu::Fmul`) | AC | 174 | `litfirst_vs`, `litfirst_array_vs` | constop merged (it is) | constprod-lower-1 (ready) |
| K2 | S2: product of two negated literals; literal times a product | AC | 124 | `neglit_pair_{vs,fs}`, `chainlit_{vs,fs}` | K1 | constprod-lower-2 (todo) |
| K3 | S3: constant times a product with a constant; mixed reassociation | AC | 64 | `constchain_{degrees,attrib,loop}_vs`, `constchain_fs`, `reassoc_mixed_vs` | K2 | **no item** (4b) |
| K4 | S4: constant calls (`acos asin atan atan2 reflect refract mod`) take the `alu_sized` route | AC + FMA | 48 (assumed 24 AC + 24 FMA); **the cases whose shader then compiles**: the 48 `constant_expressions` library cases | 7 refs (`atan` may stay ignored) | the value fold is the one `libm-fold-design` (running) designs (shared with CF-B and N1/N2) | constprod-lower-3 (todo, K4+K5 in one item) |
| K5 | S5: `acos/asin/atan/atan2` of a vertex value | FMA | 47 | `fma_trig_{acos,atan2}_vs`, `fma_random_trig_vs` | after A7 (shared `builtin_call.rs`: A7 fixes the chain order; A7 has **no item**) | constprod-lower-3 (todo) |
| K6 | S6: matrix product of attributes and constants | FMA | 41 | `fma_matmul_{const,dynamic,mat}_vs`, `fma_mulassign_vs` | K4 | **no item** (4b; `mali-fmaloc-lowering.md` step 2 and `mali-deqp-texmisc.md`'s cube-bias steps read the same arms - 4a) |
| K7 | S7: scalar `reflect/refract/distance/fract` of attributes | FMA | 19 | `fma_geom_{reflect,refract}_vs`, `fma_invariance_vs` | K5 | **no item** (4b) |
| K8 | S8: `-2.0 * a` for a vector/matrix, the factoring's sum | FMA, `AlgebraicForm` | 16 (assumed 8 + 8) | `litfirst_mat_{vs,fs}`, `alg_constmat_fs` (`mali-deqp-misc2.md` 4 step 5 pairs the 2 random `AlgebraicForm` cases with it) | K2 | **no item** (4b) |

The design's own forecast: the cases that **compile** after their step are K4's 48 and K5-K7's 107 (15 random);
K1-K3's cases (330 of 533, mostly random) only move to the next refusal.

### 2.8 Negzero (`mali-deqp-negzero.md` section 4; 137 cases; the item covers N1 and N2)

| Id | Step | Text | Forecast cases | Un-ignores | Needs | Item |
|---|---|---|---|---|---|---|
| N1 | `constglobal`: constant global initialisers fold in `glsl.rs` | NZ | 22 | `deqp_negzero_constglobal_reduced` first (the item's done_when names it) | K1 (same `glsl.rs` region, constprod 5); libm built-in fold (`libm-fold-design`, running) | negzero-lower (ready) |
| N2 | `mainbuiltin`: built-ins on constants inside `main` | NZ | 84 | the `mainbuiltin` refs | N1; CF-B (the fold helper `libm-fold-design` designs) | negzero-lower (ready) |
| N3 | `mainplain`: int/bool constant folding, copy propagation of a constant store | NZ | 31 | the `mainplain` refs | R1 | **no item** (the `negzero-lower` title - "fold global initialisers and built-ins on constants" - covers N1/N2 only; 4b) |

### 2.9 Loops (merged design `mali-loops-lowering.md` 4-5; 537 cases in eleven steps plus the decision step `A0`)

| Id | Step | Text | Forecast cases | Needs | Item |
|---|---|---|---|---|---|
| A0 | `loop_plan.rs`: one `Delete/Unroll/Partial/Keep` decision for both walks (no case moves on its own; its highp 40-pass constant decision needs a reference `loops3-ref` draws, not a "compiles" pin) | - | 0 | - | loops-lower-1 (ready; design order A0, S4, S3, S5, S6, S2-fs, S7) |
| LS3 | fs kept loop, plain body, uniform or dynamic bound (= S3) | LM | 128 (NotSupported) | R1 (int counters, `int(v_one + 0.5) * ui_n`) | loops-lower-1 (ready) |
| LS4 | fs loops Mesa deletes or unrolls (decision only, no new code) (= S4) | LM | 22 | LS3 (the design ships A0+S4+S3 first) | loops-lower-1 (ready) |
| LS1 | vs counted loops Mesa unrolls (break/continue first/last, nested, `return`) (= S1) | LV | 87 (27 Fail; 42 equal references that compile) | A0, the phi pairing (design 5) | loops-lower-2 (todo; the merged design assigns S1 to it) |
| LS2 | array subscripts Mesa unrolls and deletes (`indexing.*dynamic_loop*`) (= S2) | LM 50 + LV 44 | 94 | LS3 (fs part); S2-vs reuses S2-fs's `Partial` rule | loops-lower-1 (S2-fs, ready) / loops-lower-2 (S2-vs, todo) |
| LS5 | fs kept loop with `break`/`continue` (12 are `GuardMediump`) (= S5) | LM, `GuardMediump` | 28 | LS3 | loops-lower-1 (ready) |
| LS6 | fs nested or sequenced kept loops (= S6) | LM | 24 | LS3 | loops-lower-1 (ready) |
| LS7 | fs vector-subscript loops, `discard`/`return`/`struct` kept loops (= S7) | LM | 44 | LS3 | loops-lower-1 (ready) |
| LS8 | vs kept loop, plain body (float counters, `LOOP_CAP`) (= S8) | LV | 32 + 97 int ones that sit behind UT today (the note: "on top of S8-S10 when unitype lands") | V2; A0 and the mask forms from lower-1; the `vs_fn_after_seq`/`vs_fn_mixed` references of `loops3-ref` | loops-lower-2 (todo) |
| LS9 | vs nested/sequenced kept loops (= S9) | LV | 24 | LS8 | loops-lower-2 (todo) |
| LS10 | vs kept loop with `break`/`continue`/`if` (= S10) | LV | 36 | LS8 | loops-lower-2 (todo) |
| LS11 | vs vector-subscript loops (= S11) | LV | 18 | LS8 | loops-lower-2 (todo) |

The merged design assigns the two items: **loops-lower-1** = A0, S4, S3, S5, S6, S2-fs, S7
(296 cases); **loops-lower-2** = S1, S8, S9, S10, S11, S2-vs (241), and it "needs lower-1's
A0, the phi pairing and S5's mask forms, so it follows lower-1's S3 and S5" (design 6). The
`loops-lower-1` item title says "top step": one item, several one-commit steps. Three shapes
are outside both items (design 8, **no item** - 4b): the `IndexedLocal` follow-up of S2/S7/S11
(local arrays at a run-time index, 156 cases whose next refusal is unmeasured), the
thread-local scratch-array shape `fs_idx_tmp_vec4_cd` (4), and S11's second dead-position
loop if it appears. `loops-sites` (running) maps each loops/loops2 reference to its step;
`loops3-ref` (running) draws the A0 and S8 references.

### 2.10 FMA/LOCALS/texture (merged design `mali-fmaloc-lowering.md` 4; TexKind/TexVertex/FragCoordMediump: the ref note `mali-deqp-texmisc.md`, whose design item `texmisc-lower-design` is running) and texts with no lowering item

| Id | Step | Text | Forecast cases | Needs | Item |
|---|---|---|---|---|---|
| T1 | TEX_COORD cube sequence (`tc_cube_face` 86, `tc_cube_const`, `tc_cube_rnd_sub`) and the scalar-and-constant 2D coordinate (design steps 1, 4, 7) | TC | 104 (first refusal; partner shader compiles) | - (`fmaloc-sites` measuring; the design's step 4 wants the `uniform_api` recount before ranking) | fmaloc-lower-1 (ready; its title: "the top step of mali-fmaloc-lowering.md not covered by plan 367's lower-fma") |
| T2 | TEX_VERTEX projection 11, 2D bias 15, cube bias 1 (the ref note's split; `mali-deqp-texmisc.md` recounts TexVertex at 60 at the tip and puts projection/bias/cube into its steps 3-5, not in the fmaloc design) | `TexVertex` | 27 | - | **no item** (4b; the design is `texmisc-lower-design`, running) |
| (FMA) | the ref note's FMA rows (const fold 20, matrix 24, trig 17, reflect 2 = 63) | FMA | 63 | - | plan 367's `lower-fma` first (`fmaloc-lower-1` defers to it); the merged fmaloc design kept its own steps 2/3/5/6 for exactly these shapes, and the same fold is constprod K4/K5 = `constprod-lower-3` (todo): one route, 4a |
| CF1 | the rest of `ConstantFold` (`zero_operand` 98, `random_mixed` 60, `const_other` 23, `const_call_*` 23; `Fsin Fcos Flog2 Fexp2 Fpow` of constants); `mali-deqp-cfold2.md` 4 orders it A, C, D, B | CF | 204 (+ 75 of A: X1) | CF-B with the `libm-fold-design` helper (running) | CF-A 148: cfold-design (ready); CF-C 33, CF-D 11, CF-B 12: **no item** (4b) |
| CT1 | `ControlFlow` 73, `DiscardForm` 16; `mali-deqp-ctrlflow.md` 5 orders six one-session steps | `ControlFlow`, `DiscardForm` | 89 | steps 3-5 wait for intval's compares; step 2's `disc_uniform` part after R1 | step 1 `cf-dead` 45: ctrlflow-lower-1 (todo); steps 2-5 (12, 11, 9, 8): **no item** (4b); step 6 (4) belongs to loops-lower-1 per the note |
| DF1 | `Defect(Encode)` 6 (`attribute_location.bind_aliasing`), the library SIGSEGV 2 (`mali-deqp-defects.md`, done: root causes `encode` and `lanecycle`, references drawn) | `Defect` | 8 | the encode references need `gl_ref.py` `--bind` (`board-baseline-rows`, in review); the lowering is misc2 4 step 6 with `LinkedVertexNotLowered` 8 | encode 6: **no item** (4b); SIGSEGV 2: texmisc-design (ready) as the compiler fix, measure-crash-resume (running) for the measure's chunk |
| MISC | texts under 100: `TexKind` 42, `FsVaryingLoad` 43, `FragCoordMediump` 42, `VaryingDuplicate` 49, `ColourPair` (MX), `Invariant` 9, `LinkedVertexNotLowered` 8, `AlgebraicForm` 8 (K8), `AttributeNumbering` 8, `Rebalance` 12 (A8), `Spill` 2, `TooManyValues` 2, `FragmentTooLarge` 4, `Fp16Inexact` 3, `TexLanes` 1, `UniformIndexed` 10 | various | about 270 | `Fp16Inexact` stays with the constop item; TexKind/FragCoordMediump follow `mali-deqp-texmisc.md` 4 after `texmisc-lower-design` | **no item** (references: misc2-ref, texmisc-ref, varylink2-ref done; `misc2-sites` ready) |

## 3. Recommended serial order

Rules, in the order the goal gives them: (1) integer and boolean first; (2) then `gl_FragColor` lane
sources; (3) then the rest by cases per session; (4) never before a prerequisite; (5) two steps that edit
the same function go in the order the designs name. A slot is one agent session (design sizes: "one
session" each; `A1a`+`A1b` and `A4a`+`A4b` are the designs' own two-session steps; the merged loop
design groups `A0+S4+S3` as one item's first commits). The `R1`, `LS*` and `T*` designs are now merged
(`mali-intval-rest-lowering.md`, `mali-loops-lowering.md`, `mali-fmaloc-lowering.md`), so their slots are
firm; the `CF1` and `CT1` step splits are the cfold2 and ctrlflow notes' own (cfold2 4, ctrlflow 5). Every
lowering slot edits `src/shaderc/online/mali/**`, and at the time of writing plan 367's `lower-fma` item
holds that directory, which is why plan #387 keeps most lowering items `todo`; the measure items
(`*-sites`, `remeasure-tip`, `measure-crash-resume`) and the reference items (`intval4-ref`,
`loops3-ref`, `audit-ref`, `mali-ref-struct`, `unif2-struct-redraw`) do not wait for it.
**When the slot's item is not ready, take the next ready one** (`irindex-fix`, `intval-vs16`,
`arith-lower-1`, `constprod-lower-1`, `loops-lower-1`, `unif2-lower-1`, `mixcol-lower-1`, `negzero-lower`,
`cfold-design`, `ctrlflow-design`, `texmisc-design` are ready today).

| Q | Step | Item | First-refusal cases | Why here |
|--:|---|---|--:|---|
| 1 | IR1 | irindex-fix | 187 | a defect on bool/int shapes; the best cases per session; touches `mod.rs` only |
| 2 | V2 | intval-vs16 (vs16-2) | 445 (UT 346, UP 99) | the gate: loops, unif2 vertex halves and A6 need it; one short session |
| 3 | V1 | intval-vs16 (vs16-1) | 8+ | first byte-equal win, proves M1; same item as Q2 |
| 4 | V2b | intval-vs16 (vs16-2 session) | 179 | `vs_reduce` width two; design 10 says "with vs16-2" (item title widening: 4a) |
| 5 | R1 (1-3 sessions) | intval-rest (step 1; **no item** for steps 2-4) | 271 (+146) | the fragment integer/boolean text; int counters for loops |
| 6 | F1 | fclane-lower-1 | 406 | largest single lane mechanism, no prerequisite |
| 7 | F2D | fclane-lower-2 | 138 | after F1 |
| 8 | F2B | fclane-lower-2 | 36 | after F1 (may share Q7) |
| 9 | A1a | arith-lower-1 | 179 | F2C needs the mask lowerings |
| 10 | A1b | arith-lower-1 | 187 | A2 needs `transc32` |
| 11 | F2C | fclane-lower-3 | 139 checkable (94 more; their struct references are being unblocked by `mali-ref-struct` and `unif2-struct-redraw`) | after R1, A1a, A1b |
| 12 | F2E | fclane-lower-3 | 8 | after R1, F1 (may share Q11) |
| 13 | K1 | constprod-lower-1 | 174 | cheap `glsl.rs` rule; must precede N1 |
| 14 | A4a | arith-lower-4a | about 110 | widest risk, so early (before the corpus pins grow) |
| 15 | A4b | arith-lower-4b | about 106 | |
| 16 | A2 | arith-lower-2 | 189 | after A1b |
| 17 | U2 + U3 | unif2-lower-1 (after the 4a retitle) | 226 | needs V2, R1, F1 |
| 18 | U5 | unif2-lower-2 | 191 | needs U1, U3 |
| 19 | A3 | arith-lower-3 | 141 | |
| 20 | K2 | constprod-lower-2 | 124 | `glsl.rs`, after K1 |
| 21 | LS3 + LS4 (+ A0) | loops-lower-1 | 150 (128 NS) | needs R1 (counters); the design ships A0+S4+S3 first |
| 22 | LS1 | loops-lower-2 | 87 (27 Fail) | Fail cases; the merged design puts S1 in lower-2, after lower-1's A0/S3/S5 |
| 23 | LS2 | loops-lower-1 (fs) / loops-lower-2 (vs) | 94 | after LS3; one `Partial` rule serves both halves |
| 24 | V3 (+V4) | intval-vs16-3 | about 78 | needs the vs16 section-7 references (being drawn by `posvary-lower`, in review) |
| 25 | CF1 | cfold-design (CF-A; **no item** for CF-C/D/B) | 204 (+75 A) | N1/N2 need the libm fold (`libm-fold-design`); cfold2 4 gives 192 of 204 out of the line |
| 26-28 | N1, N2, N3 | negzero-lower (N1, N2; **no item** for N3) | 22, 84, 31 | after K1, CF1, R1 |
| 29 | MX4 | mixcol-lower-2 | 68 | takes MP under 100 |
| 30 | MX3 | **no item** | 64 | 55 need F1..F2C |
| 31 | MX2 | **no item** | 59 | |
| 32 | MX1 | mixcol-lower-1 | 18 | rebases onto F1 (shared `vectorise`) |
| 33 | MX5 | **no item** | 34 | |
| 34 | T1 | fmaloc-lower-1 | 104 | the design's ranked step 1; the FMA half goes with plan 367's `lower-fma` and K4/K5 (4a) |
| 35 | A5 | arith-lower-5 | 96 | |
| 36 | A6 | arith-lower-6 | 73 | after V2, V3 |
| 37 | K3 | **no item** | 64 | |
| 38 | K4 | constprod-lower-3 | 48 | |
| 39 | A7 | **no item** | 48 | after A1a, A3, A4; fixes the chain order K5 reuses |
| 40 | K5 | constprod-lower-3 | 47 | |
| 41 | K6 | **no item** | 41 | after K4 |
| 42 | K7 | **no item** | 19 | |
| 43 | K8 | **no item** | 16 | |
| 44 | A8 | **no item** | 12 | |
| 45-51 | LS8, LS10, LS5, LS7, LS6, LS9, LS11 | loops-lower-2, loops-lower-2, loops-lower-1, loops-lower-1, loops-lower-1, loops-lower-2, loops-lower-2 | 129 (32 + 97), 36, 28, 44, 24, 24, 18 | after R1, V2 |
| 52-54 | U6, U7+U8 | **no item** | 67, 8 | |
| 55 | T2 | **no item** (design: `texmisc-lower-design`) | 27 | |
| 56-60 | P1..P5 | **no item** (the `posvary-lower` id was repurposed; 4b) | 4, 6, 16, 15, 1 | 42 cases in five sessions: last of the families |
| 61+ | CT1, DF1, MISC | ctrlflow-lower-1 (CT1 step 1 only); **no item** for CT1 2-5, DF1 encode, MISC | 89, 8, about 270 | ctrlflow 5 orders the CT1 steps; the SIGSEGV half of DF1 is texmisc-design |

Counting the sessions with 1 per row (R1 as 2, ranges as written), the order is about 66 sessions.
Deliberate departures from "by count": A4 goes before A2 and A3 because it has the widest risk
(the pinned glmark2 corpus), not the most cases, so the later steps rebase onto it; K1 goes at Q13 because
N1 needs it; MX1 (18) is late because it rebases onto F1. Posvary has no item today (its old item id
was repurposed, 2.4; re-raise it from 4b) and its yield per session is the lowest of the families:
take it whenever no earlier slot is ready.

## 4. Double claims, missing items, forecast

### 4a. Steps claimed by two designs or two items, and the owner to keep

| Step | Claimed by | Keep | Reason |
|---|---|---|---|
| vs mediump `==`/`!=`, `any`/`all`, `bany` (86 cases; arith 6) | `mali-intval-vs16-lowering.md` M3 and `mali-arith-lowering.md` step 6 | **intval-vs16 / intval-vs16-3** | arith section 10 and vs16 section 10 say the same cases seen from two sides; arith step 6 shrinks from 159 to 73 |
| 179 `uniform_api.bool_compare` vs (width-two bool reduction) | vs16 section 10 ("schedule with vs16-2"), arith X2, intval-rest | **intval-vs16** (as V2b: design 10 makes the vs16-2 session add the arm; widen the item title to name it) | the vertex `vs_reduce` arm; it is not fragment |
| `fs_int_uniform` 52 / `fs_bool_uniform` 33 (families' FU: 76) | unif2 step 3 (M1) and intval-rest | **unif2** for the uniform read/layout (U3); intval-rest for the compare/convert | unif2 section 4 assumes intval-rest's compare exists |
| unif2 step 1 (`gl_ref.py` array/struct values; same files) | `fclane2-struct` (done: the `gl_ref.py` member/array work), `unif2-struct-redraw` (running: the redraw) and `unif2-lower-1` (titled "step 1") | **fclane2-struct + unif2-struct-redraw** for the step; **retitle unif2-lower-1 to U2+U3** (the bool word and the arrays) | the tool work landed with `fclane2-struct` and the redraw is `unif2-struct-redraw`'s scope; else `unif2-lower-1` has nothing of its own to change |
| unif2 M2 (197 `fs_mat_uniform`, `vs_mediump_struct`, `vs_mediump_array`) | unif2 step 9 and fclane | **fclane-lower-1/2** | unif2 step 9 is "check only" |
| mixcol M4 steps 1-2 (77) and fclane step 1 (same `vectorise`/`lane_tree` emission) | mixcol-lower-1 and fclane-lower-1 | both, **fclane-lower-1 first** | whichever lands second rebases; the first's words are a subset |
| mixcol `hp_loop` (3) | mixcol step 3 and loops | **loops** | mixcol says "count them once, under whichever lands the highp loop counter" |
| ref note `mali-deqp-fmaloc.md` FMA rows (63) | `mali-fmaloc-lowering.md` (merged; its ranked steps 2, 3, 5, 6 are these 63) and constprod S4-S7 (K4/K5 = `constprod-lower-3`; K6/K7 no item) | **constprod** (families' FMA text is 139, all in K4-K8); plan 367's `lower-fma` runs first and `fmaloc-lower-1` takes only the top remaining step | fmaloc 5: "Do not write a second fold: route the `ffma` through `vs.alu`" |
| constprod S4 route (48) and `ConstantFold` | constprod S4 and the cfold items | **constprod S4** (route); cfold owns the value (`Fsin Fcos Flog2 Fexp2 Fpow`) | constprod section 3 splits by the text a case reaches first |
| built-in folds in `glsl.rs` (negzero N1/N2 `tan exp log sin cos ...`, CF-B `log2/log/pow`, constprod S4) | negzero-lower, the cfold items and constprod S4 | **one libm-fold helper, designed by `libm-fold-design` (running)**; it folds in `glsl.rs` before the expansion, and CF-B, N1, N2 and S4 all call it | Mesa folds with the host libm; two implementations would differ in bits |
| `glsl.rs` `neg_products` / `plus_zero` | constprod S1 and negzero-lower | K1 first, then N1 | constprod section 5 |
| `builtin_call.rs` chains | arith step 7 (fs) and constprod S5/S7 (vs) | different walks, **A7 first (it has no item - 4b), K5 (`constprod-lower-3`) and K7 (no item) after** | whoever lands first fixes the `ffma` order |
| `vs_reduce` arms | vs16 M3 and arith 6 and unif2 step 6 | V3 writes them as arms before `_ => Err(Arithmetic)`; A6 and U6 rebase | vs16 section 10 |
| `IrIndex` 187 | irindex-fix and intval-rest (families 1a "to triage with intval-rest") | **irindex-fix** | a defect, not a lowering |
| posvary M2's 16 cases (`367:FMA` in the same vertex shader) | posvary P2 and constprod K5-K7 | P2 (no item today) for the lane, K for the FMA | the 6 cases are P2's; the 16 follow K |
| loops `S2` 94 (`indexing.*dynamic_loop*`) | loops-lower-1 (fragment, 50) and loops-lower-2 (vertex, 44) | decided by `mali-loops-lowering.md` 4-5: S2-fs in lower-1, S2-vs in lower-2, reusing the `Partial { n }` rule | the design is merged; the claim is split, not open |
| audit causes D1 (`b2i32` of a 16-bit mask widens the wrong lane, est. 13) and F1 (a compare of two varying lanes at fp16 where Mesa uses fp32, est. 228) | `ctrlflow-design` (the fix item, ready), `audit-ref` (running: the `deqp_audit_*` references), and the mask/compare lowerings that pass the same arms (R1 steps 1-2, F2C, A3's float `!=`) | **ctrlflow-design + audit-ref**: one fix commit pinned by the audit references | `mali-deqp-compiled-audit.md` 4.1/4.3; fixing the lane selection before the mask lowerings land keeps one byte-equal story per shape |

### 4b. Steps with no item (item titles, one-line scope)

What `lower-schedule` listed here as missing has since gained items: `arith-lower-2/3/4a/4b/5/6`
(A2-A6), `fclane-lower-3` (F2C+F2E), `unif2-lower-1` (retitle to U2+U3) and `unif2-lower-2` (U5),
`mixcol-lower-1/2` (MX1, MX4), `constprod-lower-1/2/3` (K1, K2, K4+K5), `cfold-design` (CF-A),
`ctrlflow-lower-1` (CT1 step 1), `fmaloc-lower-1` (T1), `loops-lower-1/2` (the merged design split
all eleven loop steps between them), `irindex-fix`, `negzero-lower` (N1+N2), `intval-vs16` and
`intval-vs16-3` (V1-V4, V2b in the vs16-2 session); plus the reference/design items `intval4-ref`,
`mali-ref-struct`, `unif2-struct-redraw`, `libm-fold-design`, `loops3-ref`, `audit-ref`,
`texmisc-lower-design`, the `*-sites` family, `remeasure-tip` and `measure-crash-resume`. What is
left without an item:

1. **arith-lower-7**: fs composites `acos asin atan atan2 faceforward refract` (A7, 48), and **arith-lower-8**: rebalance chains (A8, 12; `mali-deqp-misc2.md` 4 step 4 gives it references).
2. **intval-rest-2..4**: the rest of intval-rest - M2 `iand`/`ior` of masks and the constant-first `fmin`/`fmax` rule (about 40 nominal; F2C and step 3 read its masks), M3 fragment int/bool uniform arrays and compare words (226 nominal; waits on the U1 redraw, U2 and F2C, and shares its array layout work with U3), M4 int selects (12-27; the design waits on arith's `Bcsel` arm - its step 5). The `intval-rest` item owns step 1 only.
3. **posvary-lower-1..5** (re-raise; the old `posvary-lower` id now draws the vs16 section-7 references): P1..P5 (42 cases HOST-only in five sessions).
4. **unif2-lower-3**: U6 vs bvec/bool compare chain (67), U7 `fs_other` uniform-word pair (7), U8 mat3 array element (1).
5. **mixcol-lower-3..5**: MX2 random pairs (59), MX3 declared highp (64), MX5 live-node width (34).
6. **constprod-lower-4..7**: K3 (64), K6 (41; its arms are shared with `mali-fmaloc-lowering.md` step 2 - 4a), K7 (19), K8 (16; misc2 pairs the 2 random `AlgebraicForm` cases with it).
7. **negzero N3** (a `negzero-lower` second commit or **negzero-lower-2**): `mainplain` int/bool constant folding and copy propagation (31; needs intval-rest steps 1-2).
8. **cfold-lower-2..4**: CF-C an infinity the next op absorbs (33), CF-D a mediump `rcp` of a constant (11), CF-B `log2`/`log`/`pow` of constants (12) through the `libm-fold-design` helper. (X1's 75 A-text constant folds: the CF-A/C/D routes move 192 of CF's 204 under the line on their own, cfold2 4.)
9. **ctrlflow-lower-2..5**: the ctrlflow note's steps 2-5 - `disc-forms` (12), `fs-select32` (11), `vs-nested-select` (9), `fs-mask-logic` (8); its step 6 belongs to `loops-lower-1`. Step 1 is `ctrlflow-lower-1`; the audit D1/F1 fix is `ctrlflow-design` + `audit-ref`.
10. **texmisc-lower-1..6** (= T2 plus the TexKind/FragCoordMediump half of MISC): `mali-deqp-texmisc.md` 4's six steps (TexVertex harness 60, fp16 int round trip 32, TexKind projection 14, bias 17, cube 11, FragCoordMediump rest 10 - its own tip counts). The design is `texmisc-lower-design` (running); step 1 waits on `intval-vs16` and `arith-lower-1`; the fmaloc cube sequence (T1) feeds steps 3 and 5.
11. **loops, the shapes outside loops-lower-1/2** (`mali-loops-lowering.md` 8): the `IndexedLocal` follow-up of S2/S7/S11 (156 cases: local arrays at a run-time index, `mali-indexed-locals.md` territory - the loop text leaves but those cases still do not compile, next refusal unmeasured), the thread-local scratch-array shape `fs_idx_tmp_vec4_cd` (4), and a second dead-position loop if S11 finds one. (`LS1` and `LS2` themselves now have items: the merged design assigned S1/S2-vs to `loops-lower-2` and S2-fs to `loops-lower-1`.)
12. **defects-fix + misc-lower** (= the DF1 encode half and the rest of MISC): `mali-deqp-misc2.md` 4's ownerless steps - `AttributeNumbering` (8), Invariant A `posonly` and B `cse` (9 + 3; they wait on unif2's `u_color`), `LinkedVertexNotLowered` 8 together with the 6 `Defect(Encode)` cases (the `gl_ref.py` `--bind` references are `board-baseline-rows`, in review), `Spill` 2, and `FragmentTooLarge` 4 + `TooManyValues` 2 + `TexLanes` 1 last; plus `FsVaryingLoad` 43 and `VaryingDuplicate` 49 (the varylink2 references). `Fp16Inexact` stays with the constop item; the SIGSEGV fix is `texmisc-design`.

U4 (the host forecast after U3) is not a lowering and needs no item of its own: the design's
step-3 session performs it, or a `remeasure-tip`/board rerun covers it.

### 4c. Per-text forecast against the 100-case line (criterion c2)

Method: baseline = families 18.2; each step removes its own cases from the text it is counted
under, **no inflow** from cases that arrive from other texts. Inflow is real (a gate lifts cases
into the next text): it is added only where a design quantifies it (LV +97 after V2). So these
are the **earliest** slots a text can fall under 100, and the board rerun decides. Steps with an
assumed split say so below the table.

Sixteen texts are at or above 100 now; UP (99), ControlFlow (73) and the rest are already under.

| Text | Now | Trajectory (Q = slot of section 3) | First under 100 |
|---|--:|---|---|
| IR | 187 | Q1 0 | **Q1** |
| IV | 271 | Q5 0 (R1; design merged, item covers step 1 - 4b) | **Q5** |
| UT | 462 | Q2 116; Q18 (U5) 0 | **Q18** (116 after Q2 is the vs struct shapes) |
| UP | 99 | Q2 0 | already under; 0 at Q2 |
| C | 821 | Q6 415; Q7 277; Q8 241; Q11 102; Q12 94 | **Q12** (94 left = the structType shapes: `fclane2-struct` landed the `gl_ref.py` side; `mali-ref-struct` and `unif2-struct-redraw` must make the struct references byte-comparable, or C stays at 94, 6 under the line) |
| FU | 280 | Q6 201 (fs_mat 79 lifted by the lane, unif2's reading); Q17 125; Q18 50; Q52-54 43 | **Q18** (if `fs_mat_uniform` does not leave with the lane, FU stays at 129 and has no step: missing item) |
| UA | 193 | Q17 56 (137 of `bool_array`+`int_array`); Q18 22 (`array_in_struct` 34 assumed); U8 −1 | **Q17** |
| AC | 386 | Q13 212; Q20 88; Q37 24; Q38 0 | **Q20** |
| FO | 152 | Q14-15 0 (A4 assumed to take all) | **Q15**; Q14 alone only if A4a takes 53 or more |
| A | 1463 | Q3 1455; Q4 1276; Q5 1130; Q9 951; Q10 764; Q14-15 700; Q16 511; Q19 370; Q24 292; Q25 217; Q35 121; Q36 48; Q39 0 | **Q36** (the last of the large texts: A5 and A6 are needed) |
| FMA | 139 | Q38 115; Q40 68; Q41 27; Q42 8; Q43 0 | **Q40** |
| NZ | 137 | Q26 115; Q27 31; Q28 0 | **Q27** |
| LM | 281 | Q21 131; Q23 81; Q45-51 (LS5-7) 0 | **Q23** |
| LV | 241 | Q2 338 (+97 hidden int loops); Q22 251; Q23 207; Q45 (LS8, 32 + 97) 78; Q46 42; Q49-51 0 | **Q45** |
| CF | 204 | Q25 0 (needs CF-C/D/B too - 4b) | **Q25** (cfold2 4: CF-A 148 is `cfold-design`; A+C+D take 192 of 204 under the line without the 4b items) |
| TC | 182 | Q34 78 (T1's 104; the 78 other cases are not in fmaloc's count: assumption) | **Q34** |
| MP | 166 | Q29 98; Q30 34; Q33 0 | **Q29** |

Assumptions behind the table: step 4's 216 = FO 152 + A 64; constprod S4 = 24 AC + 24 FMA and S8 = 8 FMA +
8 `AlgebraicForm`; V2 leaves `vs_struct_uniform` 116 in UT; V2b (179) and R1's isok 146 come out of A; the whole
arith step 6 is 86 (V1 8 + V3 78) + 73. The LS counts are confirmed by `mali-loops-lowering.md` 6: LM 281 + `GuardMediump`
12 + `LoopForm` 3 = 296 = LS3 + LS4 + LS2 (fs 50) + LS5 + LS6 + LS7.

**c2 (every text under 100) is reached at Q45** (LS8, the last text over the line), after about 50 sessions,
provided inflow does not push another text over (`ControlFlow` 73, `ColourPair` 61, `TexKind` 42 and `FsVaryingLoad`
43 are the ones to watch: the gates V2, R1 and F1 send cases into them). The first board rerun
(`board-rerun-1`) should come after Q12 (intval and all of fclane: C 94, IV 0, IR 0, UT 116): by
then IR, IV and C are under the line (UP and the UT gate too) and the table is re-ranked from
measured counts; a second rerun after Q36 (A) and one after Q45 close c2.

## 5. Post-train families: unifmp, vsunif, vsuarr, opform, mixprec2, nonfin (plan #387, item schedule-refresh-2)

**Status: planning note, no code.** Six design items merged after section 3 was written, each with
its own note and references. This section adds their steps to the schedule. It follows the same
rules as sections 2-4 (forecast = the design's own upper bound of cases that leave the text, not
passes; every step edits `src/shaderc/online/mali/**`, so every step waits for the running train 2,
`arith-lower-2`) and does not change sections 1-4: where section 5 corrects them, 5.7 says so.

### 5.1 Sources, tips and the measure

| Family | Note | Note's tip sha (last commit that changed it) | Measured at | G310 lines of its text (Verdin iMX95 run of 2026-11-25, build `e63ab28e`; the plan calls it main `a3d8d2de`) |
|---|---|---|---|---|
| unifmp (`FsUniform`) | `mali-unifmp-lowering.md` | `4a1d2cb5611999e8769eb2116d2fbfd3dd887d04` | `8133663c` | 472 (452 cases by host site; 284 first refusals) |
| vsunif (`UniformType`, vertex) | `mali-vsunif-lowering.md` | `7c30276cc531c2d1ec34beaa22e6b35b067b0847` | `8133663c`, `224cc3f7` | 389 (298 Fail, 91 NS) |
| vsuarr (`UniformArray`, vertex) | `mali-vsuarr-lowering.md` | `6e2c43205f7f2227013cf2b6572a4f762a241c01` | `8133663c` | 193 |
| opform (`FsOperandForm`) | `mali-opform-lowering.md` | `417cea2eae2aff492cb1ff8c842604792c764b55` | `8133663ca5da` | 190 (181 first refusals) |
| mixprec2 (`MixedPrecision` residue) | `mali-mixprec2-lowering.md` | `61eb01b4633b795b6ccf496ed474b5d6cf0b1600` | `8133663c` | 175 (65 left by earlier pins) |
| nonfin (`ConstantFold`, vertex) | `mali-nonfin-lowering.md` | `74bc5874b9fba8ff0e296087bf63495a9a33e0f6` | `8133663ca5da`, `224cc3f77f4a` | 196 (199 programs) |

The iMX95 run is the owner's measure for the ranking; every forecast below is HOST-ONLY (compile and
link outcomes with `tools/mali/deqp-host-measure.sh`, tips as listed), never a board result. G310 = G610
words (`mali-g310-vs-g610.md`), so every byte-compare is against the G610 drm-shim reference and
serves both boards. Two texts were already emptied by the train and need only a board rerun to
disappear from the table: **vsunif's 389 lines** (`5e1feec9`, vs16-2) and **nonfin's 196 lines**
(`e24a0d1d`, cfold step A; 0 first-refusal cases at `224cc3f7`). Their residues are 56 + 23 (vsunif)
and 22 (nonfin NF3).

Step ids avoid the ones above: the unifmp note's `U1..U8` are **FM1..FM8** here (unif2's `U1..U9` stay
unif2's), the vsunif note's `V1..V5` are **VT1..VT5** (intval-vs16's `V1..V4` stay), the vsuarr note's
`VA1..VA3` keep their ids, opform's `O1..O8`, mixprec2's `M2-1..M2-4c` and nonfin's `NF0..NF3` too.
Owners are **placeholders** (`NEW: <name>`): the planner turns them into plan items. A step edits
`nir_fs.rs` (fragment walk), `nir.rs` (vertex walk) or both; the column "Files" says which.

### 5.2 Every step

"Byte-compare" is the pinned reference(s) the step must turn byte-equal with Mesa 26.2.1: in the
family's test (`tests/mali_deqp_<group>/mali_deqp_<family>.rs`) add it to `LOWERED` (vsuarr: `MATCHED`)
and drop its `#[ignore]` in the same commit as the lowering. Regenerate any pinned file the change
moves in the same commit.

#### unifmp (feature set of `tests/mali_deqp_e/mali_deqp_unifmp.rs`: `--no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table`)

| Id | Step (note's id, site) | Forecast first-refusal cases (+ behind a vertex refusal) | dEQP groups | Needs | Files | Owner | Byte-compare (test: `mali_deqp_unifmp`, `mali_deqp_fsunif*`, `mali_deqp_unif2*`) |
|---|---|--:|---|---|---|---|---|
| FM1 | U1, `select.rs:628`: `UboLayout::fs16` rows for int/bool arrays, matrix arrays and struct members. **The same change as unif2 U3's fragment half and U5's `fs_struct_uniform` leaf rows (5.5)** | 141 (+137: 96 vertex uniform array = VA family, 41 vertex arithmetic = `arith-lower-2`) | `uniform_api.value` 224 (in all), `info_query` 32, `random` 22 | unif2 U2 (done as `unif2-lower-1`), intval-rest compares (train 1, landed) | `select.rs`, `nir_fs.rs` reads | NEW: `unifmp-lower-1` (with unif2 U3) | `deqp_fsunif_{arr_bvec4,arr_ivec4,arr_mat4,struct_int_ivec4}`, `deqp_fsunif2_*`, `deqp_fsunif3_*`, `deqp_unif2_fs_{bool,int,struct}_uniform` |
| FM2 | U2, `nir_fs.rs:10805`: one fp16 uniform half beside another lane (`MKVEC.v2i16 lane.h0, uN.wM.hX`, ATEST on a uniform half) | 72 (+31) | `shaders.random` 60, `shaders.invariance` 36, `fragment_ops.interaction` 7 | - (independent of FM1) | `nir_fs.rs` (`lane_tree`) | NEW: `unifmp-lower-2` | `deqp_unifmp_{interaction_16,inv_mediump_cse2,rsg_expr10}`, `deqp_intval3_rsg_swizzle12_fs`, `deqp_misc2_invariant_cse` |
| FM3 | U3, `nir_fs.rs:10792`: two fp16 halves that are not an aligned pair; `.h00`/`.h11` operands; `bi_opt_reorder_push` slot order. **Absorbs unif2 U7 (`fs_other`, 7)** | 53 (+0) | `shaders.matrix` 28, `uniform_api.value` 16, `shaders.random` 7, `info_query` 2 | FM2 (same `lane_tree` leaf) | `nir_fs.rs` | NEW: `unifmp-lower-2` | `deqp_unifmp_{mat4_sub_mat4,vec4_mat4_mul,rsg_sconv12}`, `deqp_fsunif_{mat4_add_float,mat2_mul_mat2}`, `deqp_uniarray_api_float`, `deqp_unif2_fs_other` |
| FM4 | U4, `nir_fs.rs:10318`: two non-consecutive fp32 uniform words; highp `mat3` fp32 FMA chain | 8 | `shaders.matrix` 4, `shaders.struct` 4 | FM3 | `nir_fs.rs` | NEW: `unifmp-lower-3` | `deqp_unifmp_{highp_mat3_mul,highp_vec3_mat3,struct_array,struct_nested}` |
| FM5 | U5, `mod.rs:1687`: `bool_colour` route with struct-member words read apart | 6 | `shaders.linkage.uniform_struct_*` | FM4 (the narrowing), unif2 U5 for the struct leaf rows | `mod.rs`, `nir_fs.rs` | NEW: `unifmp-lower-3` | `deqp_boolpix_lk_uniform_struct_{vec4,fragment_only_vec4}`, `deqp_audit_o_linkage_uniform_struct_vec4` |
| FM6 | U6, `nir_fs.rs:10335`: fp32 word beside a non-fp32 lane inside an fp16 operand | 2 | `shaders.struct.uniform.sampler{,_array}_fragment` | FM4 | `nir_fs.rs` | NEW: `unifmp-lower-3` | `deqp_unifmp_struct_sampler` |
| FM7 | U7, `nir_fs.rs:10360`: one int uniform's float in both lanes | 1 | `fragment_ops.interaction.basic_shader.88` | FM4 | `nir_fs.rs` | NEW: `unifmp-lower-3` | `deqp_unifmp_interaction_88` |
| FM8 | U8, `mod.rs:1606`: more than 64 uniforms | (1, **not lowered**: Mesa cannot draw `uniform_api.random.23`) | `uniform_api.random` | - | - | none | none; stays refused |

FM1-FM3 take 266 of the 284 first-refusal cases. The note says lowering FM2-FM5 also moves earlier pins
(`deqp_fsunif*`, `deqp_unif2_fs_*`, `deqp_uniarray_api_float`, `deqp_misc2_invariant_cse`,
`deqp_intval3_rsg_swizzle12_fs`, `deqp_boolpix_lk_*`, `deqp_audit_o_linkage_*`): the step's commit moves
them in their own test files too. About 10 cases (highp matrices, `shaders.struct.uniform.{basic,array_member}`,
`state_query.shader.program_active_uniform_types`) should already have left the text after train 1; **re-probe the
sites after train 2 lands** (the note's recipe: tag every `Err(MaliError::FsUniform)` with `file!():line!()`).

#### opform (`tests/mali_deqp_nir/mali_deqp_opform.rs`, same feature set; 12 references)

O1-O3 are arith step 4 (A4a/A4b of 2.3) in the opform note's terms. **A4b has no owner** (the id
`arith-lower-4b` was reused for another prototype): O1-O3 take over A4a's unlanded part and A4b together.
Whatever train 2 lands of A4a is the base. O4-O8 are new.

| Id | Step (forms) | Forecast first-refusal cases | dEQP groups | Needs | Files | Owner | Byte-compare |
|---|---|--:|---|---|---|---|---|
| O1 | MA, MB, SA, NS, AB, NF, X2: Mesa's per-read narrowing of lanes, pair graph from it, neg/abs as modifiers (the productions gate `nir_fs.rs:12009`) | 93 (+4 not first) | `operator.binary_operator` 28, `unary_operator` 14, `common_functions.mix` 4 + `abs` 2, `exp2` 4, `geometric` 3, `random.basic_expression` 21 and 14 more | train 2 (A4a) | `nir_fs.rs` | NEW: `opform-lower-1` (= A4a continuation + A4b) | arith `op_binary_*`, `op_unary_*`, `op_common_abs/mix`, `op_geometric_*`, `op_exponential_exp2_fs_*` in `tests/mali_deqp_a/mali_deqp_arith.rs` |
| O2 | OB: an operation second in a sum | 33 (+3) | `matrix.add` 6, `sub` 6, `mul` 3, `random` 17, `interaction` 1 | O1 (same mechanism: land together or in this order) | `nir_fs.rs` | NEW: `opform-lower-1` | `matadd_uniform`, `matsub_uniform`, arith `matrix_storeout_fs_mediump` |
| O3 | HO, HS: swapped pairs in the conversion's operand order or `.h10` | 8 (+1) | `return.*_never` 3, `binary_operator.mul` 2, `linkage` 1, `interaction` 1, `random` 1 | O1 | `nir_fs.rs` | NEW: `opform-lower-1` | `ret_never`, `mul_float_vec4`, arith `other_storeoutput_fs_none` |
| O4 | MM: `Fmax \| Fmin` with lane bounds (`:10649`, vec3 `min/max/clamp` of non-constant bounds) | 12 | `common_functions.min` 4, `max` 4, `clamp` 4 | - (an arm of its own; after A4a's scalar forms) | `nir_fs.rs` | NEW: `opform-lower-2` | `min_vec3`, `clamp_vec3_float` |
| O5 | BM: `b2f` of an `iand`/`Icmp` mask in `lane_tree` (`:11494`) | 8 | `conversions.vector_combine` 5, `matrix_combine` 3 | - | `nir_fs.rs` | NEW: `opform-lower-2` | `conv_vec3`, arith `other_storeoutput_fs_mediump` |
| O6 | NM: `Neg@AddA` | 4 | `matrix.negation` 4 | O1 | `nir_fs.rs` | NEW: `opform-lower-2` | `matneg_mat3` |
| O7 | IF: `cmp_node` with a computed operand, `CSEL` on fp32 words (`:11124`) | 4 | `return.*_dynamic` 3, `interaction` 1 | - | `nir_fs.rs` | NEW: `opform-lower-2` | `ret_dynamic` |
| O8 | SO, CN, SC: a uniform half splat as output, a constant/lane pair under a negation, a splat as an FMA addend | 7 (+1) | `random` 5, `matrix.mul` 2 | O1 | `nir_fs.rs` | NEW: `opform-lower-2` | `rnd_splat18`, `rnd_constneg85`, `matmul_const` |

Total 169 first-refusal cases (97 of the gate's 141 then compile, words uncompared). O1-O3 move 134;
after them the next text is `FsVaryingLoad` for 22 cases (`mali-deqp-varyload.md`'s family; a MISC row
of 4b with no item, now worth an item: 5.5). When a step lifts a reference, also add it to
`the_fragment_productions_are_the_references` in `src/shaderc/online/mali/tests.rs`. Risks (the arith
step 4 list): `tests/mali_fs_arith.rs`, `mali_fragment_random.rs`, `mali_glmark2_corpus.rs`,
`mali_deqp_mixprec.rs`, `mali_fs_operand.rs`. `tests/mali_deqp_nir/mali_deqp_opform.rs` is **not yet in a
`tools/check.sh` row** (`irindex-fix`, in review, owns that).

#### vsuarr (`tests/mali_deqp_e/mali_deqp_vsuarr.rs`, plus `mali_deqp_vsuniarr.rs`, `mali_deqp_vsuniarr2.rs`)

| Id | Step | Forecast cases leaving the text (pass = `_vertex` cases) | dEQP groups | Needs | Files | Owner | Byte-compare |
|---|---|--:|---|---|---|---|---|
| (U3) | unif2's int/bool/ivec/bvec array element rule, assigned compares (vertex half of FM1) | 106 (51) | `uniform_api.value.assigned.*` / `info_query.*` `basic_array`, `multiple_basic_array` (bool, bvec4, int, ivec4), `random.66,67,76,77` | unif2 U2 (done) | `nir.rs`, `select.rs` | NEW: `unifmp-lower-1` (same commit as FM1, 5.5) | `deqp_unif2_arr_{bool,int}_array`, `deqp_vsuniarr_{bvec4,ivec4,multi}`, `deqp_vsuniarr2_{ivec3,bvec3}_part` |
| VA1 | zero-compare reduction in `nir::vs_reduce` (`nir.rs:4417`): an `iand` chain of `ieq(x,0)`/`inot(b)`/`flt(fabs(x),c)` built as Mesa's one `umax`/`ior`/`fmax` tree in Mesa's reassociated order (check `init_bvec4`, `init_ivec4` first) | 24 (12) (+12 through VA2/VA3) | `uniform_api.value.initial.*.{basic_array.*,multiple_basic_array}` | (U3) | `nir.rs` | NEW: `vsuarr-lower-1` | `init_bool`, `init_int`, `init_bvec4`, `init_ivec4`, `init_multi` |
| VA2 | plain mediump matrix arrays: `array_element` takes `MAT2/3/4` with Mesa's fp16 stride (mat2 2 words, mat3 6, mat4 8). **Generalises unif2 U8: do it in U8's place** | 22 (8) (+4 with VA1) | `uniform_api.*.basic_array.mat4*`, `random.10,17,53,71,75,99` | (U3) | `nir.rs` | NEW: `vsuarr-lower-1` | `deqp_vsuniarr_mat4`, `deqp_unif2_arr_mat_array`, `deqp_vsuniarr2_{mat3_part,mat4_mixed}`, then `init_mat4` with VA1 |
| (U5) | unif2's struct member arrays of bool/bvec4 | 4 (2) | `unused_uniforms.bool_bvec4_*` | (U3) | `nir.rs` | unif2 U5 owner (4a row of this section) | `deqp_vsuniarr_unused_bvec4` |
| VA3 | struct-member matrix arrays: fp32 words in declaration order, columns narrowed (`MOV.i32` + `V2F32_TO_V2F16`), only the words read pushed | 21 (8) (+8 with VA1) | `uniform_api.*.{array_in_struct,nested_structs_arrays}.mat4_mat2_*`, `unused_uniforms.mat4_mat2_*`, `random.15,57,74,83,94` | U5 (leaf rows), VA2 | `nir.rs` | NEW: `vsuarr-lower-2` | `deqp_vsuniarr_{struct_mat,nested_mat,unused_mat2}`, `deqp_vsuniarr2_{struct_mat4_arr,mat2_struct,struct_vec3_mat2,struct_nested}`, then `init_struct_mat`, `init_nested_mat` |
| (not here) | `random.{6,24,37,61}` with a vertex texture look-up | 4 | | texmisc (`TexVertex`) | | texmisc owner | none |

Total 193 text-leavings (87 `_vertex` pass candidates); the new steps VA1-VA3 are 67 of them (+12). Every
index in the 193 is a constant: no `LD_PKA` or UBO load occurs in this text. Not done in the note: a host
dEQP measure of the forecast, and references for `random.71,75,76,77,83,94,99`.

#### vsunif (`tests/mali_deqp_nir/mali_deqp_vsunif.rs`, `DESIGN` entries `Ok(true)`/`Ok(false)`/`Err(text)`; references `deqp_vsunif_*`)

After the train the text itself is gone; the residue is 56 refused and 23 compiled-but-not-Mesa's cases.
The note's ids `V1..V5` are **VT1..VT5**.

| Id | Step | Forecast cases (kind) | dEQP groups | Needs | Files | Owner | Byte-compare (`deqp_vsunif_<ref>`) |
|---|---|--:|---|---|---|---|---|
| VT2 | stores at a run-time index into a local vector, matrix or array, or a varying array | 50 (refused; NS on the board) | `indexing.{vector_subscript,tmp_array,matrix_subscript}.*_dynamic_write_*_vertex` 33, `indexing.varying_array.*_dynamic_write_*` 16, `struct.local.loop_struct_array_vertex` 1 | VT3 (Mesa's words); its next refusal is **not measured** | `nir.rs` | NEW: `vsunif-lower-1` | `vec2_dynwrite`, `tmp_dynwrite`, `mat2_dynwrite`, `varying_array` |
| VT3 | mediump vertex values at fp16: `V2F32_TO_V2F16`, `MUX.v2i16` select tree of a run-time read, `FCMP_OR.v2f16` of an fp16 uniform (extends intval-vs16 M1) | 20 (compiled, words differ) | `indexing.*_dynamic_read_vertex` 18, `struct.local.*conditional_assignment_vertex` 2 | with or just before VT2 | `nir.rs` | NEW: `vsunif-lower-1` | `vec2_subscript`, `mat2_subscript`, `local_cond_assign`, `vec_subscript`, `tmp_array` |
| VT1 | vertex vector and struct `==`/`!=` (the `vs_reduce` arm the 74 unif2/vs16 `uniform_api` struct compares share) | 6 (+74 shared) | `struct.local.{basic,nested}_{equal,not_equal}_vertex`, `struct.uniform.{equal,not_equal}_vertex` | shares the arm with VA1: whichever lands first writes it. If VA1 or unif2 U5 or intval-vs16 V3 lands first, VT1 is the struct member AND only | `nir.rs` | NEW: `vsunif-lower-2` | `local_equal`, `local_nested_equal`, `struct_cmp` |
| VT5 | struct uniform array at a run-time index (`LD_PKA` at `LSHIFT_OR`/`IADD_IMM`) | 1 compiled (+1 after unif2) | `struct.uniform.struct_array_dynamic_index_vertex` | the vsuarr `LD_PKA` path (none today: the 193 constant-index cases do not draw it) | `nir.rs` | NEW: `vsunif-lower-2` | `struct_dynidx` |
| VT4 | a large local array in thread-local storage | 2 compiled | `tmp_array.float_{const,static}_write_dynamic_read_vertex` | Mesa's scratch-versus-select threshold (not read), **thread-local storage in the driver** | `nir.rs` and `driver/` | NEW: `vsunif-lower-3` | `tmp_float_const` |

Three local-struct-array `*_dynamic_index_vertex` cases (NS, compiled) have **no reference**: the item that
takes VT3 draws one first.

#### mixprec2 (`tests/mali_deqp_d/mali_deqp_mixprec2.rs`, like `mali_deqp_intval5.rs`)

M2-4 is **mixcol's MX3 (2.6; the table had "no item")**: this note supersedes MX3's list of where the flag
is set and its 64 cases (35 here).

| Id | Step | Forecast cases off the text | dEQP groups | Needs | Files | Owner | Byte-compare |
|---|---|--:|---|---|---|---|---|
| M2-1 | drop overwritten `gl_FragColor` stores before the walk (`ir_live`, `nir_fs.rs:4874`); a zero `MKVEC` half is inline `0x0` | 19 (6 compile) | `random.{texture,scalar_conversion,trigonometric,swizzle,comparison_ops,exponential}.fragment` | - | `nir_fs.rs` | NEW: `mixprec2-lower-1` | `rnd_sconv36`; `rnd_swz4`, `rnd_tex140` then refuse with "operand form" / "`gl_FragColor` lane": update their `REFUSED` text, leave them ignored |
| M2-4a | stop setting the flag at `mod.rs:1232` and `nir_fs.rs:4981` (declaration-only) | 5 | `functions.qualifiers.*_highp_float_fragment`, `operator.sequence.no_side_effects.highp_*` | with M2-1 (one session) | `mod.rs`, `nir_fs.rs` | NEW: `mixprec2-lower-1` | `hp_out_param` (+ mixcol `hp_param`, `hp_seq`) |
| M2-4b | fold `const highp` at fp32, round once (`mod.rs:1207`, helper `mesa_fold.rs`) | 7 | `matrix.{add,sub,mul}.const_highp_*` | M2-4a | `mod.rs`, `mesa_fold.rs` | NEW: `mixprec2-lower-2` | `hp_mat2_add` |
| M2-4c | highp varying island at fp32 (`nir_fs.rs:4576`, `:4581`; `op32`, `fp32_lane`, fp32 kernels) | 23 | `operator.binary_operator.*.highp_*`, `float_compare.*.highp_vec{2,4}`, `exponential.sqrt.highp_*`, `fract.highp_float`, `geometric.length.highp_*` | M2-4a; **after train 2** (shares `op32` and the fp32 paths with arith step 1) | `nir_fs.rs` | NEW: `mixprec2-lower-2` | `hp_fract`, `hp_sqrt_vec3`, `hp_length_vec2` (+ mixprec3/4, mixcol `hp_bool`, `hp_scale`, `hp_mat`); must still refuse: `mali_fragcoord16.rs`, `mixprec_tests.rs`, `tests.rs:1218-1230` |
| M2-2 | a mediump float uniform as an operand of an fp32 sum/product (`nir_fs.rs:7074`): `F16_TO_F32 r, u.wN.hK` | 9 | `random.{conditionals,texture,trigonometric}.fragment` (8), `struct.local.nested_struct_array_fragment` | M2-1 | `nir_fs.rs` | NEW: `mixprec2-lower-3` (one session with M2-3) | `struct_nested` (+ mixcol `int_uniform_struct`) |
| M2-3 | raw highp lane read by an fp32 sum (`seq_side`); a 32-bit `Fneg` operand as `.neg` | 2 | `random.texture.fragment.145` | M2-2 | `nir_fs.rs` | NEW: `mixprec2-lower-3` | `seq_side`; **`random.texture.fragment.145` has no reference yet: draw it when the step starts** |

Total 65. MX3's 64 cases in 2.6 and Q30 are replaced by M2-4a/4b/4c (35); M2-1/2/3 are the non-highp residue.

#### nonfin (`tests/mali_deqp_d/mali_deqp_nonfin.rs`)

| Id | Step | Forecast | Needs | Files | Owner | Byte-compare |
|---|---|--:|---|---|---|---|
| NF0 | ConstantFold step A in the train (`e24a0d1d`) | 199 G310 lines leave the text; 0 first refusals at `224cc3f7` | landed in train 1 | - | done | (cfold2's) |
| NF1 | the unrolled `coords * 0.5` chain: constant times a product with a constant | 107 reach their next text (not NaN work) | = constprod K2 (Q20; in train 2) | - | K2's owner | `deqp_cfold2_zero_operand_inot`, `deqp_cfold2_const_other_inot` |
| NF2 | `partial_unroll` of a dynamic loop over a constant-size array | 58 reach the guard and select | = loops S2 (LS2: S2-fs `loops-lower-1`, S2-vs `loops-lower-2`) | - | the loops owners | `deqp_vsconst_mixloop_tmp_array` |
| NF3 | an undef mediump float lane read by a select becomes fp16 `0x7e00`, FAU word `7e007e00` (`u6.w1`/`u6.w0` in the VS, `u2.w1` in the FS); keep refusing a NaN that arithmetic reads and an fp32 undef NaN by name | 22 (VS 14, FS 8; all NS today) | NF1 and NF2 landed | `nir.rs`, `nir_fs.rs` | NEW: `nonfin-lower-1` (rides the end of `loops-lower-2`, the note's advice) | `deqp_nonfin_tmp_float_static_dynread` first (un-ignore), then `deqp_nonfin_varying_float_static_dynread`. `refusals_pinned` accepts the tip's `ConstantFold` text or the train's `ArithConstant`; when NF1 lands, replace that text with the next one |

NF3 is 22 cases, under the 100-case line: it has no item of its own beyond a last commit of the loops
vertex item. Issue #20 needs a comment with the nonfinite-design commit and the residue figures.

### 5.3 Order, by forecast must-pass cases, with dependencies

The order counts the first-refusal (and "leaves the text") cases of the iMX95 measure; a step whose
prerequisite is not met moves behind it; two steps that share one mechanism are put side by side; the
families' text counts overlap (FM1's 137 behind-a-vertex-refusal cases are VA's and arith's), so the
sum is **not** a pass forecast. The R column is this section's own order, all of it behind train 2;
section 3's Q slots keep their items. Where the two meet (U3, U5, LS2, K2, A4a), the earlier slot's item
keeps the step and this table lists it as a dependency.

| R | Step(s) | Cases | Needs | Why here |
|--:|---|--:|---|---|
| R1 | **U3 + FM1** (one `fs16`/`array_element` rule, both stages) | 141 + 106 | train 2 | the largest single count of the six notes (284 fs first refusals; 193 vertex ones) |
| R2 | **O1, O2, O3** | 93 + 33 + 8 = 134 | train 2's A4a | one mechanism; the bulk of `FsOperandForm` |
| R3 | FM2 | 72 | - | `lane_tree` leaf; FM3 needs it |
| R4 | FM3 (+ unif2 U7) | 53 | FM2 | |
| R5 | VT3 + VT2 | 50 (+20 compiled) | train 2 | the largest vertex count nobody else owns; VT3 with or just before VT2 |
| R6 | M2-1 + M2-4a | 19 + 5 = 24 | - | cheapest of mixprec2; the only step with a measured compile count |
| R7 | VA1, then VT1 | 24 (+12); 6 (+74 shared) | U3 (R1) | one `vs_reduce` arm; if either lands first the other shrinks |
| R8 | M2-4b, M2-4c | 7 + 23 = 30 | M2-4a (R6); train 2 for M2-4c | the largest mixprec2 piece; start only after train 2 |
| R9 | VA2 (in U8's place) | 22 (+4) | U3 | |
| R10 | VA3 (+ U5's bool/bvec arrays) | 21 (+8) + 4 | U5, VA2 | |
| R11 | O4 | 12 | A4a | |
| R12 | M2-2 + M2-3 | 9 + 2 = 11 | M2-1 | one session |
| R13 | O5, O8, O6, O7 | 8, 7, 4, 4 | O1 for O6/O8 | |
| R14 | FM4, FM5, FM6, FM7 | 8, 6, 2, 1 | FM3; FM5 after unif2 U5 | tail of unifmp |
| R15 | NF3 | 22 | NF1 (K2) and NF2 (LS2) landed | below 100: after the loops vertex step |
| R16 | VT5, VT4 | 1, 2 | the vsuarr `LD_PKA` path; the driver's thread-local storage | last: no first-refusal yield |

Sorted by count alone, R3 (72) and R4 (53) sit before R5 (50); VT1's 6 moves up beside VA1 for the
shared arm; M2-1/4a and M2-4b/4c are in the order the note asks (4b after 4a; 4c after train 2).

### 5.4 Proposed train pull requests

The owner's rule of 2026-11-25 (it is not in the tree: taken from the item text): steps that touch
`nir.rs` or `nir_fs.rs` go into as few train pull requests as the dependencies allow. Train 1
(`intval-rest`) has landed. Train 2 (`arith-lower-2`) is running and waits for `blend565`'s touches.
Every step of 5.2 edits `src/shaderc/online/mali/**` and most edit `nir.rs`/`nir_fs.rs`, so they start
after train 2 merges (its file set holds that directory). Nothing in the six notes forces a split
between the fragment walk and the vertex walk: U3 is the one step both walks need, and it goes first.
**One train, Train 3** (one PR, one commit per step in this order; a commit lifts its references in
its own test file and regenerates what it moves); the gate (`gate.yml`) runs the rows each commit reaches.

**Train 3** (`NEW: mali-train-3`), after train 2:

| Commit | Step | Byte-compare (test file: references) |
|--:|---|---|
| 1 | U3 + FM1 | `mali_deqp_unifmp`/`mali_deqp_fsunif*`/`mali_deqp_unif2`: `deqp_fsunif_{arr_bvec4,arr_ivec4,arr_mat4,struct_int_ivec4}`, `deqp_unif2_fs_{bool,int,struct}_uniform`, `deqp_unif2_arr_{bool,int}_array`, `deqp_vsuniarr_{bvec4,ivec4,multi}`, `deqp_vsuniarr2_{ivec3,bvec3}_part` |
| 2 | O1 | `mali_deqp_arith`: `op_binary_*`, `op_unary_*`, `op_common_abs/mix`, `op_geometric_*`, `op_exponential_exp2_fs_*` |
| 3 | O2 | `mali_deqp_opform`: `matadd_uniform`, `matsub_uniform`; arith `matrix_storeout_fs_mediump` |
| 4 | O3 | `mali_deqp_opform`: `ret_never`, `mul_float_vec4`; arith `other_storeoutput_fs_none` |
| 5 | FM2 | `mali_deqp_unifmp`: `deqp_unifmp_{interaction_16,inv_mediump_cse2,rsg_expr10}`; `deqp_intval3_rsg_swizzle12_fs`, `deqp_misc2_invariant_cse` |
| 6 | FM3 | `mali_deqp_unifmp`: `deqp_unifmp_{mat4_sub_mat4,vec4_mat4_mul,rsg_sconv12}`; `deqp_fsunif_{mat4_add_float,mat2_mul_mat2}`, `deqp_uniarray_api_float`, `deqp_unif2_fs_other` |
| 7 | VT3 + VT2 | `mali_deqp_vsunif`: `vec2_subscript`, `mat2_subscript`, `local_cond_assign`, `vec_subscript`, `tmp_array`, `vec2_dynwrite`, `tmp_dynwrite`, `mat2_dynwrite`, `varying_array` |
| 8 | M2-1 + M2-4a | `mali_deqp_mixprec2`: `rnd_sconv36`; `mali_deqp_mixprec2`/mixcol: `hp_out_param`, `hp_param`, `hp_seq` |
| 9 | VA1, VT1 | `mali_deqp_vsuarr`: `init_bool`, `init_int`, `init_bvec4`, `init_ivec4`, `init_multi`; `mali_deqp_vsunif`: `local_equal`, `local_nested_equal`, `struct_cmp` |
| 10 | M2-4b | `mali_deqp_mixprec2`: `hp_mat2_add` |
| 11 | M2-4c | `mali_deqp_mixprec2`: `hp_fract`, `hp_sqrt_vec3`, `hp_length_vec2` (+ mixprec3/4 and mixcol `hp_*`) |
| 12 | VA2 (with U8) | `mali_deqp_vsuarr`/`vsuniarr*`: `deqp_vsuniarr_mat4`, `deqp_unif2_arr_mat_array`, `deqp_vsuniarr2_{mat3_part,mat4_mixed}`, then `init_mat4` |
| 13 | U5 (unif2 owner) + VA3 | `mali_deqp_unif2`: `deqp_unif2_{vs,fs}_struct_uniform`; `mali_deqp_vsuarr`: `deqp_vsuniarr_{struct_mat,nested_mat,unused_mat2}`, `deqp_vsuniarr2_{struct_mat4_arr,mat2_struct,struct_vec3_mat2,struct_nested}`, `init_struct_mat`, `init_nested_mat` |
| 14 | O4 | `mali_deqp_opform`: `min_vec3`, `clamp_vec3_float` |
| 15 | M2-2 + M2-3 | `mali_deqp_mixprec2`: `struct_nested`, `seq_side` (draw `random.texture.fragment.145` first) |
| 16 | O5, O8, O6, O7 | `mali_deqp_opform`: `conv_vec3`, `rnd_splat18`, `rnd_constneg85`, `matmul_const`, `matneg_mat3`, `ret_dynamic` |
| 17 | FM4, FM5, FM6, FM7 | `mali_deqp_unifmp`: `deqp_unifmp_{highp_mat3_mul,highp_vec3_mat3,struct_array,struct_nested,struct_sampler,interaction_88}`, `deqp_boolpix_lk_uniform_struct_{vec4,fragment_only_vec4}`, `deqp_audit_o_linkage_uniform_struct_vec4` |

**Left out of Train 3 because a dependency is not in it** (the minimum remainder; a later pull request,
**Train 4**, only if they are still wanted):

- NF3: needs K2 and loops S2-vs, both train 2's (if train 2 lands both, NF3 is Train 3's commit 18; else
  it follows `loops-lower-2`).
- VT5: needs the vsuarr `LD_PKA` path, which no step of the six notes writes (the 193 cases are constant
  index) - a separate item.
- VT4: needs thread-local storage in the driver (not `nir*`: `driver/`), and Mesa's scratch threshold.
- FM8: not lowered.

If the 17 commits are too long to review as one pull request, the cut is **after commit 9** (the families'
first and largest steps), because commits 10-17 depend on nothing after it except train 2. That is a cost
choice, not a dependency, so the default stays one train. The board rerun
(`constprod-lower-1` for the iMX95, `board-rerun-1` for the NanoPC-T6) should follow Train 3 and
be recorded as its own slice; re-probe the sites first (5.2 unifmp, opform 8).

### 5.5 Claims the new notes add (extends 4a/4b)

| Step | Claimed by | Keep | Reason |
|---|---|---|---|
| unifmp U1 (`select.rs:628`), unif2 U3 (fragment half) and the vertex `array_element` rule (vsuarr's U3 106) | unifmp, unif2, vsuarr | **one commit, `unifmp-lower-1`** (R1) | the same row layout in `UboLayout::fs16`/`vs`; three notes name it as their first step. unif2's own item `unif2-lower-1` ended after U2 (the driver `~0` push); U3 has no open item |
| unifmp U7 / `deqp_unif2_fs_other` | unifmp (FM3) and unif2 U7 | **FM3** | the same references |
| unifmp U5/U6/U4 struct words and unif2 U5 `fs_struct_uniform` | unifmp (FM4-FM6), unif2 U5 | unif2 U5 first (leaf rows), FM4-FM6 after | whichever lands second rebases |
| unif2 U8 (mat3 array element, 1) | unif2 U8 and vsuarr VA2 | **VA2** | the note: "generalises U8, do it in its place" |
| opform O1-O3 | arith step 4 (A4a/A4b) and opform | **opform-lower-1** | A4a's unlanded part and A4b (ownerless) are the same pair-graph mechanism |
| vs `vs_reduce` arm | vsuarr VA1, vsunif VT1, intval-vs16 V3, unif2 U6 (the existing 4a row) | VA1 writes it when first | the 74 `uniform_api` struct compares of vsunif section 3 reach the same arm |
| mixcol MX3 | mixcol (2.6, "no item"), mixprec2 M2-4 | **mixprec2 M2-4a/4b/4c** | the note supersedes MX3's setter list (35 cases, all compile with the flag skipped) |
| nonfin NF1, NF2 | constprod K2, loops S2 | those items | NF3 only adds the NaN word at the end |
| `FsVaryingLoad` (22 cases after O1-O3; 43 in MISC) | no item | **raise an item** (`varyload-lower-1`) | the text the opform note names next; section 2.10's MISC row had it under "no item" |

### 5.6 Forecast against the 100-case line (extends 4c)

Counts are the notes' host numbers at `8133663c`, upper bounds, no inflow (4c's method).

| Text | Now | Trajectory (R of 5.3) | First under 100 |
|---|--:|---|---|
| FU (`FsUniform`) | 284 first refusals | R1 143; R3 71 | **R3** (R4 18) |
| FO (`FsOperandForm`) | 169 first refusals | R2 35 | **R2** |
| UA (`UniformArray`, vertex) | 193 | R1 87 (U3); R7 63; R9 37; R10 12 | **R1** (the schedule's "Q17 56" for U3 alone was too optimistic: U3 takes 106; the other 87 need VA1-VA3) |
| MP (`MixedPrecision`) | 65 after the earlier pins | already under; R6 41; R8 11; R12 0 | already under |
| UT (vertex) | 389 lines gone after the train; 56 refused residue | R5 6; R7 0 | already under |
| `ConstantFold` (vertex) | 196 lines gone; residue 22 | R15 0 | already under |

Of the six, only FU and FO were at or above 100; both are under it by R3. Counting the six notes'
text-leavings once, about 660 cases leave their text if every step lands (283 + 169 + 87 + 65 + 56 + 22;
VA's 106 are U3's), less the overlap of FM1's 137 vertex-behind cases with VA and arith. That is an upper
bound, not a pass count: a case then meets its next refusal (`FsVaryingLoad` 22 after O1-O3, and the
vertex `ArithConstant` and `Arithmetic` families behind the vertex ones).

### 5.7 Corrections to sections 2-4 (no row above was rewritten)

- Item ids reused: section 2/3's `arith-lower-3`, `-4a`, `-4b`, `-5`, `-6`, `constprod-lower-2`,
  `-3`, `unif2-lower-2`, `mixcol-lower-1`, `-2` now name **prototypes (done, read-only)**; the plan lists
  the real landings as train 2 (`arith-lower-2`) and the held items. Where this section says "no open
  item" it means the lowering, not the id.
- 2.6 MX3 and Q30 (64 cases, "no item"): replaced by M2-4a/4b/4c (35) of 5.2.
- 2.5 U3's "UA 137" and 4c's "UA Q17 56": see 5.6. U7 and U8: absorbed (5.5).
- 2.1 V2 (UT 346/UP 99 "gate, not a pass count"): the gate landed (`5e1feec9`); the 389 iMX95 lines
  go to 0 at the next rerun, and 56 cases are VT1/VT2.
- 3's "board rerun after Q12/Q36/Q45": add one after Train 3.

### 5.5a Leftover steps of trains 1 and 2, and the order of train 4 (plan #387, item `leftover-schedule`; the section the item calls "5.5")

Number: `5.5` above is already "Claims the new notes add"; this section is added after 5.7 and is
named 5.5a so that no earlier heading moves. Docs only: no code, test or issue changes.

**Sources.** The handoff of `arith-lower-2` (train 2) lists the steps its pull request merged without;
its prototype diffs are gone, so the notes are the only description. Counts are the first-refusal
counts of `mali-deqp-families.md` **section 19** (host-measure-3, the ranking after train 2 at
`e9033663`; the item text says "section 18", which is the earlier ranking at `9ac31f30` and has no
`Defect(LaneCycle)` row). "Forecast" is the step's own design number (sections 2.2-2.10 above), an
upper bound. Sites are `file:function`; the line numbers in the notes are older than the tip.
`cf-dead` is described as landed in train 2 in section 19 (row 22); the tip has no `cf_dead`/`cf-dead`
in `src/` or `tests/` and the handoff lists it open: **treated as open**, to be confirmed by the
first measure of train 4.

#### The rows

| Step | Refusal text and site it lifts | Notes | Mesa references (`tools/mali/testdata`, test) | Cases it blocks first (section 19) | Depends on |
|---|---|---|---|---|---|
| **T1** TEX_COORD cube sequence (`tc_cube_face` 86, `tc_cube_const` 10, `tc_cube_rnd_sub` 7) and the scalar-plus-constant 2D coordinate | `TexCoord`, `nir_fs.rs:walk_nodes` (the mediump implicit cube arm; predicate `cube_dir_measured`) | `mali-fmaloc-lowering.md` 3.1, 4 step 1/4/7; `mali-deqp-fmaloc.md`; schedule 2.10 T1 | `deqp_fmaloc_tc_cube_{face,const,rnd_sub}` (+ the other `deqp_fmaloc_*`), `tests/mali_deqp_b/mali_deqp_fmaloc.rs` | `TexCoord` 200 (row 4, at the line); T1 forecast 104 | the design's step 4 wants the `uniform_api` recount first; shares `walk_nodes` with 3c's `varyload-lower-1` (rebase after it); feeds texmisc steps 3, 5 (no item) |
| **Loop steps** A0 (`loop_plan.rs`, new), LS3 (fs kept loop, uniform/dynamic bound 128 NS), LS4 (Mesa deletes/unrolls 22), LS5 (`break`/`continue` 28), LS6 (nested/sequenced 24), LS2-fs (50), LS7 (index ladder, `discard`, `return`, struct 44), LS1 (vs unrolled 87), LS8 (vs kept, float counters, `LOOP_CAP` 32 + 97), LS9 (24), LS10 (36), LS11 (18), LS2-vs (44) | `LoopMediump` `nir_fs.rs:walk_kept_loop`; `GuardMediump` `nir_fs.rs:walk_if16`, `select_highp`; `LoopForm` `nir.rs:invert_guards`, `nir_fs.rs:walk_if_sides`; `LoopVertex` `nir.rs:vs_kept_begin`, `vs_side_at` | `mali-loops-lowering.md` 1-8 (design 4 fragment, 5 vertex, 9 measured sites), `mali-deqp-loops.md`, `-loops3.md`, `-loops4.md`, `-vsloop.md`, `-vsloop2.md`, `-vsmix.md`, `-idxloc.md`, `mali-indexed-locals.md`; schedule 2.9 | `deqp_loops_*`, `deqp_loops2_*`, `deqp_loops3_*` (A0's highp 40-pass pin, `vs_fn_after_seq`, `vs_fn_mixed`), `deqp_loops4_*` (S8 siblings), `deqp_vsloop_*`, `deqp_vsloop2_*`, `deqp_idxloc_*`; tests `mali_deqp_loops.rs`, `_loops2`, `_loops3`, `_loops4`, `_vsloop`, `_vsloop2`, `_idxloc`. Some of these pins moved at the tip (train 1's mediump kept loop, `411da278`); only the ones still `Err` in `LOWERED` tables are in this step's set | `LoopVertex` 194 (row 6, at the line; 169 NS), `LoopMediump` 53, `LoopForm` 21, `GuardMediump` 10 | A0 first; LS3 needs R1 (int counters, landed in train 1); LS8 needs V2 (landed) and A0's mask forms; the vs half needs the phi pairing (design 5); LS2-vs feeds **NF3** of train 3b (3b's NF3 waits for it); `IndexedLocal` follow-up (156 cases) has no item |
| **cf-dead** (constant-condition and dead-side `if`s, before the walks) | `ControlFlow` `nir_fs.rs:walk` / `walk_if16`, `nir.rs:walk`; `DiscardForm` `nir_fs.rs:Fs::discard`, `nir.rs:walk` (`disc_basic_never`) | `mali-deqp-ctrlflow.md` 5 step 1; `mali-deqp-cfold2.md`; schedule 2.10 CT1 | `deqp_ctrlflow_{vs_nested,vs_nested_combined,vs_varying_one_side,vs_varying_else_side,vs_statement_side,fs_int_cond,fs_float_cond_colour_read,disc_basic_never}`, `tests/mali_deqp_b/mali_deqp_ctrlflow.rs` | `ControlFlow` 102 (row 11, at the line) and `DiscardForm` 20; step forecast 45 | none; uses the one constant folder (`mesa_fold.rs`, libm-fold helper: merged, no caller yet); steps 3-5 of the note (`fs-select32`, `vs-nested-select`, `fs-mask-logic`) need intval's compares and have no item |
| **reordered lanes** (the item and the handoff name it as cf-dead's companion) | **undescribed**: no note uses the words. Nearest text: swapped-order converts `mali-fclane-lowering.md` ("converted in swapped order", `conversion_order`), `swapped_compares` of `mali-deqp-compiled-audit.md`, `mali-deqp-fsunif.md` (`bi_opt_reorder_push` slots) | none under this name | none | not countable | `cfdead-refs` decides what it is before train 4 takes it; if it is not found, leave it out and name it |
| **K2** (= constprod S2): a product of two negated literals; a literal times a product | `ArithConstant` `glsl.rs:neg_products`, `glsl.rs:reassociate_constant`, `nir_fs.rs:Fs::op` | `mali-constprod-lowering.md` S2, `mali-deqp-constprod.md`, schedule 2.7 K2 | `deqp_constprod_{neglit_pair_vs,neglit_pair_fs,chainlit_vs,chainlit_fs}`, `tests/mali_deqp_a/mali_deqp_constprod.rs` | `ArithConstant` 350 (row 3, at the line); K2 forecast 124 | K1 (`litfirst`, `neg_products`; landed with train 1's constprod), K3 shares the same function (K3 has no item); **NF1 of 3b needs K2** |
| **K4** (= constprod S4): built-ins of constants take the `alu_sized` route (`acos asin atan atan2 reflect refract mod`) | `ArithConstant` / `FusedMultiplyAdd` `nir.rs:vs_fmod`, `nir.rs:walk` (the `Ffma` arm), `nir_fs.rs:walk_nodes` | constprod S4, `mali-libm-fold.md`, `mali-deqp-fmaloc.md`; schedule 2.7 K4 | `deqp_constprod_fma_foldcall_{acos,atan,reflect,refract,mod}_vs` (+ the fs `foldcall_*`), `mali_deqp_constprod.rs` | `FusedMultiplyAdd` 116 (row 10, at the line); K4 forecast 48 | `mesa_fold.rs` helper (merged, no caller); K6 follows K4 |
| **K4's rest** (K6 matrix product, K7 scalar `reflect/refract/distance/fract`, K3) | same sites | constprod S3, S6, S7; schedule 2.7 | `deqp_constprod_fma_{matmul_*,mulassign,geom_*,invariance}_vs`, `constchain_*`, `reassoc_mixed_vs` | K3 64, K6 41, K7 19 | K6 after K4; K7 after K5; schedule 4b had no item for them |
| **K5** (= constprod S5): `acos/asin/atan/atan2` of a vertex value | `FusedMultiplyAdd` `nir.rs:walk` (`Ffma` arm), `builtin_call.rs` | constprod S5; schedule 2.3 A7 | `deqp_constprod_fma_{trig_acos,trig_atan2,random_trig}_vs`, `mali_deqp_constprod.rs` | forecast 47 (inside row 10) | **A7 first** (fixes the `ffma` chain order; A7 has no item): without A7, K5 is the last step or left out and named |
| **fix C**: break the `lane_tree`/`vectorise` cycle (the guard landed: `Defect(LaneCycle)`) | `Defect(LaneCycle)` `nir_fs.rs:pair_node` (via `lane_tree`, `vectorise`) | `mali-deqp-defects.md` 3, 4, 4.1 | `deqp_defects_lanecycle_{fs,reduced}`, `tests/mali_deqp_b/mali_deqp_defects.rs` (the Mesa words of the shape are still to draw/compare) | `Defect(LaneCycle)` 11 (row 30); no line crossing | edits `vectorise` like 3c's O5/O8, M2-4 and 4a: **after 3c**, before the pair-tree step |
| **load_mat3** (and `load_vec3_cmp`): a conversion reads a load that was never emitted | `Defect(IrIndex)` `nir_fs.rs:index` from `src32`; the fix is a `load` call in `src32` | `mali-deqp-irindex.md` ("load_mat3 (18)", "load_vec3_cmp (24)"), `mali-deqp-irindex23.md` | `deqp_irindex_load_mat3` (+`irindex2`/`irindex3` pins), `tests/mali_deqp_c/mali_deqp_irindex*.rs` | `Defect(IrIndex)` 46 (row 19, shared with `mat4_pair_unread`) | none; `load()` order must match `LD_VAR_BUF_IMM` order of the reference |
| **mat4_pair_unread**: the mediump vectoriser pairs an unread lane | `Defect(IrIndex)` `nir_fs.rs:vectorise` (called from `lane_tree`), `index` | `mali-deqp-irindex.md`, `mali-deqp-irindex23.md` 5.2 | `deqp_irindex_mat4_pair_unread`, `tests/mali_deqp_c/mali_deqp_irindex.rs` | `Defect(IrIndex)` 46 (10 cases of it) | the `pair_*_unread` fix (landed); with fix C and 4a's pair trees, the same function: one order, below |
| **audit F1**: a compare of two fp32 varying lanes built at fp16 where Mesa compares at fp32 | no refusal; a wrong word: `nir_fs.rs:walk_nodes` mediump `Flt/Fle/Feq` arm, `bool_colour`, `convert_inputs16`, `Fs::discard` | `mali-deqp-compiled-audit.md` 4.3, 5; `mali-compare-forms.md`; schedule 4a ("ctrlflow-design + audit-ref") | `deqp_audit_f1_*` (9 files incl. `op_greaterthan_lowp_vec4_fs`, `op_equal_mediump_vec4_fs`, `swz_mediump_*`), `tests/mali_deqp_a/mali_deqp_audit.rs` | not a first refusal; est. 228 cases compile and differ | none; the mask/compare lowerings (R1, F2C) pass the same arm |
| **audit D1**: `b2i32` of a 16-bit mask widens the wrong half | no refusal; `nir_fs.rs:walk_nodes` `b2i32` arm | `mali-deqp-compiled-audit.md` 4.1, `mali-deqp-boolpix.md` (fixed at `d3876279`, #11306) | `deqp_audit_d1_conv_*` (5), `mali_deqp_audit.rs`; four of five byte-equal; the `bvec3_float_to_ivec4`/`bool_bool_to_ivec2` residue differs in form only (one pair narrowed and compared, ours one lane at a time) | est. 13 cases; 9 of 10 pairs of the issue byte-equal | nothing but the two-lane pair form (step 4a's mechanism): the residue goes with the pair trees |
| **step 4a's pair trees** (arith step 4 `fs-pairs`: widen the `Prod` set of the pair builder; `min max clamp` of two lanes) | `FsOperandForm` `nir_fs.rs:vectorise`, `walk_nodes` | `mali-arith-lowering.md` step 4, `mali-deqp-arith.md` 4; `mali-opform-lowering.md` (O1-O8 take over the same mechanism, schedule 5.5 "opform O1-O3") | `deqp_arith_{op_binary_*,op_unary_*,op_common_{abs,mix},matrix_storeout_*,random_storeout_*,other_storeout_*}`, `tests/mali_deqp_a/mali_deqp_arith.rs` | `FsOperandForm` 197 (row 5), `Arithmetic` 1,410 (row 1): 4a's own 110 | **3a landed O1-O3; 3c does O4-O8**: what is left of 4a after 3c is this row; fix C, the two `IrIndex` fixes and 4a's residue edit `vectorise` together |
| **highp fragment shapes** | **no note names it as a step**. Parts in notes: constop S1 highp fragment variants (83) and S2a-S3 highp variants (`mali-deqp-constop.md`), constprod S1 "vertex and highp fragment" (landed as K1), arith 1b/3 highp transcendentals and rounding (`transc32`), `mali-deqp-uniarray.md` `uniform_load` of highp fs, `mali-deqp-colourpair.md` "no drawn reference for a highp fragment" (constant, lane) order, `mali-int-uniforms.md`, `mali-deqp-intval.md` | those, not one description | none under the name | not countable | `highpfs-refs` collects the shapes and decides the step before train 4 takes it; if it finds none, leave it out and name it |

`T1` and `audit F1/D1` need no design item: their references are already drawn
(`mali_deqp_fmaloc.rs`, `mali_deqp_audit.rs`), which is why only four design items exist.

#### Train 4: fixed work order

One pull request (the owner's train form: a commit per step, each step's byte-compare tests run after its
commit, a step that fails left out and named). It starts after train 3c has merged (3b may merge before or
after: the only link is NF3, below). Every commit regenerates what it moves in the same commit. The cut,
if the pull request is too long, is after commit 7 (everything but K4/K5, T1 and the loops).

| Commit | Step | Group (design item, "owner") | Byte-compare after the commit |
|--:|---|---|---|
| 1 | cf-dead | cf-dead and lanes (`cfdead-refs`) | `mali_deqp_ctrlflow`: the eight references above |
| 2 | reordered lanes, if `cfdead-refs` describes it; otherwise left out and named | `cfdead-refs` | its references (none today) |
| 3 | audit F1 (+ D1 residue only if it needs no pair tree) | none: references drawn | `mali_deqp_audit`: `deqp_audit_f1_*`, `deqp_audit_d1_*` |
| 4 | load_mat3 | highp fs / defects (`highpfs-refs`) | `mali_deqp_irindex*` |
| 5 | fix C | `highpfs-refs` (the Mesa words of `lanecycle`) | `mali_deqp_defects`: `lanecycle_*` |
| 6 | mat4_pair_unread | `highpfs-refs` | `mali_deqp_irindex`: `mat4_pair_unread` |
| 7 | step 4a's pair trees (the part O1-O8 did not take) and the D1 pair residue | `highpfs-refs` | `mali_deqp_arith`, `mali_deqp_opform` unchanged, `mali_deqp_audit` D1 residue |
| 8 | highp fragment shapes (as `highpfs-refs` defines them) | `highpfs-refs` | its references |
| 9 | K2 | K2/K4/K5/fix C (`kfold-refs`) | `mali_deqp_constprod`: `neglit_pair_*`, `chainlit_*` |
| 10 | K4 | `kfold-refs` | `mali_deqp_constprod`: `foldcall_*` |
| 11 | K5 (needs A7: if A7 has not landed, left out and named) | `kfold-refs` | `mali_deqp_constprod`: `fma_trig_*`, `fma_random_trig_vs` |
| 12 | T1 | none: references drawn (`fmaloc-lower-1` of schedule 2.10) | `mali_deqp_fmaloc`: `tc_cube_*` |
| 13 | A0, LS4, LS3 | loops (`loops2-refs`) | `mali_deqp_loops`, `_loops3`, `_idxloc` |
| 14 | LS5, LS6, LS2-fs, LS7 | `loops2-refs` | `mali_deqp_loops2`, `_loops4`, `_idxloc` |
| 15 | LS1, LS8, LS10, LS9, LS11, LS2-vs | `loops2-refs` | `mali_deqp_vsloop`, `_vsloop2`, `_loops*` |

Why this order. cf-dead and F1 touch no function another step edits, so they go first and give the
earliest wins; the three `nir_fs.rs` `vectorise`/`lane_tree` steps (load_mat3, fix C, mat4_pair_unread, then
4a's residue) go in one run because they edit the same function and a later one rebases on the earlier
one; K2, K4, K5 edit `glsl.rs`/`nir.rs`/`builtin_call.rs` and never `vectorise`; T1 edits
`walk_nodes` and so follows `varyload-lower-1` of 3c; the loops are last because they are the
largest, need A0 first and read R1/V2 (landed) and the folds of the K steps (idxloc: the 156 indexed-local
cases wait on K2-K5). **NF3** (3b) needs K2 and LS2-vs: it becomes commit 16 of this train if 3b did
not take it, else it stays with 3b's pull request. The four groups share no testdata prefix with each
other, so the design items run in parallel and no commit's reference file is another's.

What the order does not decide: whether loops stay in the same pull request as the rest (they are
15-20 commits of their own; the owner's rule says as few as the dependencies allow, and nothing here
forces a split except size); K5's A7; the two `undescribed` rows.

### 5.6a Train 5: the steps of the seven residue notes (plan #387, item `schedule-refresh-3`; the section the item calls "5.6")

Number: `5.6` above is already "Forecast against the 100-case line"; this section is added at the end and is
named 5.6a so that no earlier heading moves, as 5.5a was. Docs only: no code, test or issue changes. It
does not re-decide trains 3b, 3c or 4. It places what those trains do not cover; the ctrlres, fmares,
varyres, posvaryres, texmiscres and unowned groups are `schedule-refresh-4`'s.

**Sources.** `mali-fclres-lowering.md` (section 5), `mali-arithres-lowering.md` (4), `mali-vscprod-lowering.md` (5, 6),
`mali-irdef.md` (3, 5), `mali-texcoord-lowering.md` (4, 5), `mali-fsintres-lowering.md` (5, 6, 6a),
`mali-vsloop-lowering.md` (4). Step ids are prefixed by family because `R1`-`R4` mean different things in
fclres and irdef: `FC-` fclres, `AR-` arithres, `VP-` vscprod (the note's VC), `IR-` irdef, `TC-` texcoord, `FS-` fsintres
(the note's FR), `VL-` vsloop (the note's V). **Cases** is each note's host forecast, an upper bound (a lifted
case may meet its next refusal); where a note gives none it says "none". **G310 lines** is the Verdin iMX95
run of 2026-11-25 for the *family*; the notes count lines per family, not per step, so a step carries its
family's figure in the first row of the family only.

| Family | G310 lines | Refusal text |
|---|--:|---|
| `FC-` fclres | 946 | a `gl_FragColor` lane other than the varying's own lane or a constant |
| `AR-` arithres | 886 fragment, 623 vertex | fragment arithmetic, vertex arithmetic (`Arithmetic`) |
| `VP-` vscprod | 304 | vertex constant product (`ArithConstant`) |
| `IR-` irdef | 207 | `Defect(IrIndex)` (42 cases still at the host measure of `6e9e515c`) |
| `TC-` texcoord | 202 | texture coordinate (`TexCoord`) |
| `FS-` fsintres | 197 | an integer or boolean value, fragment (69 cases after `lower-fsint`) |
| `VL-` vsloop | 179 | vertex loop (`LoopVertex`; 187 cases with the 8 dynamic nested loops) |

#### Every step

"Ready" = its note gives the design and every reference the step needs. "Not ready" = the note says a
reference or a design is missing, or the step belongs to another note/item; named in the last column.

| Step | What (site) | Cases | Depends on | Pins it moves (`tests/mali_deqp_*/mali_deqp_*.rs`, from `REFUSED` to `LOWERED`/`DIFFERS`, `#[ignore]` dropped) | Ready |
|---|---|--:|---|---|---|
| **IR-R3** | colour lanes refreshed after `vectorize16` (`select_highp`, `pairs16`); one line, byte-equal | 2 | none | `irdef`: `deqp_irdef_not_bvec{3,4}` | ready |
| **FC-R1** | `(K, computed lane)` arm in `vectorise`; `Fneg(U)` folds into `.neg` | 157 | none; edits `vectorise` after train 4's commits 4-7 | `fclres`: `k0_sub_vec2_mp`, `k0_mul_vec2_lp`, `k0_min_vec2_mp`, `kneg_random`; also `highpfs_pt_add_vec2`, `intrnd_dead_ivec_uniform_fs`, `misc2_algebraic_random46` | ready |
| **FC-R2** | two lanes of one load that are no pair: `Leaf::Straddle`, re-pair with `MKVEC.v2i16` | 145 | FC-R1 (same function); `vecsub_loop` needs F2C or stays refused | `fclres`: `swz_*`, `matsub_loop`, `vecsub_loop`; `fclane_vec3_local`, `highpfs_pt_*_vec4` | ready (`vecsub_loop` waits on F2C) |
| **AR-AR1** | fragment vector kernels as pairs (`vectorise`, `Leaf::RawLane`, narrowing groups) | 31 | **HF1 of highpfs first or together** (train 4 commit 8); FC-R2 (same `vectorise`) | `arithres`: `fsvec_*` (7); re-run `mali_deqp_arith`, `mali_deqp_highpfs` | ready |
| **IR-R1** | pair only two live lanes in `lane_tree`; `split_lanes` answers `Ok(false)` | 20 | **train 4 commit 6 (mat4_pair_unread) is the same fix**: if it landed, this step is only the move of the other references; else after FC-R1 | `irdef`: `deqp_irdef_mat4_*`, `deqp_irindex_mat4_pair_unread`, `deqp_irindex3_*` | ready |
| **IR-R2** | `move_loads` arity of the two-lane `F2f16`, **with** the compact-load pairing (`MKVEC.v2i16` across loads) and the single-lane `all` of a `vec3` compare; must not land alone (18 cases would move to "compiled, not Mesa's") | 18 | train 4 commit 4 (load_mat3, same references); IR-R1 | `irdef`: `deqp_irdef_mat3_{vertex,combine,linkage,datatypes}`, `deqp_irindex_load_mat3` | ready (as one step with the pairing) |
| **FC-R3** | pair arms for `Fceil`/`Ffloor`, shared `Frcp`, `B2f` of a compare, folded `F2f32` | 43 | FC-R2; `Fexp2`/`Flog2` (6) wait on AR-AR1's kernels | `fclres`: `div_vec3_lp`, `sign_vec4_mp`, `f2f32_swizzle`, `exp_vec4_mp` | ready (the 6 exp/log after AR-AR1) |
| **AR-AR3** | `FRCP.f16` of a computed mediump lane (`Frcp` arm) | 9 | none; random cases then meet `Bcsel` (F4) | `arithres`: `fsrcp_prod` (+ boundary `fsrcp_diff` stays byte-equal) | ready |
| **AR-AR4** | highp `mat3` division: `FRCP.f32` in `hp32`, shared reciprocal factored, column FMA chains | 4 | none | `arithres`: `matdiv_hp_mat3_float`, `matdiv_hp_mat3_mat3`; the `dynamic_*` cases have no reference | ready for the 2 uniform references; the `dynamic_*` part **not ready** (`gl_ref.py` cannot bind matrix attribute columns) |
| **VP-VC2** | `fmul(#a, fmul(b, #c))` folded constants first, in `Nir::alu`; not for exact values; dead products dropped first | 129 | VP-VC1 (the exactness test); `NF3` of 3b and the `IndexedLocal` follow-up wait on it | `vscprod`: six `idx_*`, `rnd_expr24`, `rnd_sconv4`, `cfold2_{zero_operand,const_other}_inot` | ready |
| **VP-VC1** | stop refusing where Mesa keeps the products (vector build/conversion; `invariant gl_Position`, needs `glsl.rs`) | 28 | none | `vscprod`: `degrees_mediump_vec3`, `radians_highp_float`, `inv_loop0_mediump`, `inv_loop3_lowp`, `inv_cse2_mediump`, `constprod_constchain_{degrees,loop}_vs` | ready |
| **VP-VC3** | factor `a*b + a*c` then VC2 | 16 | VP-VC2 | `vscprod`: `attrib_mat4`, `constprod_constchain_attrib_vs` | ready |
| **AR-AR5** | the zero lane of an int vector `==` (`vs_reduce`, one zero lane only) | 32 | none; keep refusing two or more zero lanes | `arithres`: `vsmixz_struct_ivec4`, `vsmixz_random77`; re-run `mali_deqp_vsuarr`, `_vsuniarr` | ready |
| **AR-AR2** | vertex vec3/vec4 kernels (`wide` refusal), bias word moved once | 27 | AR-AR1's narrowing groups; the mediump `exp`/`log` vec4 cases need arith step 6 (V12/V13) | `arithres`: `vswide_*` (6) | ready |
| **TC-TC2** | cube direction of constants or uniform words in `cube_dir_measured` (the implicit arm) | 69 | train 4 commit 12 (T1) and `varyload-lower-1` of 3c (same `walk_nodes`); **before TC1** | `texcoord`: `fmaloc_tc_cube_const`, `texcoord_uapi_*`, `texcoord_rnd_add_const`, `texcoord_rnd_swizzle_const` | ready |
| **TC-TC1** | cube face (`tex-cube-face`, fmaloc mechanism 1) | 86 | TC2 (one `CubeDir` rewrite); if train 4's T1 landed it, only the moves are left | `fmaloc`/`texcoord`: `fmaloc_tc_cube_face`; `fstex_cubeface0..3` in `src/shaderc/online/mali/tests.rs` | ready |
| **TC-TC4** | mixed lanes in the implicit arm (per-lane conversions) | 7 | TC1 | `fmaloc_tc_cube_rnd_sub`, `texcoord_rnd_int_lane` | ready (0 compile: next texts are other families') |
| **TC-TC3** | widen `select`'s lone computed 2D pair (`varying_coord_tree`) | 6 | `lower-train-2`'s TEX_COORD2 (landed as `a27396fa`) | `texcoord_rnd_2d_*`, `fmaloc_tc_2d_scalar`, `texcoord_disc_texture` | ready |
| **FS-FR1** | index ladder of a store at a run-time index in `Fs::int_lane` (`ICMP_OR.s32.lt.m1`, `LSHIFT_AND/OR.i32`) | 20 | after `lower-fsint` (plan #402) and **after train 3b's VT2** (reuse its mask helpers); LS7 of train 4 writes the same words: first lander writes them | `fsintres`: five `idx_*`, `deqp_intval3_idx_tmp_vec3_dynwrite_fs` | ready |
| **FS-FR3** | `Bnot`/`Inot` of any 16-bit mask; `mask_op` takes 16-bit with 32-bit | 9 | `lower-fsint` | `fsintres`: `fn_arr_bool`, `vcomb_int_bool_bvec2`; `deqp_intval3_reslib_func_bool_fs`, `deqp_intval4_uapi_bool_fs`, `deqp_fsint_conv_bool_float_int_to_bvec3` | ready |
| **FS-FR2** | `imul` by a constant that folds late (through `out`/`inout` and array copy) | 8 | K4 (train 4 commit 10, `mesa_fold.rs`) | `fsintres`: `fn_arr_int` (byte-equal after plan #377 report-draft-2), `deqp_intval3_reslib_inout_int_fs` | ready |
| **FS-FR5** | narrow the guards at `:3092`/`:3111`; `f2b` of a lane (random conversions) | 11 | FS-FR1, FS-FR3 | `fsintres`: `rnd_sconv68`; `deqp_intrnd_int_uniform_lanes_fs`, `deqp_intrnd_*`, `deqp_intval3_rsg_sconv72_fs` | ready |
| **FS-FR6** | dead/foldable ints (forms I, K) and the `b2f`/mask-logic remnants (G, L, M = intval-rest M2) | 12 | cf-dead (train 4 commit 1); `inter_96` already byte-equal | `fsintres`: `inter_85`, `inter_96` | form I/K ready; the two `struct.*nested_struct_array_dynamic_index` and `trigonometric.fragment.70` **not ready** (undrawn, one case each) |
| **IR-R4** | `IntWide` operand under `fneg` gets a value (`operand` set-up) | 2 | none | `irindex2`: `deqp_irindex2_op_val` (no new reference) | ready |
| **VL-V1a/V1b** | return in a one-pass loop; fp16 `wrapper_unroll` of `unconditional_break` | 2 + 4 | plan #402 `lower-vsloop` (`cbb6b45b`) landed; V1b with V3 (same mediump pair) | `loops2`: `deqp_loops2_vs_for_uni_unconditional_break`; the 3 V1 `Refused` entries of `vsloop` (`do_con_conditional_body`, `fn_return_in_loop_if`, `for_dyn_infinite_with_unconditional_break_last`) turn into matches | ready |
| **VL-V3** | kept loop, one exit and selects (drop trailing `continue`, `for(;;)` form, `MUX.v2i16` in `vs_kept_begin`/`vs_kept_end`; step 4 `int(a_one + 0.5)`) | 36 | train 4 commit 15 (LS1, LS8, LS2-vs: the vertex kept walk); V2 landed | `vsloop`: `for_dyn_double_continue`, `do_uni_double_continue`, `for_uni_infinite_with_conditional_break`, `do_dyn_infinite_with_conditional_break`; `loops2` LP8/LP6 | ready (18 dynamic forms byte-equal only with step 4) |
| **VL-V5** | nested and sequenced kept loops (second `KeptLoop` record) | 24 | VL-V3 | `vsloop`: `do_uni_nested_sequence`, `wh_uni_nested_tricky_dataflow_1`, `for_dyn_nested_tricky_dataflow_1`, `do_dyn_nested_tricky_dataflow_2` | ready |
| **VL-V4** | kept loop with two exits (OR the break mask; second exit edge; return as break plus value) | 8 | VL-V3 | `vsloop`/`loops2`: `mixed_break_continue`, `deqp_loops2_vs_ret_dyn`, `_dynamic_loop_never` | ready |
| **VL-V6** | vector subscript writes in a kept loop (write and read ladders) | 18 | VL-V3; VP-VC2 and K2-K5 (all 18 then meet `ArithConstant`); FS-FR1's ladder words (same idxloc family) | idxloc `V4`/`IL-V` pins | ready (0 compile before VC2) |
| **VL-V7** | `mixed_return_break_continue`, `return_after_loop_sequence`, `struct_dyn_nested_array` | 3 | VL-V4, VL-V5; V3 plus V1's unroll inside a kept loop, struct-member values (compared by default; `STRUCT_VALUES` is now `DRAWN_WITHOUT_MEMBERS`, meaning reversed) | `deqp_loops3_vs_fn_{mixed,after_seq}`, `deqp_vsloop2_struct_dyn_nested_array` | ready, last (3 cases) |
| **FC-R5** | constant `mat * mat` folded before the colour (`mesa_fold.rs`, Mesa's bits) | 17 | the fold helper's first caller (K4/K2 of train 4 or VP-VC2) | `fclres`: `mat3_mul_const_mp` | ready |
| **FC-R6** | `(lane, I2f(int expr))` and a lane read as a pair's high half (`conv_form`) | 25 | intval for `I2f` of int expressions; FS-FR1/FR5 | `fclres`: `struct_local_int`, `link_conv_random`, `mixcol_lz_rnd`, `mixcol_ck_rnd_other` | ready |
| **FC-R4** | varying layout: `mat2`/`mat3` columns packed as Mesa, on both sides; do not merge a duplicated output | 57 | the varylink owners; vertex `vs.varying` words must stay byte-equal | `fclres`: `mat2_add_mp`, `vec2_mat2_mul_mp`, `mat3_add_hp`, `link_dup_mat2` | **not ready**: edits the varylink code, no step of this note's design says which owner or commit; vertex packing "if not Mesa's" unmeasured |
| **FC-F2C** | `fclane-lower-3`'s S3/S4/S5/S9 (not this note's step) | 428 | the intval masks; no prototype diff survives | existing `fclane` references | **not ready**: a design item of the fclane family, no step text of its own in the seven notes; listed so that 428 cases have an owner |
| **TC-TC2b** | harness over two or more look-ups (`gl_FragColor` lane 40, fclane family); a cube array element other than the first (`TexArrayElement` 20) | 0 of this text | TC2; texmisc design for `TexArrayElement` (no item) | `texcoord_uapi_struct_cube`, `_uapi_unused_cube_elem`, `_uapi_array_in_struct`, `_uapi_struct_in_array` | **not ready**: owned by other texts' designs |
| **TC-TC5** | the direction shapes in the bias arm | 16 | TC4 and texmisc's `TexKind` bias step (no item) | `texcoord_rnd_bias_*` | **not ready** (0 pass: all 16 meet `TexKind`) |
| **VP mixed swap** | `glsl.rs:1633`, `random.all_features.vertex.17/.94`, with constprod S3's `reassoc_mixed_vs` | 2 | VP-VC3 | none | left out (below 100, different function) |

Steps the notes name that are not new work: `VL-V1` is plan #402 `lower-vsloop` (`cbb6b45b`, in review); `VL-V2` is landed;
`FS-FR4` is intval-rest's step for `deqp_intval_reslib_int_vs` (nothing new; draw `random.conditionals.fragment.70`
first); `FS-FR6`'s G, L, M are intval-rest M2; `IR-R2`'s and `IR-R1`'s old references are train 4's commits 4 and 6.

#### Order by cases, and the trains

All steps start after train 3c (merged) and train 4 (ready). Grouping by the function each edits, because a
train's commits rebase on each other and not on the others'; the owner's rule is one PR per train, a commit
per step, a failing step left out and named. No step needs a second pull request for a dependency: every
cross-train edge is on train 4 or earlier.

| Train | Touches | Steps, in commit order | Cases | After |
|---|---|---|--:|---|
| **mali-train-5a** (fragment lane trees) | `nir_fs.rs`: `vectorise`, `lane_tree`, `split_lanes`, `move_loads`, `select_highp`, the `Frcp` arm, `hp32` | IR-R3, FC-R1, FC-R2, AR-AR1, IR-R1, IR-R2, FC-R3, AR-AR3, AR-AR4 (uniform part) | 429 | train 4 commits 4-8 (load_mat3, fix C, mat4_pair_unread, 4a, highpfs) |
| **mali-train-5b** (vertex walk) | `nir.rs`: `Nir::alu`, `vs_reduce`, the `wide` arm, `vs_kept_begin`/`vs_kept_end`; `glsl.rs` (invariance) | VP-VC1, VP-VC2, VP-VC3, AR-AR5, AR-AR2, VL-V1a/V1b, VL-V3, VL-V5, VL-V4, VL-V6, VL-V7 | 327 | train 4 commits 9 (K2) and 15 (LS1, LS8, LS2-vs); plan #402 `lower-vsloop` |
| **mali-train-5c** (fragment walk: textures and ints) | `nir_fs.rs`: `walk_nodes` cube arms, `cube_dir_measured`, `varying_coord_tree`, `Fs::int_lane`, `mask_op`, `operand`; `mesa_fold.rs` | TC-TC2, TC-TC1, TC-TC4, TC-TC3, FS-FR1, FS-FR3, FS-FR2, FS-FR5, FS-FR6 (I, K), IR-R4 | 230 | train 4 commits 1 (cf-dead), 10 (K4), 12 (T1); `lower-fsint`; train 3b's VT2 |
| **mali-train-5d** (not ready, after the ready ones) | varylink, `mesa_fold.rs`, fclane mechanism C, bias arm | FC-R5, FC-R6, FC-R4, FC-F2C, TC-TC2b, TC-TC5, AR-AR4 (`dynamic_*`), FS-FR4, FS-FR6 (undrawn cases) | 543 (17 + 25 + 57 + 428 + 16) plus the undrawn cases | the ready trains; each step's missing reference or design (table above) |

Case totals: 5a: 2 + 157 + 145 + 31 + 20 + 18 + 43 + 9 + 4 = **429**. 5b: 28 + 129 + 16 + 32 + 27 + 6 + 36 + 24 + 8 +
18 + 3 = **327**. 5c: 69 + 86 + 7 + 6 + 20 + 9 + 8 + 11 + 12 + 2 = **230**.
These are upper bounds, first refusals and not passes.

Why this grouping and order.
- **5a first**: the largest forecast (FC-R1 157, FC-R2 145 are the two biggest ready steps of the seven notes),
  all in `vectorise`; the three `IrIndex` fixes and the two arithmetic pair steps edit the same function, so
  they must share a train (as 5.5a said for fix C and train 4's `vectorise` steps). IR-R3 goes first because it
  is one line and byte-equal. IR-R2 is not a separate commit from the pairing it needs.
- **5b second**: VC2 (129) is the largest single vertex step, and unblocks NF3 of 3b and the `IndexedLocal`
  follow-up. VC1 goes before VC2 (VC2 needs VC1's exactness test). The vertex kept-loop steps follow
  because they read VC2 (V6) and train 4's loop commits. If the pull request is too long the cut is after AR-AR2
  (everything but the loops).
- **5c third**: the texcoord steps cannot start before train 4's T1 and `varyload-lower-1`; the int steps need
  `lower-fsint`, cf-dead and K4. TC2 goes before TC1 (note 4: cheapest, same predicate).
- **5d last**: not ready.
- **Train 4 collisions**: IR-R1 and IR-R2 are train 4's commits 6 and 4 seen from the `IrIndex` side; whoever
  lands second reconciles `refusals_pinned` of `mali_deqp_irdef`. VP-VC1..3 were proposed by the vscprod note
  as train 4's commits 9a-9c: if the train 4 owner takes them there, they leave 5b and nothing else changes.
  TC1, TC2, TC4 are what train 4's commit 12 leaves of the texcoord note; if commit 12 lands all of them, 5c starts
  at TC3.

Not decided here: that the three ready trains stay three pull requests (5a and 5c both edit `nir_fs.rs` but
different functions); the G310 = G610 check of the 15 `deqp_texcoord_*` and 16 `deqp_vsloop_*` references
(`g310-equiv-2`/`-3` lists); adding `--test mali_deqp_b -- mali_deqp_fclres::`, `mali_deqp_irdef` and the other residue tests
to the Mali family row of `tools/check.sh` (the notes call it a planner or `check.sh` item).

### 5.6b Residue steps of ctrlres, fmares, varyres, posvaryres and the unowned groups (plan #387, item `schedule-refresh-4`)

Docs only. It follows 5.6a (the numbers there stay) and, like it, does not re-decide trains 3b, 3c or 4.
**Sources.** Step list, order and dependencies: `mali-ctrlres-lowering.md` (2, 4), `mali-fmares-lowering.md` (3, 4),
`mali-varyres-lowering.md` (3, 5), `mali-posvaryres-lowering.md` (3, 5). **Cases** are the first-refusal counts of
`mali-train5-forecast.md` (its section 3 and the per-family tables 2.2-2.7, the host measure at `d207ede50`), or, where
marked "note", of the design note when the forecast groups them differently. They are upper bounds (a lifted case may
meet its next refusal). Step ids: `CT-` ctrlres (the note's steps; `CT-CR1` is its CR1), `FM-` fmares (K6/K7 cut in
a highp sub-step `h` and a lowp/mediump sub-step `m`), `VR-` varyres, `PV-` posvaryres, `VL-X` and `IR-X` the unowned
groups. Trains: `mali-train-5e` (fragment walk: control flow and varying loads) and `mali-train-5f` (vertex walk:
fma, varying stores) are new; 5a-5d are 5.6a's. `mali-train-5g` is the group of steps that are not ready.

#### Every step, with train, order and forecast

| Step | Owner (train) | Order in the train | Cases | Forecast source | Depends on | Ready |
|---|---|--:|--:|---|---|---|
| **VR-VR3** (the 8 `varyres_rnd_*` plus `varyload_basic8`, `varyload_cond36` that `81b3ce19` compiles with other words) | 5e | 1 | 12 | forecast 2.4 | `varyload-lower-1`/`81b3ce19` is already merged in 3c, so VR3 cannot go "into 3c" as the note wanted: it is 5e's first commit, and until it lands the 12 stay `DIFFERS` | ready |
| **VR-VR1a** (highp vector beside a scalar varying, `layout`) | 5e | 2 | 54 | forecast 2.4 | VR3 (same `conversion_order`/`layout`); rebases after `varyload-lower-1` | ready |
| **VR-VR1b** (scalar first) | 5e | 3 | 16 | 2.4 | VR1a | ready |
| **VR-VR1c** (three highp varyings) | 5e | 4 | 6 | 2.4 | VR1b | ready |
| **VR-VR2** (`colour_keeps_whole` through dead stores) | 5e | 5 | 3 | 2.4 | `varyload-lower-1` (reuse `overwritten_stores`) | ready |
| **CT-2 disc-forms** | 5e | 6 | 12 | 2.2 | cf-dead (train 4 commit 1); the fragment integer compare (landed). Kept in 5e, not at the end of train 4: train 4 is already long and the step needs nothing from it beyond cf-dead | ready |
| **CT-3 fs-select32** | 5e | 7 | 11 | 2.2 | cf-dead; `lower-fsint` (plan #402) and 5c's FS-FR1/FR3 (fragment integer compares) | ready |
| **CT-CR1 fs-nested-select** | 5e | 8 | 6 | 2.2 | CT-3 (same commit series, the select applied recursively) | ready |
| **CT-5 fs-mask-logic** | 5e | 9 | 7 | 2.2 | CT-3, CT-CR1 | ready |
| **CT-4 vs-nested-select** | 5f | 1 | 9 net (10 first refusals; `combined.66` meets `Arithmetic`) | 2.2 | cf-dead; intval-vs16 (done). `nir.rs`, so it is in the vertex train and not beside CT-3 | ready |
| **FM-K6a h** (const matrix column, highp) | 5f | 2 | 12 for K6 highp as a whole (K6a+b+c highp) | note (fmares 4); 2.3 has K6a 9, K6b 9, K6c 6 | K4 (train 4 commit 10), `Nir`'s catch-all arms: add after the `is_mat_term`/`is_fmod`/`is_cross`/`is_mix`/`is_reflect` arms | ready |
| **FM-K6b h** (attribute matrix column) | 5f | 3 | (in the 12) | as above | K6a h | ready |
| **FM-K6c h** (attribute times uniform matrix) | 5f | 4 | (in the 12) | as above | K6b h | ready |
| **FM-K7a h, K7b h** (`refract`, scalar `reflect`, highp) | 5f | 5 | 6 for K7 highp (note); 2.3: K7a 17, K7b 2 | note (fmares 4) | **K5 first** (train 4 commit 11; `builtin_call.rs` order; A7 for `asin`/`acos`) | ready |
| **FM-K6 m** (K6 lowp/mediump halves: `fmares_k6_const_{lowp,mediump}*`, `_dyn_{mediump,lowp}*`) | 5f | 6 | 12 | note (fmares 4) | K5's fp16 vertex arithmetic (`FMA.v2f16`), so after K5 and FM-K6 h | ready |
| **FM-K7 m** (K7 lowp/mediump: `fmares_k7_refract_mediump_vec4`, `_inv_*`, `_reflect_mediump_float`) | 5f | 7 | 13 | note (fmares 4) | K5; FM-K7 h; FM-K6 m (the fp16 arms) | ready |
| **PV-PV6** (stand-alone vertex compile keeps the `nir.rs:8766` check for builds with known reads) | 5f | 8 | 2 | posvaryres 5 | none; `basic70` then meets `ArithConstant` | ready |
| **PV-PV5** (`MAX_CONSTS` > 16 constant varying lanes; it also sizes a cache key in `backend.rs`) | 5f | 9 | 1 | posvaryres 5 | none | ready |
| **PV-PV4a** (store at the counter of an unrolled loop) | 5f | 10 | 2 | posvaryres 5 | fold of the counter on the store side; 32-bit int sum | ready |
| **PV-PV3** (dynamic store into a varying array, fp32, one mask builder) | 5f | 11 | 16 | posvaryres 5 | none (no fp16); 13 of its 16 fragment shaders meet `Arithmetic`/`FsVaryingLoad`/`ColourForm` next | ready |
| **VT3 check** (vsunif V3 narrowing and run-time read tree, `vsunif_vec_subscript`, `vsunif_tmp_array`, `DIFFERS` at the note's tip) | 5f | 12 (before PV2) | 0 new | posvaryres 3.1, 5 | not a new step: 3b's/vsunif's V3; the first commit of 5f that finds it still `DIFFERS` must land it first | check, then ready |
| **PV-PV2** (store into a local array or matrix column; replaces the array part of VT2) | 5f | 13 | 21 | posvaryres 5 | **VT3 (see below)**; reuses PV3's mask builder | ready after VT3 |
| **PV-PV1** (store into a local vector; replaces the vector part of VT2) | 5f | 14 | 15 | posvaryres 5 | **VT3**; PV2 (same fp16 `MUX` code) | ready after VT3 |
| **PV-PV4b** (loop with a uniform bound) | 5g | - | 1 | posvaryres 5 | PV4a; vertex loop steps for a uniform bound (5b VL-V3..) | not ready |
| **PV-P5** (thread-local storage, `VaryingNotFromAttribute`) | 5g | last | 1 | posvaryres 5 | storage step; stays last | not ready |
| **VL-X** (the 26 NotSupported vsloop cases the G310-based note does not list: `*_iterations.{sequence,function_call_inout}_vertex` 12, vector/matrix/array `dynamic_write_dynamic_loop_read` 10, struct `dynamic_loop_*` 4) | 5g | - | 26 | forecast 2.6 | VL-V3 and VL-V6 of 5b; they are kept loops in Mesa's terms. No reference, no step text: first step is to draw the references, then decide V3/V6 or its own step | not ready: **owner is 5b's loop owner** |
| **VR-VR1 inflow** (the 11 new `FsVaryingLoad` cases: `step.highp_float_vec{2,3}`, `refract.highp_vec{2,3}_float`, five `random.*` ones) | 5g | - | 11 | forecast 2.4 | VR1a/VR1b (the highp vector-with-scalar shapes are probably VR1's); the five `random` ones may meet other texts. No reference measured | not ready; **owner is VR1's** |
| **IR-X** (the 3 `Defect(IrIndex)` cases with no step: `discard.{function_,}static_loop_texture` 2, `uniform_api.random.99` vertex 1) | 5g | - | 3 | forecast 2.7 | none known; no design in `mali-irdef.md` | not ready: needs a root cause and a reference |

The seven `Defect(IrIndex)` cases the forecast leaves outside train 4 are 4 already placed in 5.6a (`IR-R3`: the two
`not.bvec{3,4}` in 5a; `IR-R4`: the two `scalar_conversion.*.56` in 5c) and the 3 above (`IR-X`).
The `loops` row of ctrlres (24 NotSupported) stays with train 4's loop steps and is not counted here.

#### Trains

| Train | Touches | Steps in commit order | Cases | After |
|---|---|---|--:|---|
| **mali-train-5e** (fragment walk: varying loads, control flow) | `nir_fs.rs`: `conversion_order`, `layout`, `colour_keeps_whole`, `walk_if16`, `Fs` selects | VR3, VR1a, VR1b, VR1c, VR2, CT-2, CT-3, CT-CR1, CT-5 | 12 + 54 + 16 + 6 + 3 + 12 + 11 + 6 + 7 = **127** | train 3c (merged), train 4 commit 1 (cf-dead), 5c (FS-FR1/FR3), `lower-fsint` |
| **mali-train-5f** (vertex walk: fma, nested selects, varying stores) | `nir.rs`: the catch-all `Ffma` arms, `vs_fmod`, the store at `:8693`, `:8766`; `mod.rs:2180` | CT-4, FM-K6 h (a, b, c), FM-K7 h, FM-K6 m, FM-K7 m, PV6, PV5, PV4a, PV3, (VT3), PV2, PV1 | 9 + 12 + 6 + 12 + 13 + 2 + 1 + 2 + 16 + 21 + 15 = **109** | train 4 (K4, K5, cf-dead), 5b (same `nir.rs` walk) |
| **mali-train-5g** (not ready, after the ready ones) | stores, loops, `IrIndex` | PV4b, P5, VL-X, VR1 inflow, IR-X | 1 + 1 + 26 + 11 + 3 = **42** | the ready trains; the missing references named above |

Forecasts for FM: K6 24 (K6 h 12 + K6 m 12) and K7 19 (K7 h 6 + K7 m 13); the forecast's finer cut (K6a 9, K6b 9, K6c 6, K7a 17,
K7b 2) is the same 43 cases cut by shape and is not used for the order. The ctrlres 46 = 12 + 11 + 6 + 10 + 7 (CT-2, CT-3, CT-CR1, CT-4,
CT-5), counted with CT-4's 10 first refusals; 5e/5f above use 9 net for CT-4, so 5f's total is 109 net (110 gross).

**The VT3 constraint for PV1 and PV2.** Every PV1 and PV2 reference narrows the attribute to fp16 and selects at fp16
(`V2F32_TO_V2F16`, `FMA.v2f16`, `MUX.v2i16`). Compiled at fp32 the 36 cases (PV1 15 + PV2 21) would
compile to words that are not Mesa's, which the project does not accept. **PV1 and PV2 land with or after VT3** (vsunif's V3: the
fp16 narrowing; the 10 `_dyn` reads also need its run-time read tree), never before. PV3 is fp32 throughout and does not wait. PV1-PV3
replace VT2 of 5: 52 cases (PV1 12 + PV2 21 + PV3 16 + PV4a 2 + PV4b 1 as `VaryingForm`, plus PV1's 3 `PositionLane`) against
VT2's 50 (the note: 59 cases in all with PV4-PV6 and P5). VT2 is not scheduled again: a train that still lists it lists PV1-PV3.

**Why this grouping.** 5e is the fragment half: VR1 edits `layout` and `conversion_order`, ctrlres 2/3/CR1/5 edit `walk_if16` and
the fragment select, and both need the fragment integer steps already in 5c, so one train follows 5c. 5f is the vertex half: all of
CT-4, FM-K6/K7 and PV edit `nir.rs`; K6/K7 and the PV stores add arms, so they share one train and one rebase on 5b. 5g holds every
step without a design or a reference; per the owner's rule they follow the ready trains and do not delay them. `CT-2` could end
train 4 right after cf-dead; it stays in 5e because train 4 is already long (the choice the ctrlres note left to this item). If the
pull request is too long, 5e cuts after VR2 and 5f after PV6/PV5/PV4a (the ones that need no other step).

**Not decided here.** `g310-equiv-3` has not yet checked the 54 new posvaryres references (G310 against G610); `mali_ref` does not
compare varying descriptors, so PV3's and PV4's layouts are unchecked. The line numbers are the notes' (`349f989f`, `7183f671`,
`d207ede50`) and not the tip's; each train's first commit re-runs its note's instrument. `lower-train-3` (`ae2fe717c`) edits the
same compiler files and is not rebased into this text.

### 5.6c The texmisc steps and the not-ready steps of 5d and 5g, placed (plan #387, item `schedule-refresh-5`)

Docs only; 5.6a and 5.6b above stay as they were. **Counts** are the first-refusal counts of
`mali-deqp-families.md` section 22 (host-measure-5, `34e59c8df`, HOST-ONLY); **steps** and their order are
`mali-texmiscres-lowering.md` sections 4 and 6 (its steps 1-6 are `texmisc-lower-1..6` of `mali-deqp-texmisc.md`
section 4). Line numbers in the notes (`:7885`, `:9430`, `:4333`) are the note's `f7b9a2229` and have moved; each
step's first commit finds its site by function name and re-runs the note's instrument. Case numbers are upper
bounds (a lifted case may meet its next refusal).

#### Texts at or above 100 after host-measure-5 (section 22.2)

Marked **>= 100**: `Arithmetic` 1,087, `ColourForm` 753, `FsOperandForm` 231 (no owner), `IntValue` 208,
`ArithConstant` 202, `TexCoord` 174, `FsUniform` 153, `FusedMultiplyAdd` 110. Under the line, with the texmisc
texts placed below: `TexKind` 67, `TexVertex` 62, `FragCoordMediump` 37. Placing the texmisc steps does not
change the count of texts at or above 100: they are all under it.

#### Train `mali-train-5h` (texmisc; new)

| Step | Cases | Text | Edits (file, function) | Must follow | Ready |
|---|--:|---|---|---|---|
| **texmisc-lower-1** (TV1, TV1c) | 61 | `TexVertex` | `nir.rs`: `vs_cmp_and` (the fp16 compare fold) to accept `VsTex { medium }` operands; the vertex cube sequence for a constant direction (TV1c); `tests/mali_deqp_e/mali_deqp_texmisc.rs` / `_texmiscres.rs` pins | the vertex train **IVS** and **5b** (same `nir.rs` walk; vs16 M4 is merged, TV-R3 needs vs16's uniform words, TV-R4 needs vsuarr VA1's `ivecN ==` chain: both merged) | ready |
| **texmisc-lower-2** (FC1) | 32 | `FragCoordMediump` | `nir_fs.rs`: `Fs::alu16` arms for `Fabs` (2 and 4 lanes), width 3 (a pair plus a lone lane), `lone16` accepting a narrowed `I2f`/`Ftrunc` lane, the zero-half pair for `mat4(int)`; order: `tm_fcm_int_to_float`, widths 2, 3, 4 | **5a** and **fsunires** (`nir_fs.rs`, `vectorise`/`lane_tree` and the operand code beside `alu16`); 3 bool-lane cases need `i2b` (landed) | ready |
| **texmisc-lower-3** (TK1 projection, TK2) | 28 | `TexKind` | `nir_fs.rs`: the `Tex2DProj` arm of `walk_nodes` (`FRCP.f32` of `.z`/`.w`, two `FMA.f32`, `2d.computed`); TK-P2 reads `coord_lane` sums | **5c** (`walk_nodes` cube arms, `varying_coord_tree`, TC1-TC4) and texmisc-lower-1/2 not required | ready after 5c |
| **texmisc-lower-4** (TK1 bias) | 26 | `TexKind` | `nir_fs.rs`: the `Tex2DBias` arm and `LodMode::ComputedBias` for `dim: D2` (the 8.8 pack) | texmisc-lower-3 (same arms; one look-up session with 3 and TM1) | ready after 3 |
| **TM1** | 3 | `TexKind` | `nir_fs.rs`: the bias arm of 4: a bias that folds to constant 0 is a plain `2d.computed`; `random.texture.75` also needs 3's projection of constants | with 3 and 4 | ready with 4 |
| **texmisc-lower-5** (TK3) | 7 | `TexKind` | `nir_fs.rs`: the 8.8 pack on `cube.computed_bias`; the cube sequence of a computed direction | texmisc-lower-4 and **fmaloc T1** (train 4, merged; re-check that its cube sequence is in the tree) | ready after 4 |
| **texmisc-lower-6** (FC2) | 4 | `FragCoordMediump` | `nir_fs.rs`: the uniform halves of FC-F/FC-H beside step 2's arms | texmisc-lower-2; the opform/mixprec uniform halves (3a/3c, merged) | ready after 2 |
| **TM2** | 1 | `FragCoordMediump` | `nir_fs.rs`: an `alu16` arm for `Fexp2` (per-lane fp32 `exp` kernel between `F16_TO_F32` and `V2F32_TO_V2F16`; the arith A1b kernels, train 4/5a) | texmisc-lower-2 (the zero-half pair) and 5a's fp32 transcendental kernel | ready after 2 |

Totals: 61 + 32 + 28 + 26 + 3 + 7 + 4 + 1 = **162** (TexKind 64 = 28 + 26 + 3 + 7; FragCoordMediump 37 = 32 + 4 + 1;
the note counts 67 and 37 from first refusals, three cases of TexKind sit in no step).
Two sub-trains because the walks differ: **5h-v** = texmisc-lower-1 (vertex, `nir.rs`) after IVS and 5b; **5h-f** =
texmisc-lower-2, then 3+4+TM1 as one look-up session, then 5, 6, TM2 (fragment, `nir_fs.rs`) after 5a, fsunires, 5c
and 5e (5e edits `conversion_order`/`layout` and `walk_if16`, not the texture arms, but the same file: rebase,
not wait). The two touch different files, so 5h-v can run beside 5h-f. If 5h-f is too long, cut after
texmisc-lower-4 + TM1 (57 cases); steps 5, 6 and TM2 (12) re-measure first (their cases move with every train).

#### Not-ready steps of 5d: what each lacks

| Step | Cases | Missing | Item title for the planner |
|---|--:|---|---|
| FC-R5 (const `mat * mat` fold) | 17 | **a prerequisite, not a design**: the first caller of `mesa_fold.rs` in the fragment walk (VP-VC2 of 5b or K2/K4 of train 4); 5.6b/5.6a call it ready, it can only be committed after that caller | "FC-R5: confirm `mesa_fold.rs` has a fragment caller, then lower `mat3_mul_const_mp`" |
| FC-R6 (`(lane, I2f(int expr))`) | 25 | **a prerequisite**: 5c's FS-FR1/FR5 int lanes; no reference or design missing | "FC-R6: lower `conv_form` after 5c's FS-FR1/FR5" |
| FC-R4 (`mat2`/`mat3` varying layout) | 57 | **a design**: which varylink owner and commit; vertex packing "if not Mesa's" is unmeasured | "FC-R4 design: varylink owner, commit and the measured vertex packing of `mat2`/`mat3` varyings" (`fcr4-refs` in review draws references) |
| FC-F2C (`gl_FragColor` lane residue) | 428 | **a design**: no step text, no prototype diff survives (fclane-lower-3's S3/S4/S5/S9) | "FC-F2C design: step text, order and forecast for the 428 lane-residue cases" (`fcf2c-refs` in review) |
| TC-TC2b (harness over two or more look-ups; cube array element other than the first) | 0 of this text | **a design** for `TexArrayElement` (20) and the multi-look-up harness (`gl_FragColor` lane, 40); **a reference** only for the four `texcoord_uapi_*` | "TC-TC2b: texmisc design for `TexArrayElement` and the multi-look-up harness" (`tc5-refs` in review) |
| TC-TC5 (direction shapes in the bias arm) | 16 | **a prerequisite and a reference**: texmisc-lower-4 (now placed above); then the 16 `texcoord_rnd_bias_*` all meet `TexKind` first | "TC-TC5: draw direction-in-bias references; lower after texmisc-lower-4" |
| AR-AR4 `dynamic_*` | not counted | **a reference**: `gl_ref.py` cannot bind matrix attribute columns | "AR-AR4: `gl_ref.py` matrix attribute columns, then the `dynamic_*` references" (`ar4dyn-refs` in review) |
| FS-FR4 | not counted | **a reference**: draw `random.conditionals.fragment.70` first; the step is intval-rest's | "FS-FR4: Mesa reference for `random.conditionals.fragment.70`" (`fr6u-refs`) |
| FS-FR6 undrawn | 3 | **a reference**: `struct.*nested_struct_array_dynamic_index` (two) and `trigonometric.fragment.70` | "FS-FR6: Mesa references for the three undrawn cases" (`fr6u-refs`) |

FC-R5 and FC-R6 are the only two whose gap is a train order, not a design or a reference: they can go in 5d at once after
5c (and the fold-helper caller), so 5d is **5d-ready = FC-R5, FC-R6 (42 cases) after 5c**, and the rest wait for the item
above that names it. Of the first five rows only FC-F2C (428) is large enough to keep criterion c2 from passing after the
ready trains: `ColourForm` stays at or above 100 until it has a design.

#### Not-ready steps of 5g: what each lacks

| Step | Cases | Missing | Item title for the planner |
|---|--:|---|---|
| PV-PV4b (loop with a uniform bound) | 1 | **a prerequisite**: PV4a (5f) and 5b's vertex loop steps for a uniform bound (VL-V3..); then a reference for the stored shape | "PV4b: Mesa reference for the uniform-bound loop store, after PV4a and VL-V3" |
| PV-P5 (`VaryingNotFromAttribute`, thread-local storage) | 1 | **a design**: the storage step; stays last | "P5 design: thread-local storage of a varying not from an attribute" |
| VL-X (26 NotSupported vsloop cases) | 26 | **a reference**, then a decision whether VL-V3/V6 of 5b cover them | "VL-X: Mesa references for the 26 vsloop cases, then V3/V6 or its own step" (`vlx-refs` in review) |
| VR1 inflow (11 `FsVaryingLoad`) | 11 | **a reference** (none measured); five `random.*` may meet other texts | "VR1 inflow: references for `step.highp_float_vec{2,3}`, `refract.highp_vec{2,3}_float` and the five `random.*`" (`vrinflow-refs` in review) |
| IR-X (3 `Defect(IrIndex)`) | 3 | **a root cause**, then a reference: `discard.{function_,}static_loop_texture` and `uniform_api.random.99` vertex | "IR-X: root cause of the three IrIndex cases" (`irx-refs` in review) |

5g stays after every ready train; each row becomes a step of the train that edits its file (VL-X in 5b's loop owner,
VR1 inflow in 5e, IR-X in 5a or 5c) once its item has landed.

#### For the planner

- Not placed by any step still: `FsOperandForm` 231 (no owner, up 46), `FusedMultiplyAdd` 67 cases beyond FM-K6/K7, the
  23 fragment `ArithConstant` cases, three `TexKind` cases outside texmisc steps. They are at or above 100 (`FsOperandForm`,
  `FusedMultiplyAdd`) and need steps before the 100-case line is gone.
- Train order proposal: ready trains as in 5.6a/5.6b, then 5h-v and 5h-f, then 5d-ready, then 5d/5g as their items land.
