<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): step FC-R4, the varying layout of `mat2`/`mat3` columns and of a duplicated vertex output

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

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
of a matrix attribute, while the default draw then gave a matrix one location, so an
attribute declared after it took the second column's location and Mesa's
vertex program read that column for it (see section 8). Since #25295
gl_ref.py always gives a matrix one location per column and has no such
option; the plain draw gives the same words.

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

`tests/mali_deqp_b/mali_deqp_fcr4.rs` pins them: the 20 shapes the compiler refuses are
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
(`tests/mali_deqp_b/mali_deqp_fcr4.rs`: `q_*`, vertex words ours/Mesa):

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

Superseded by section 10 (item `fcr4-design`): the steps are re-measured at
`37c926741` and renamed FC-R4a .. FC-R4f there (R4-1 = FC-R4a, R4-2 = FC-R4b,
R4-3 = FC-R4c, R4-5 = FC-R4d, R4-4 = FC-R4e + FC-R4f). The table below is kept as
`fcr4-refs` wrote it.

All steps keep every other reference byte-equal; the test list after each is
`tests/mali_deqp_b/mali_deqp_fcr4.rs` (move the references it lifts to `LOWERED`, drop their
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

Done in #25295, at the root instead: gl_ref.py binds the locations yakogl's
link gives the program (a matrix one location per column) with no option
for another numbering, and the eleven references drawn the other way were
drawn again (`deqp_constprod_fma_matmul_dynamic_vs`,
`deqp_fmaloc_fma_attrmat_vec`, `deqp_fmares_k6_dyn_{lowp_mat2_vec2,mediump_mat4_vec4}`,
`deqp_highpfs_m4_{add_lowp_float,mul_float,sub_float}`,
`deqp_irdef_mat4_float_lowp`, `deqp_irindex3_mat4_{addassign,mat4}`,
`deqp_irindex_mat4_pair_unread`; the other candidates above were not drawn
that way).

## 9. Files

- This note; `tools/mali/testdata/deqp_fcr4_*` (26 references);
  `tests/mali_deqp_b/mali_deqp_fcr4.rs`.
- Method: `tools/mali/deqp-host-measure.sh --cts <host CTS> --filter
  shaders.matrix` (and the two other filters) for the cases; the pairs from the
  `.qpa`'s `programs/`; `tools/mali/drm_shim_ref.sh run <shim> <vert> <frag>
  <out> --prim triangles --uniform-values` (`--mat-columns` then; see
  section 8), `pan_ref_diff.py
  extract <out>.trace --draw` for the words; `tools/mali/nir_refs.sh
  'deqp_fcr4_*'` for the `.nir.sha`.

## 10. FC-R4 design: owner, steps, order, forecast (item `fcr4-design`)

Plan #387 item `fcr4-design`; it answers schedule 5.6c's "FC-R4 lacks a design:
which varylink owner and commit; vertex packing if not Mesa's is unmeasured".
**Measured at `37c926741`** (the integration tip, equal to `origin/main` of the
snapshot; GitHub `main` at `901d277b7` on 2026-12-02 adds one `tools/cts/log`
commit, no compiler change). No change under `src/`; the refusal sites below
were read from a scratch copy of the tree with an `eprintln!` at each
`Err(MaliError::ColourForm)` of `nir_fs.rs` (31 sites), thrown away after the
run. The references and their first refusals are those of section 3: all 23
`REFUSED`/`DIFFERS` pins are unchanged at this tip (trains 5a and IVS moved none
of them).

### 10.1 The vertex packing, measured

Two measures, both in `tests/mali_deqp_b/mali_deqp_fcr4.rs`:

- *The vertex shader alone* (`vertex_layout_pinned`, plain compile, no
  fragment shader): `vs.position` and `vs.varying` byte-equal to Mesa's for all
  23 refused or differing references but five (below).
- *The program's vertex shader* (`linked_vertex_layout`, `#[ignore]`d measure):
  the dEQP fragment shaders are refused, so the link's vertex shader
  (`compile_vs_linked`, `mod.rs` `fragment_reads` / `link.rs`) cannot be built
  for them. It is built instead for a stand-in fragment shader that reads every
  lane of every varying as its own (the colour the widest varying's first four
  lanes, every other lane one `if (lane > 0.5) discard;`, `<` when highp). The
  dEQP fragment shaders read every lane too, so Mesa's `nir_opt_varyings`
  keeps the same lanes and the reference's `vs.varying` is the one to compare.

| reference | program's `vs.varying` ours / Mesa | equal |
|---|--:|---|
| `mat2_neg_mp`, `mat2_postinc_lp`, `mat2_mat2_div_lp`, `p_mat2_cols_mp` | 16 / 16 | yes |
| `mat2_float_add_mp`, `mat2_float_mul_lp` (`mat2` + `float`, 5 lanes) | 21 / 21 | yes |
| `vec2_mat2_mul_lp` (6 lanes) | 25 / 25 | yes |
| `mat3_mat3_mul_{mp,lp}`, `mat3_mulassign_mp`, `mat3_float_div_lp`, `mat3_addassign_hp`, `mat3_mat3_cmult_hp` (9 lanes) | 37 / 37 | yes |
| `mat3_float_mul_mp`, `p_mat3_float_mp` (10 lanes) | 42 / 42 | yes |
| `mat3_vec3_mul_mp`, `vec3_mat3_mul_mp` (12 lanes, either declaration order) | 50 / 50 | yes |

`vs.position` is equal in every row. Left out: the two `mat4` controls (the
stand-in has more ifs than the back end takes) and `p_mat3_cols_hp` (its own
fragment shader reads three lanes, so Mesa's vertex shader is compacted to them;
the pair is byte-equal as it is).

**Result: for the `mat2`/`mat3` varyings the vertex side is Mesa's, alone and as
the program's.** The fragment steps FC-R4a .. FC-R4d do not change a vertex
word, and `link.rs` (`VaryingConsts::push_equal`, `at_fragment`) and
`nir_fs.rs` `layout` stay as they are.

The five vertex shaders that are not Mesa's are all the S14a shape (a mediump
or lowp `vec4(res.x, res.y, res.x, 1.0)` or `(.., res.y)` output), alone:

