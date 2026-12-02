<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): step FC-R4, the varying layout of `mat2`/`mat3` columns and of a duplicated vertex output

**HOST-ONLY design.** Plan #387 item `fcr4-refs` (issue #7, ROADMAP stage 5).
No change under `src/` is part of it. It makes step FC-R4 of
[`mali-fclres-lowering.md`](mali-fclres-lowering.md) (section 5, step 5; schedule
[`mali-lowering-schedule.md`](mali-lowering-schedule.md) 5.6a, train 5d) ready: the
schedule marked it "not ready: edits the varylink code, no step says which owner
or commit; vertex packing 'if not Mesa's' unmeasured". All counts are host
first-refusal counts (`deqp-gles2` against the Mali C pair, never a render
verdict). The G310 needs no separate work
([`mali-g310-vs-g610.md`](mali-g310-vs-g610.md)); the references are the G610
drm-shim's, and their G310 equality is **not** yet rechecked (see section 7).

## 1. Result in five lines

1. FC-R4 is **65** host first-refusal cases at `758a4bb0a` (the schedule's 57 is
   the G310 slice count, the forecast's 45 the 2026-11-26 tip's), all
   `dEQP-GLES2.functional.shaders.matrix.*`; none of the `random` or
   `fragment_ops.interaction` cases the earlier forecast counted is one.
2. **The varying packing is already Mesa's, on both sides.** The vertex shader
   of every `mat2`/`mat3` shape, compiled alone, is byte-equal to Mesa's
   `vs.position` and `vs.varying` (all 17 matrix-fragment references, with or
   without a scalar/`vec3` varying beside the matrix), and three constructed
   probes whose colour reads each lane as its own compile and are byte-equal as
   pairs (`p_mat2_cols_mp`, `p_mat3_cols_hp`, `p_mat3_float_mp`): the slot
   layout the fragment shader loads is Mesa's. So the step does **not** edit
   `link.rs`, `generic_layout` or `nir::fill`.
3. The refusal of the 53 matrix-fragment cases is in the **colour's operand
   arms** of `nir_fs.rs` `vectorise` (the shapes of `mali-fclres-lowering.md`
   S2 and S11b), not in the layout.
4. The 12 `*_vertex` cases (S14a) are a **vertex-side** decision in `nir.rs`:
   for a mediump/lowp `vec4` output that stores one value in two lanes
   (`vec4(res.x, res.y, res.x, 1.0)`) Mesa keeps both lanes; we merge them
   (8 cases). For highp Mesa merges, as we do, and the fragment shader meets
   the merged lane (4 cases).
5. The schedule's "varylink owners" resolve to: `nir.rs` (the vertex walk's
   `lane_at`/`seen` rule, one step) and `nir_fs.rs` (`vectorise`, three
   steps). `link.rs` is a reader (`VaryingConsts::push_equal`,
   `at_fragment`), not an owner.

## 2. The cases (measured)

`tools/mali/deqp-host-measure.sh --filter shaders.matrix`, `shaders.random`
and `fragment_ops.interaction` at the integration tip `758a4bb0a` (CTS
`93bca01`, 527 + 1,767 + the interaction cases; every case whose first
refusal is the `ColourForm` text, with the varying declarations of its
program read from the `.qpa`):

| shape | precision | cases | dEQP cases (`shaders.matrix.`) |
|---|---|--:|---|
| fragment, one `mat2` varying | lowp 14, mediump 14 | 28 | `add/sub/div/matrixcompmult.dynamic_*_mat2_mat2_fragment`, `add_assign/sub_assign/div_assign`, `negation`, `pre/post_increment/decrement`, `unary_addition` `.dynamic_*_mat2_fragment` |
| `mat2` + `float` varying | lowp 3, mediump 3 | 6 | `add/sub/mul.dynamic_*_mat2_float_fragment` |
| `mat2` + `vec2` | lowp 1, mediump 1 | 2 | `mul.dynamic_*_vec2_mat2_fragment` |
| fragment, one `mat3` varying | highp 5, lowp 3, mediump 3 | 11 | `add/sub/matrixcompmult.dynamic_highp_mat3_mat3`, `add_assign/sub_assign.dynamic_highp_mat3`, `mul.dynamic_{lowp,mediump}_mat3_mat3`, `mul_assign.dynamic_*_mat3` |
| `mat3` + `float` | lowp 1, mediump 1 | 2 | `div/mul.dynamic_*_mat3_float_fragment` |
| `mat3` + `vec3` | lowp 2, mediump 2 | 4 | `mul.dynamic_*_mat3_vec3_fragment`, `mul.dynamic_*_vec3_mat3_fragment` |
| vertex `v_color = vec4(res.x, res.y, res.x, 1.0)` (S14a) | lowp 4, mediump 4, highp 4 | 12 | `mul.{const,dynamic,uniform}_*_{mat2_vec2,vec2_mat2}_vertex` |
| **total** | | **65** | |

Not FC-R4 though it looks like it: the six `mat4` cases (`mul.dynamic_*_mat4_mat4/vec4_mat4_fragment`,
`mul_assign.dynamic_*_mat4`): a `mat4` is four whole `v4` slots, nothing is
packed; their first refusal is the same text for another reason (reference
`deqp_fcr4_mat4_mat4_mul_mp`, 56 words, and `vec4_mat4_mul_mp`, 37, are the
controls). The counts are first-refusal counts: what each case meets after the
step is not measured (the same rule as `mali-train5-forecast.md`).

## 3. The references (`tools/mali/testdata/deqp_fcr4_*`, 26)

Same file set as the other `*res` references (`.vert`, `.frag`, `.expect.json`,
the `.license` pairs and the `.nir.sha`); every dEQP pair verbatim from the
`.qpa`. **Drawn with `--mat-columns`** (`drm_shim_ref.sh run ... --uniform-values
--mat-columns`, then `pan_ref_diff.py extract --draw`): dEQP enables every column
of a matrix attribute, while the default draw gives a matrix one location, so an
attribute declared after it takes the second column's location and Mesa's
vertex program reads that column for it (see section 8). `deqp_ref.sh` has
no option for this.

| reference | shape | fs words |
|---|---|--:|
| `mat2_float_add_mp`, `mat2_float_mul_lp` | `mat2` with a `float` varying | 14, 17 |
| `mat2_neg_mp`, `mat2_postinc_lp` | unary on one `mat2` | 14, 18 |
| `mat2_mat2_div_lp` | `mat2 / mat2`-shape, lowp | 18 |
| `vec2_mat2_mul_lp` | `vec2 * mat2` in the fragment shader | 17 |
| `mat3_mat3_mul_mp`, `_lp`, `mat3_mulassign_mp` | `mat3` product | 32 |
| `mat3_vec3_mul_mp`, `vec3_mat3_mul_mp` | `mat3` with a `vec3` varying (12 lanes) | 21, 24 |
| `mat3_float_mul_mp`, `mat3_float_div_lp` | `mat3` with a `float` (10 lanes) | 20, 21 |
| `mat3_mat3_cmult_hp`, `mat3_addassign_hp` | highp `mat3` | 21, 27 |
| `mat4_mat4_mul_mp`, `vec4_mat4_mul_mp` | controls, no packing | 56, 37 |
| `vdup_vec2_mat2_dyn_mp`, `vdup_vec2_mat2_const_lp` | S14a vertex, mediump / lowp | 7, 7 |
| `vdup_mat2_vec2_uni_hp` | S14a vertex, highp | 7 |
| `q_attr_const_mp`, `q_comp_const_mp`, `q_comp_noconst_mp` | constructed vertex probes (section 5) | 7 each |
| `p_mat2_cols_mp`, `p_mat3_cols_hp`, `p_mat3_float_mp` | constructed fragment probes (section 4) | 7, 8, 12 |

`tests/mali_deqp_fcr4.rs` pins them: the 20 shapes the compiler refuses are
`#[ignore]`d `assert_matches` tests, `refusals_pinned` holds each whole refusal
text (all `ColourForm`; the S14a ones at the link's `compile_vs_linked`, the
others at `glCompileShader`), the three `p_*` probes are byte-equal today,
`q_comp_noconst_mp` compiles with other words, `references_parse` pins the
fragment word counts, and `vertex_layout_pinned` pins section 4's claim (the
vertex shader compiled alone against `vs.position`/`vs.varying`, with the five
known exceptions listed with both word counts).

## 4. What Mesa 26.2.1 does, and who owns it today