| reference | `vs.varying` ours / Mesa | what differs (word diff) |
|---|--:|---|
| `q_attr_const_mp` (`vec4(a.x, a.y, a.x, 1.0)`, no arithmetic) | 12 / 16 | only the merge: Mesa stores `x` a second time (`MOV.i32 r4, u4.w1`, `SHADDX.s64`, `STORE.i32.estream.slot1 @r2`), the constant `1.0` then at the fourth record (`u5.w0`); ours merges `z` into `x` and stores `1.0` at `u4.w1` |
| `q_comp_const_mp` (`res = a * 2.0`) | 14 / 20 | the merge, and the arithmetic: Mesa `V2F32_TO_V2F16 r0, r0^, r1^`, `FADD.v2f16 r0, r0^, r0^`, `F16_TO_F32 r1, r0.h0`, `F16_TO_F32 r0, r0^.h1`; ours `FADD.f32` twice |
| `q_comp_noconst_mp` | 9 / 19 | the same arithmetic, and the merge of both `z` and `w` (it compiles: `DIFFERS`) |
| `vdup_vec2_mat2_const_lp` (`a_coords * const mat2`) | 16 / 21 | the merge, and the product: Mesa `FMA.v2f16 r1, r0.h11, u5.w1, 0x0.neg`, `FMA.v2f16 r0, r0^.h00, u6.w0, r1^`; ours four `FMA.f32` |
| `vdup_vec2_mat2_dyn_mp` (`a_coords * a_mat2`) | 18 / 27 | the merge, and the product on three converted attribute pairs (`FMA.v2f16 .h11` / `.h00` per column) |

`vdup_mat2_vec2_uni_hp` (highp) is byte-equal alone (11 / 11): Mesa merges `z`
with `x` and propagates the constant `w` as we do.

### 10.2 The refusal sites, measured