**The packing.** Mesa's link packs a `matN` varying's columns into consecutive
scalar slots (`lower_packed_varyings`) and `compact_varyings`
(`nir_opt_varyings.c:5491-5560`) keeps the lanes read: `mat2` is one
`LD_VAR_BUF_IMM.f32.slot0.v4`, two `V2F32_TO_V2F16` conversions of its lane
pairs (columns 0 and 1 in lanes 0,1 / 2,3), `mat3` is `.v4`, `.v4`, `.x`
(`mat3_add_hp`: indexes 0x0, 0x10, 0x20), `mat3` + `float` is the same ten
lanes (`v4`, `v4`, `v2`), `mat3` + `vec3` twelve (three `v4`).

**Who owns it, measured.**

- *The fragment layout:* `nir_fs.rs` `layout` (declaration order or the vertex
  shader's `VaryingOrder`, then `generic_layout` and `nir::fill`/`runs` for the
  scalar slots and their load runs). Measured equal to Mesa's: the probes
  `p_mat2_cols_mp` (`vec4(v_mat2[0], v_mat2[1])`, 7 words), `p_mat3_cols_hp`
  (8) and `p_mat3_float_mp` (12; `mat3` read on its diagonal, plus `v_coords`)
  compile and are byte-equal, vertex and fragment. Plain reads of lanes of both
  columns (`vec4(v_mat2[0].x, v_mat2[1].x, 0.0, 1.0)` and four other
  combinations, tried ad hoc) compile too.
- *The vertex layout:* the vertex walk of `nir.rs` (`fill`, `runs`, the
  `kept`/`matrix` rule at the "columns of a mediump matrix varying stored with
  a constant lane" comment, `lane_at` and `seen` with `VaryingDuplicate`). For
  all 17 refused matrix-fragment references (26 minus the three `p_*`, the three
  `vdup_*` and the three `q_*` references) the vertex shader compiled alone has the same `vs.position`
  and `vs.varying` words as Mesa's, to the byte. (An earlier draw without
  `--mat-columns` made four of them look different; that was the aliased
  attribute, section 8.)
- *The refusal itself:* the colour's operand arms in `nir_fs.rs` `vectorise`
  (the `match (f.input_lane(a), f.input_lane(b), a, b)` arm, whose
  `Leaf::Lanes` arms need one varying with `whole` or a mediump `vec3`'s odd
  lanes, and whose last arm is `Err(MaliError::ColourForm)`): Mesa vectorises
  the operation on the **converted lane pairs** (`FADD.v2f16 r0, r0^, u2.w0`
  per pair; then `FADD.v2f16 r2, r0.h11, r1.h11` for `res[0][1] + res[1][1]`,
  and the colour assembled by `MKVEC.v2i16 r0, r0^.h0, r1^.h0` /
  `MKVEC.v2i16 r1, r2^.h0, u3.w0.h0`), while our walk pairs the colour's lanes
  (`res[0][0], res[1][0]`: one lane of each of two columns' conversion
  pairs). This is read from the code and the Mesa words, not instrumented
  (no `src/` change here): the refusal site of the 53 is the arm named, to be
  confirmed by the first commit of step R4-1.
- *`link.rs`:* `VaryingConsts::push_equal`/`at_fragment` carry the vertex
  shader's equal lanes to the fragment shader (`EQUAL_LANE`); it decides
  nothing about packing. Only R4-4/R4-5 below touch what it is given.

**S14a (the 12 vertex cases).** `v_color = vec4(res.x, res.y, res.x, 1.0)`:

- highp (4): Mesa merges `x` and `z` (the vertex words `vs.varying` 11, two
  stores of `res.x`/`res.y`, the constant `w` propagated); the fragment shader is
  `LD_VAR_BUF_IMM.v2`, `V2F32_TO_V2F16 r0, r0^, r1^`, `MKVEC.v2i16 r1, r0.h0,
  u2.w0.h0` (z the low half of the first pair, w the constant): the vertex
  words are ours, the fragment arm "its `w` the lane the link merged with `x`"
  (`deqp_fclane_varying_merged`) exists for lane 3, not for lane 2.
- mediump and lowp (8): Mesa **keeps both lanes**: `vs.varying` 21 words
  (`const_lp`) / 27 (`dyn_mp`), four stores (`STORE ... @r1` twice, the second
  at offset 8), the fragment shader `LD_VAR .v4`, two pair conversions,
  `ATEST r1.h1`, `BLEND` (7 words, as `link_dup_mat2`). Our vertex shader
  merges the lane (`lane_at` returns the same key for `x` and `z`): 16 / 18
  words, and the link then hands the fragment shader a merged lane that no arm
  takes.

## 5. The vertex rule (what Mesa merges, what it does not)