| site at `37c926741` | what refuses | references (the program's step) |
|---|---|---|
| `nir_fs.rs:13179`, `vectorise`, the operand pair of two lanes of one load that are in two different conversion pairs and match no arm (the `else` after the `varying_merged` arm) | the colour pairs `res[0][0], res[1][0]`, which reach lanes 0 and 2 of the `mat2`'s load | `mat2_float_add_mp`, `mat2_float_mul_lp`, `mat2_mat2_div_lp`, `mat2_neg_mp`, `mat2_postinc_lp`, `vec2_mat2_mul_lp`, `mat3_float_div_lp`, `mat3_float_mul_mp`, `vec3_mat3_mul_mp` (fs); `q_attr_const_mp`, `q_comp_const_mp`, `vdup_vec2_mat2_const_lp`, `vdup_vec2_mat2_dyn_mp` (vs_linked: the fragment shader compiled with the vertex shader's equal lane); fclres `mat2_add_mp`, `vec2_mat2_mul_mp`, `link_dup_mat2`; control `mat4_mat4_mul_mp` |
| `nir_fs.rs:13331`, `vectorise`, the last arm of the operand match (no varying lane pair, no uniform word, no constant arm) | an operand pair of two computed lanes of two columns (`z` of one column beside `z` of another, the highp column sums) | `mat3_mat3_mul_mp`, `mat3_mat3_mul_lp`, `mat3_mulassign_mp`, `mat3_vec3_mul_mp`, `mat3_addassign_hp`, `mat3_mat3_cmult_hp` (fs); fclres `mat3_add_hp`; control `vec4_mat4_mul_mp` |
| `nir_fs.rs:15607`, `select`, the `conv_form` check "a lane converted alone and in a pair is not referenced" | `x` read as the low half of the pair `(x, y)` and again alone beside the constant `w` (`Leaf::Mk` of the `(lane, constant)` arm) | `vdup_mat2_vec2_uni_hp` (vs_linked) |