Three constructed probes, drawn like the rest, vary the S14a shape
(`tests/mali_deqp_fcr4.rs`: `q_*`, vertex words ours/Mesa):

| probe | vertex | ours / Mesa | Mesa merges? |
|---|---|--|---|
| `q_attr_const_mp` | `vec4(a.x, a.y, a.x, 1.0)` of a mediump attribute | 12 / 16 | no |
| `q_comp_const_mp` | `res = a * 2.0; vec4(res.x, res.y, res.x, 1.0)` | 14 / 20 | no |
| `q_comp_noconst_mp` | `vec4(res.x, res.y, res.x, res.y)` | 9 / 19 | no |
| `deqp_varylink2_mediump_vec4_abba` (existing) | `out0 = in0.abba` (a **swizzle** of a mediump attribute) | equal | **yes** |
| `vdup_mat2_vec2_uni_hp` (highp) | `vec4(res.x, res.y, res.x, 1.0)` | 11 / 11 | yes |

Mesa's NIR shows why: the GLSL front end's precision lowering converts the
stored `vec4` as **one** `f2f32` of 4 components (`32x4 %55 = f2f32 %54` in the
`NIR_DEBUG=print_vs` stream of `vdup_vec2_mat2_const_lp`), so the link's
`deduplicate_outputs` (`nir_opt_varyings.c:3253`, which compares
`nir_scalar_resolved` values) sees four different components of one
conversion, never two equal values. The existing rule in `nir.rs`
(`matrix`: "each column is one `f2f32` of a vector to the link, whose lanes it
resolves to the conversion's components, so none of them equals another"), now
limited to a matrix column with a kept constant lane, is the same cause. The
swizzle (`abba`) is the shape Mesa **does** merge, so the new rule is about how
the output value was built, not about its type: a mediump `vecN` output
assigned from a constructor (`vec4(...)` of scalars) takes no part in
`deduplicate_outputs`; a mediump output assigned a swizzle of one vector, or any
highp output, does. The three probes show the constant lane is not needed; they do
not separate "constructor" from other builders (a `vec4` returned by a
function, a `mix`): the first commit of R4-4 must read the NIR of the existing
mediump references (`deqp_varylink*`, `varymerge_*`, `deqp_mixprec*`) before it
widens the `matrix` predicate, and keep them byte-equal.

## 6. Ordered steps, with case counts

All steps keep every other reference byte-equal; the test list after each is
`tests/mali_deqp_fcr4.rs` (move the references it lifts to `LOWERED`, drop their
`#[ignore]`, update `FS_WORDS`/`REFUSED`, the same commit), `mali_deqp_fclres`,
`mali_deqp_fclane`, `mali_deqp_colourpair`, `mali_deqp_highpfs`,
`mali_deqp_mixprec*`, `mali_deqp_varylink*`, `mali_deqp_posvary*` and the
glmark2 corpus tests (the second design's risk list).

| step | what | file / function | cases | references that turn byte-equal | needs |
|---|---|--:|--:|---|---|
| **R4-1** | mediump/lowp `mat2` fragment: the operation on the conversion pairs of two columns, the colour's lanes read back from their halves | `nir_fs.rs` `vectorise` operand arms (`Leaf::Lanes` for a load run that is not `whole`) and the pair graph's `MKVEC` word | 36 | `mat2_*` (6), `vec2_mat2_mul_lp`, fclres `mat2_add_mp`, `vec2_mat2_mul_mp` | `mali-train-5a` landed (same function: FC-R1..FC-R3) |
| **R4-2** | the same for mediump/lowp `mat3` with and without a `float`/`vec3` varying (the three-slot load `v4`,`v4`,`x` / `v4`,`v4`,`v4`) | the same arms | 12 | `mat3_mat3_mul_{mp,lp}`, `mat3_mulassign_mp`, `mat3_vec3_mul_mp`, `vec3_mat3_mul_mp`, `mat3_float_{mul_mp,div_lp}` | R4-1 |
| **R4-3** | highp `mat3`: nine fp32 adds, six column sums, three lone narrows, two `MKVEC` (mechanism A's F1 is in; only the operand arm of the second column read is new) | the same arms, fp32 arm | 5 | `mat3_mat3_cmult_hp`, `mat3_addassign_hp`, fclres `mat3_add_hp` | R4-1 |
| **R4-4** | do not merge the equal lanes of a mediump/lowp constructed `vecN` output | `nir.rs` vertex walk: `lane_at` (and the `seen` check at the `VaryingDuplicate` refusal, which must not fire for them) | 8 | `vdup_vec2_mat2_dyn_mp`, `vdup_vec2_mat2_const_lp`, `q_attr_const_mp`, `q_comp_const_mp`, (`q_comp_noconst_mp` needs the mediump arithmetic of V3, not this step), fclres `link_dup_mat2` | the train that holds `nir.rs` (`mali-train-ivs` first); the vertex references of the varylink families stay byte-equal |
| **R4-5** | highp S14a: the fragment colour `(x, y, x, 1.0)` of a varying whose `z` the link merged with `x` | `nir_fs.rs` `vectorise`, the `varying_merged` arm (lane 2 beside a constant lane 3) | 4 | `vdup_mat2_vec2_uni_hp` | `mali-train-5a`; may go with R4-1 |
| | | | **65** | | |

R4-1 is the large step; R4-2 and R4-3 are the same arms with the three-slot
loads and the fp32 path, and cost little once R4-1 landed. R4-4 and R4-5 are the
only steps that move vertex bytes (R4-4: only for the mediump/lowp constructors
it is limited to). The fragment steps go in the first train that opens
`nir_fs.rs` after `mali-train-5a`; R4-4 in a train that opens `nir.rs` after
`mali-train-ivs`. None needs the board or the G310.

**Forecast.** Up to 65 first-refusal cases; the unmeasured part is what each
meets next (for the 36 of R4-1: the `div` and `mul` cases may meet a
reciprocal or a `mat * float` product the arith family owns; the references
pin the first refusal only, so treat 65 as the ceiling).

## 7. What was not done

- No compiler change, nothing in `tools/check.sh`.
- The G310 equality of the 26 new references is not rechecked
  (`tools/mali/g310_check.sh deqp_fcr4_*`, a `g310-equiv` item's job); the
  `.expect.json` files are the G610's.
- The `random` and `interaction` first-refusal cases of the earlier forecast's
  R4 line (3 + 1) were not found: none of their fragment shaders reads a
  matrix varying, and no vertex shader writes `vec4(a, b, a, ...)` of the S14a
  kind (they are `fclres` shapes of another step).

## 8. Finding for the other references: `--mat-columns`

`deqp_ref.sh` draws through `drm_shim_ref.sh run` without `--mat-columns`, so
a vertex shader that declares a **matrix attribute and another attribute**
gets Mesa's vertex program for the aliased attribute location (one
`LD_ATTR_IMM` fewer, `STORE ... @r4` of the matrix's lane): the references
whose `vs.varying` is then not what dEQP draws. `deqp_fclane_mat_cols_sum` and
`_mat_elem_pairs` were drawn again for this (`mali-deqp-fclane.md` 7.2); the
others that declare a matrix attribute with two or more other attributes and
were not (candidates, **not verified** one by one): `deqp_constprod_fma_matmul_dynamic_vs`,
`deqp_constres_sf_mul_dynamic_mediump_mat2`, `deqp_fclane_mat_vec_lanes`,
`deqp_fclres_vec2_mat2_mul_mp`, `deqp_fmaloc_fma_attrmat_vec`,
`deqp_fmares_k6_dyn_lowp_mat2_vec2`, `deqp_fmares_k6_dyn_mediump_mat4_vec4`,
`deqp_highpfs_m4_{add_lowp_float,mul_float,sub_float}`, `deqp_irdef_mat4_float_lowp`,
`deqp_irindex3_mat4_{addassign,mat4}`, `deqp_irindex_mat4_pair_unread`. A
`tools/mali/deqp_ref.sh --mat-columns` option is the fix for the tool; the
references' redraw belongs to each owner.

## 9. Files

- This note; `tools/mali/testdata/deqp_fcr4_*` (26 references);
  `tests/mali_deqp_fcr4.rs`.
- Method: `tools/mali/deqp-host-measure.sh --cts <host CTS> --filter
  shaders.matrix` (and the two other filters) for the cases; the pairs from the
  `.qpa`'s `programs/`; `tools/mali/drm_shim_ref.sh run <shim> <vert> <frag>
  <out> --prim triangles --uniform-values --mat-columns`, `pan_ref_diff.py
  extract <out>.trace --draw` for the words; `tools/mali/nir_refs.sh
  'deqp_fcr4_*'` for the `.nir.sha`.