`q_comp_noconst_mp` compiles (no fragment refusal: after the merge its colour is
the varying's own lanes) with other words (10.1).

### 10.3 The steps

Each step is one commit; it moves its references from `REFUSED`/`DIFFERS` to
`LOWERED` in `tests/mali_deqp_b/mali_deqp_fcr4.rs` (and `FS_WORDS` stays), drops their
`#[ignore]`, runs `FCR4_STEP=<id> cargo test ... --test mali_deqp_b --
mali_deqp_fcr4::step_pins --ignored` (every reference `STEPS` gives the step, byte-equal), and
keeps the regression list of section 6 byte-equal (`mali_deqp_fclres`,
`_fclane`, `_colourpair`, `_highpfs`, `_mixprec*`, `_varylink*`, `_posvary*`,
the glmark2 corpus tests). Cases are the host first-refusal cases of section 2
(`758a4bb0a`; their pins have not moved since).

| step | what (Mesa's words) | edit site | vertex side | cases | references that turn byte-equal |
|---|---|---|---|--:|---|
| **FC-R4a** | mediump/lowp `mat2` (alone, beside a `float`, `vec2 * mat2`): the operation runs on each **column's** conversion pair (nir_opt_vectorize groups the matrix's columns before the link compacts them): `FADD.v2f16 r2, r0.neg, 0x0.neg` and `r3, r1.neg` for `-v_mat2`, `FMA.v2f16 r3, r2.h11, r0.h11, 0x0.neg` / `FMA.v2f16 r0, r2.h00, r0^.h00, r3^.h00` per column of `v_coords * v_mat2`; the lane sum `res[0][1] + res[1][1]` is `FADD.v2f16 r0, r0.h11, r1.h11` (the two column results' high halves); the colour words are `MKVEC.v2i16` of halves of those results (`MKVEC.v2i16 r1, r2^.h0, r3^.h0`, `MKVEC.v2i16 r2, r0^.h0, u2.w0.h0`) | `nir_fs.rs` `vectorise`: a new arm ahead of the `13179` refusal for a pair whose two lanes are components of operations on two different aligned pairs of one load: each operation built once on its own column pair (operands `Leaf::Half { .., Swz::H01 }`, the node shared through `pr`, as `lone_node` does), the colour word a `Leaf::Pack { x, y }` of the two results' halves; `select`'s `used`/`conv_form` loop counts those column pairs as pair conversions | none (10.1) | 36 | `mat2_float_add_mp`, `mat2_float_mul_lp`, `mat2_mat2_div_lp`, `mat2_neg_mp`, `mat2_postinc_lp`, `vec2_mat2_mul_lp`; fclres `mat2_add_mp` (fclres `vec2_mat2_mul_mp` only after its redraw with `--mat-columns`, section 8) |
| **FC-R4b** | the same for mediump/lowp `mat3` (slots `.v4`, `.v4`, `.x`; beside a `float` `.v2`, beside a `vec3` `.v4`): column 1 straddles the slots and is one `MKVEC.v2i16 r5, r1.h1, r2.h0` (the existing aligned-pair-across-slots `Leaf::Lanes` arm), the lone `z` lanes are `.h00`/`.h11` halves of pair results read as both halves of an operand (`FMA.v2f16 r7, r1.h00, u3.w0.h00, r7^.h00`, `FADD.v2f16 r1, r1^.h00, r2^.h11`) and the slot-2 lane is `FADD.f32 r4.h0, r4^, 0x0.neg` | FC-R4a's arm, widened to the three-slot loads and to one half of a pair **operation's** result as both halves of an operand (`.h00`/`.h11` of a node; today a computed lane enters a pair as `Leaf::Lane` beside a constant or as a `scalar` one-lane node, read from the code, not instrumented); the `13331` arm for an operand pair of two such halves | none (10.1) | 12 | `mat3_mat3_mul_mp`, `mat3_mat3_mul_lp`, `mat3_mulassign_mp`, `mat3_vec3_mul_mp`, `vec3_mat3_mul_mp`, `mat3_float_mul_mp`, `mat3_float_div_lp` |
| **FC-R4c** | highp `mat3`: fp32 throughout (`FADD.f32` per lane, column sums `FADD.f32 r0, r0^, r3^`), three lone narrows `FADD.f32 rN.h0, rN^, 0x0.neg`, then `MKVEC.v2i16 r0, r0^.h0, r1^.h0` and `MKVEC.v2i16 r1, r2^.h0, u6.w1.h0` (the constant `1.0` an FAU half) | `vectorise`'s `13331` arm: a highp pair of two computed fp32 lanes from two columns, each narrowed alone (`lone_node`) and packed (`Leaf::Pack`), as `select_highp`'s existing narrowing does for one column | none (10.1) | 5 | `mat3_addassign_hp`, `mat3_mat3_cmult_hp`; fclres `mat3_add_hp` |
| **FC-R4d** | highp S14a fragment: the link merged `z` with `x` and propagated `w`; Mesa `LD_VAR_BUF_IMM.v2`, `V2F32_TO_V2F16 r0, r0^, r1^`, `MKVEC.v2i16 r1, r0.h0, u2.w0.h0` (`x` the pair's low half, the constant an FAU half) | `vectorise`'s `(Some((v, i)), None, _, Val::Const(c))` arm: when lane `i` is also read in a pair the colour converts whole (`pair_read`), draw `Leaf::Pack` of its `Leaf::Half { .., Swz::H00/H11 }` and the constant's half instead of `Leaf::Mk`, so `select`'s `conv_form` (`15607`) sees one pair conversion; the sibling of the `varying_merged` arm (which takes the merged lane in word 1's `w`, not `z`) | none (byte-equal alone, 11 / 11) | 4 | `vdup_mat2_vec2_uni_hp` |
| **FC-R4e** | mediump/lowp output whose value is a vector constructor (`vec4(res.x, res.y, res.x, 1.0)`): Mesa's GLSL lower_precision makes it one `f2f32` of a 4-component vector, so `deduplicate_outputs` sees four different components (section 5) and the constant is no constant to the link: four stores | `nir.rs` `walk`: the `matrix` mask (`nir.rs:10622`, today `columns(o.gl_type) > 1` and a `kept` constant lane) widened to these outputs; `lane_at` (`:10726`) then returns `None` for their lanes (no `push_equal` to `link.rs`) and the `seen` check at the `VaryingDuplicate` refusal (`:10915`, `in_matrix`) lets them through; the constant lane is stored (`kept`, `:10603`). Not for a swizzle of one vector (`deqp_varylink2_mediump_vec4_abba` stays merged) nor any highp output (`vdup_mat2_vec2_uni_hp` stays 11 / 11); the predicate is "constructor", to be confirmed against the NIR of the existing mediump vertex references (section 5) | **yes**: `q_attr_const_mp` 12 -> 16 words (the third store of `x`, measured above); every other vertex reference byte-equal | 0 alone (a prerequisite: each dEQP case of the shape also computes, FC-R4f) | `q_attr_const_mp` (a probe) |
| **FC-R4f** | the value of such an output at fp16: the attribute pairs narrowed (`V2F32_TO_V2F16`), the product/sum on pairs (`FMA.v2f16 .h11`/`.h00` per column, `FADD.v2f16`), each lane widened before its store (`F16_TO_F32 r1, r0.h0`, `F16_TO_F32 r0, r0^.h1`) | `nir.rs` vertex mediump narrowing: `vs_width16` (`:3974`) and `vs_widen` (`:3538`), the machinery of intval-vs16 M1 and of VT3 ("mediump vertex values at fp16"), extended to a mediump `vecN` tree whose result is FC-R4e's output. Step 0: draw a reference of a `uniform_{lowp,mediump}_*_vertex` S14a case (inputs uniforms; none is drawn, and uniform lanes are convergent, so the merge rule `varymerge_equal` must be checked against it) | **yes**: the four rows of 10.1 after `q_attr_const_mp` | 8 (with FC-R4e) | `q_comp_const_mp`, `q_comp_noconst_mp`, `vdup_vec2_mat2_const_lp`, `vdup_vec2_mat2_dyn_mp`; fclres `link_dup_mat2` |
| | | | | **65** | |

The two `mat4` controls (`mat4_mat4_mul_mp` at `13179`, `vec4_mat4_mul_mp` at
`13331`) are not FC-R4 cases (section 2); FC-R4a/b's arm may reach them. If one
then compiles, the step's commit moves it like the others (`STEPS` names them
`control`).

### 10.4 Owner and order

The schedule's "varylink owner" resolves, by the measures above, to two owners
and no `link.rs` edit:

- **FC-R4a, FC-R4b, FC-R4c, FC-R4d** edit `nir_fs.rs` `vectorise` and the
  `conv_form`/`used` loop of `select`. Train 5a (landed) edited the same
  `vectorise`. Train 5c edits other functions of `nir_fs.rs` (`walk_nodes`'
  cube arms, `cube_dir_measured`, `varying_coord_tree`, `Fs::int_lane`,
  `mask_op`, `operand`): no overlap, no order needed. Train 5e's VR steps edit
  the varying loads and `colour_keeps_whole`, which feed `select`'s load
  accounting that FC-R4a and FC-R4d change: **after 5e**. So they are commits
  of **mali-train-5d**, as the schedule places FC-R4, in the order FC-R5,
  FC-R6 (the schedule's), then **FC-R4a, FC-R4b, FC-R4c, FC-R4d**, then FC-F2C
  (whose order `fcf2c-steps` decides; FC-F2C's mechanism C is in `vectorise`
  too, so whichever lands second rebases on the other).
- **FC-R4e, FC-R4f** edit `nir.rs` `walk` and the vertex mediump narrowing.
  Train 5b (running) edits `nir.rs` (`Nir::alu`, `vs_reduce`, the `wide` arm,
  the kept-loop walk); train 5f edits the vertex varying stores (PV1-PV6 in
  `walk`, `MAX_CONSTS`) and checks VT3, the same fp16 vertex machinery FC-R4f
  extends: **after 5b and 5f**. They go as the last two commits of
  mali-train-5d if 5f has landed by then; otherwise they are cut from 5d into
  the first train that opens `nir.rs` after 5f. FC-R4e and FC-R4f are one pair:
  FC-R4e alone moves no dEQP case (only the probe), so they land together.

Nothing here needs the board or the G310 (the references are the G610's; their
G310 equality is `g310-equiv-5a`'s).

### 10.5 Forecast

Host first-refusal cases (section 2's 65 at `758a4bb0a`; the G310 slice counted
57): FC-R4a 36, FC-R4b 12, FC-R4c 5, FC-R4d 4, FC-R4e + FC-R4f 8. These are
ceilings: what a lifted case meets next is not measured. Floors, the dEQP
cases that are references and so must compile to Mesa's words after their
step: FC-R4a 7 (6 + fclres `mat2_add_mp`), FC-R4b 7, FC-R4c 3, FC-R4d 1,
FC-R4f 3 (2 + fclres `link_dup_mat2`): **21 of 65**. The `div` and `mul`
siblings of FC-R4a/b without a reference (other precisions, `sub`, `div_assign`)
share their reference's words up to the operation, so they are expected to
follow; the four undrawn `uniform_*` S14a cases of FC-R4f are the least
certain (step 0). `host-measure-6` re-ranks at main's tip; the step commits
should quote their own `deqp-host-measure.sh --filter shaders.matrix` count.

### 10.6 Pins added (`tests/mali_deqp_b/mali_deqp_fcr4.rs`)

- Each `#[ignore]` reason names its step (`FC-R4a: refused; ...`); `STEPS`
  maps every `REFUSED`/`DIFFERS` reference to its step or `control`, and
  `refusals_pinned` fails if one has none.
- `step_pins` (`#[ignore]`): with `FCR4_STEP=<id>`, every reference of that
  step byte-equal; the step's commit runs it.
- `linked_vertex_layout` (`#[ignore]`): the measure of 10.1 for the 17
  references of `LINKED`; FC-R4e/f and trains 5b and 5f run it to show the
  `mat2`/`mat3` packing did not move.

### 10.7 What landed (item `mali-train-5d`)

- **FC-R4d**: landed with fclres step FC-R6 (one commit, one arm of
  `vectorise`: the colour's second word a lane of the first word's pair and
  the constant alpha, drawn as the pair conversion's half beside the
  constant's). `vdup_mat2_vec2_uni_hp` is byte-equal and in `LOWERED`; its
  row left `STEPS`.
- **FC-R4a**: landed for five of its six references, in `nir_fs.rs` only
  (no vertex word moved). Four rules, each read from the references:
  1. `vectorise` (`column_lanes`): the colour's first word, a lane of each
     of two columns' operation (two IR instructions of two lanes on a
     matrix varying's lanes), is the `vec2` of the halves of each column's
     own operation, built by `lane_tree`; a column's negation is its own
     pair operation (`FADD.v2f16 r2, r0.neg, 0x0.neg`), read by the word,
     while the scalar sum of the other lanes keeps the negations as source
     modifiers.
  2. `scalar_pair` takes `ffma` trees: the two dot products of `vec2 *
     mat2` are each one lane.
  3. `mates` shares two lanes of a matrix varying only in one aligned pair
     of its packed components (`alu_srcs_equal`'s `swizzle[0] & ~1`), so
     the y lanes of two columns (lanes 1 and 3) are two operations. Other
     loads keep the by-load rule their references pin (tightening it for
     every load moves `deqp_varyload_basic33` and `deqp_varyres_rnd_swz47`,
     tried here).
  4. `select` puts a load of a slot that holds matrix lanes first, in slot
     order (the matrix's `f2fmp` stands where `main` starts): `vec2_mat2_mul_lp`
     loads the matrix (0x0) before `v_coords` (0x10).

  Byte-equal: `mat2_float_add_mp`, `mat2_float_mul_lp`, `mat2_mat2_div_lp`,
  `mat2_neg_mp`, `vec2_mat2_mul_lp`; fclres `mat2_add_mp` and
  `vec2_mat2_mul_mp` (its draw without `--mat-columns` does not differ);
  `deqp_cfdead_rl_mat2_sub`; `deqp_res_algebraic_rewrite_div_dynamic_lowp_mat2`
  and its shape pair; and `mat3_float_mul_mp` of FC-R4b (rule 3 alone).
  `deqp_constres_sf_mul_dynamic_mediump_mat2` compiled with a byte-equal
  fragment program and differed in `vs.varying` only, the reference's missing
  `--mat-columns` (section 8): the train drew it again with `--mat-columns`
  (section 9's commands on a Mesa 26.2.1 drm-shim build, which reproduce
  `deqp_fcr4_mat2_float_mul_lp.expect.json` byte for byte; only `vs.varying`
  moved, 20 to 21 words, the float attribute's own `LD_ATTR_IMM`), and it is
  byte-equal in every region (`tests/mali_deqp_b/mali_deqp_constres.rs` `LOWERED`).
  `deqp_highpfs_m4_mul_float` moved from `Defect(LaneCycle)` to
  the operand-form text (rule 3).
  **Left refused: `mat2_postinc_lp`** (and with it the pre/post increment
  and decrement cases): Mesa converts column 1 before column 0, adds 1.0 to
  each column pair, and adds the two colour vectors as words (`FADD.v2f16
  r2, r3^, r2^` of `MKVEC.v2i16 r3, r3^.h0, u2.w0.h0` and `U16_TO_U32 r2,
  r4^.h0`); the operand pair `(v_mat2[0][0], v_mat2[1][0])` of that vector
  sum still stops at `vectorise`'s two-lanes-of-one-load refusal. `STEPS`
  keeps it under FC-R4a.
- **FC-R4b**: landed for the `mat3` beside a `float` or a `vec3` (four of
  its seven references), in `nir_fs.rs` only:
  1. `Fs::pair_lane`: a `vec3` operation of the colour's own product chain
     on a matrix varying's column has no fourth lane (the front end makes
     it four wide, the last undefined), so x and y are one pair operation
     and z its own;
  2. `select` orders such operations of one key by IR instruction
     (`Pairs::org`, `column_origin`), each instruction's pair then its lane,
     as `nir_lower_alu_width` leaves them (`mat3_vec3_mul_mp`);
  3. `scalar_pair` takes a dot product's chain of three lanes
     (`dot_chain`: two `ffma`s of one instruction are no vector lanes), so
     `vec3 * mat3` is three chains of one lane each;
  4. `conversion_order`: a slot with matrix lanes is converted at its
     load, not at each variable's first reader (`vec3_mat3_mul_mp`'s third
     slot);
  5. `divided_pair` takes the factored sum of the columns by a divisor's
     reciprocal (`mat3_float_div_lp`).

  Byte-equal: `mat3_float_div_lp`, `mat3_vec3_mul_mp`, `vec3_mat3_mul_mp`
  (and `mat3_float_mul_mp` since FC-R4a);
  `deqp_constres_sf_div_dynamic_mediump_mat3`.
  **Left refused, same text: `mat3_mat3_mul_mp`, `mat3_mat3_mul_lp`,
  `mat3_mulassign_mp`.** With rule 1 widened to their chains they compile
  to 36 words against Mesa's 32: Mesa fuses the sum of the three columns
  into the chains (each later column's first product is an `FMA.v2f16`
  whose addend is the sum so far: `FMA.v2f16 r6, r5, u2.w0.h11, r6^`), and
  the walk keeps three chains and two `FADD.v2f16`. That needs the
  reassociation of a sum of `ffma` chains in the walk (`Fs::reassoc_last`'s
  rule over a whole chain), not a colour arm; rule 1 is limited to the
  colour's own chain so they stay refused. The `mat4` control
  `vec4_mat4_mul_mp` has the same fusion over two dot products of four
  lanes (`dot_chain` takes three lanes only) and stays refused too.
