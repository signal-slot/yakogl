<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): `Defect(IrIndex)` in dEQP-GLES2: shapes, sites, root causes, Mesa references

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01861b0e3ef3c387027a9791e6d065f900c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**HOST-ONLY.** Plan #387 item `irindex-ref` (issue #7, ROADMAP stage 5): the
reference-and-triage half of `irindex-fix`. No compiler change. Every case
count in this note comes from `deqp-gles2` run on a host against the Mali
back end's C pair on the Linux OSAL (`tools/mali/deqp-host-measure.sh`;
method and limits in `mali-deqp-families.md` sections 1 to 3). What is real
is each shader's compile and link outcome and our info log, never a render
verdict. A board status quoted here is the NanoPC-T6's own, from the
committed slices.

The text: `Valhall back end defect: an invariant of the pipeline did not hold
(IrIndex)` (`MaliError::Defect(Defect::IrIndex)`,
`src/shaderc/online/mali/mod.rs`). It is not a refusal by name. The back end
looked up an IR value, a varying lane, a load or an encoding that an earlier
pass should have made, and did not find it. `mali-deqp-families.md` section
18 counted it as the first refusal of 187 must-pass cases at `9ac31f30`. It
suspected the `FsPrecision::of` re-parse (`mod.rs:1071`) and a regression
from intval step 1 (`ab9cde96`). The re-parse is **not** the site: none of
the 187 fire there. Five sites fire, with eight distinct causes (section 2).

## 1. Method

- Tip `3497799a`. CTS VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`
  (`tools/cts/deps.toml`) with `cts-yakogl-target.patch`, in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS`.
- Measure (4 cores, `deqp-gles2` and the library built once under
  `build/host-deqp-mali/`):

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS" \
    --out "$PWD/build/measure" --jobs 3 --chunk 100
```

  It runs the 10,597 refused cases of the four committed slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608`. 6,132 have a host
  refusal at `3497799a` (6,196 at `9ac31f30`). All 10,597 began; 106
  processes exited 1 and 2 exited 139, the same as section 18.
  **187 cases have `Defect(IrIndex)` as their first refusal**: 185 directly
  in the fragment shader, 2 through a program link (`link error: the vertex
  shader for the program's fragment shader: ...`, the same fragment
  defect). That is the same count as at `9ac31f30`. All 187 are board
  `Fail`. 152 of them were board `intval` cases.
- Site and cause: each case's pair (`src/<case>.vert|.frag` of the measure)
  was compiled through `tests/mali_ref`'s `compile_pair` in a scratch copy
  of the tip (not committed). In that copy every `Defect::IrIndex`
  construction prints its `file:line` and a backtrace of the
  `shaderc/online/mali` frames. The eager `let defect = ...` sites were made
  lazy, and `eprintln` was added at the callers to print the looked-up
  lane, load or `(op, bits, width)`. All 187 reproduce the defect there.
  Line numbers in this note are those of `3497799a`.
- Regression check: the same 187 pairs were compiled at `ab9cde96^`
  (`cd758914`) and at each of the 22 commits under
  `src/shaderc/online/mali/` from `ab9cde96` to the tip (first parent),
  each in a scratch worktree. The "Reached at" column below is the first
  commit at which a case meets `Defect(IrIndex)`, and "Before" is its first
  refusal one commit earlier. At `ab9cde96^` 185 of the 187 are refused by
  name and 2 already meet `Defect(IrIndex)`. **None compiled at
  `ab9cde96^`.** At `ab9cde96`, 160 meet the defect and 6 compile; at
  `0fd576ea` 182; at `56bed483` all 187.
- References: Mesa 26.2.1's drm-shim, built the documented way into
  `$CONNECTED_DEPS_DIR/mesa-shim`
  (`tools/mali/drm_shim_ref.sh build "$CONNECTED_DEPS_DIR/downloads/mesa-26.2.1.tar.xz" "$CONNECTED_DEPS_DIR/mesa-shim"`).
  Each reference is the representative case's pair, verbatim from the
  measure. The vertex shader is the case's own. Each was drawn with:

```sh
MESA_SHIM_WORK="$CONNECTED_DEPS_DIR/mesa-shim" tools/mali/deqp_ref.sh \
    <case>.vert <case>.frag tools/mali/testdata/deqp_irindex_<shape> --instrument shim
```

  The G310 needs no separate reference (`mali-g310-vs-g610.md`).
- `tests/mali_deqp_c/mali_deqp_irindex.rs` pins the nine references. At the tip all nine
  meet exactly `Defect(IrIndex)` (`refusals_pinned`, not ignored), and each
  byte-compare is `#[ignore]`d with its site and cause.

## 2. The shapes

`Ref` is `tools/mali/testdata/deqp_irindex_<ref>.*`, and its pair is the
representative case. The counts are first-refusal cases at `3497799a`. They
sum to **187** (64 + 60 + 18 + 15 + 10 + 6 + 6 + 5 + 3).

| Ref | Cases | dEQP groups | Board (status/family) | Site (`3497799a`) | Reached at (before) |
|---|--:|---|---|---|---|
| `pair_hi_unread` | 64 | shaders.swizzles.vector_swizzles 48, shaders.conversions.vector_to_scalar 12, shaders.conversions.vector_to_vector 4 | Fail/intval 64 | `nir_fs.rs:8146` (`index`) from `src32` `:10689`, in `select_highp` `:12174` | `ab9cde96` (IntValue) 64 |
| `pair_lo_unread` | 60 | shaders.swizzles.vector_swizzles 60 | Fail/intval 60 | `nir_fs.rs:8146` (`index`) from `load_lane` `:10484`, in `select_highp`'s load-block walk `:11872` | `ab9cde96` (IntValue) 60 |
| `load_mat3` | 18 | shaders.conversions.matrix_combine 7, matrix_to_matrix 6, scalar_to_matrix 3, shaders.functions.datatypes 1, shaders.linkage 1 | Fail: FRAGCOLOR_LANE 9, ARITH 6, varylink 2, intval 1 | `nir_fs.rs:10690` (`src32`, `lv.raw` of the load) in `select_highp` `:12174` | `ab9cde96` (ColourForm) 13; `56bed483` (Arithmetic, the vertex shader's) 5 |
| `b2f16_pair` | 15 | shaders.conversions.vector_to_vector 5, matrix_combine 4, vector_combine 4, shaders.operator.bool_compare.not 2 | Fail/intval 15 | `emit.rs:487` (`emit`'s fall-through) from `select_highp` `:12247` | `ab9cde96` (IntValue 13, ColourForm 2) |
| `mat4_pair_unread` | 10 | shaders.matrix.add, sub, mul, post_increment, post_decrement: 2 each (`dynamic_{lowp,mediump}_mat4*`) | Fail: FRAGCOLOR_LANE 6, constop 4 | `nir_fs.rs:8146` (`index`) from `vectorise` `:8713` (`lane_tree` `:9353`) | `0fd576ea` (ColourForm 6, ConstantFold 4) |
| `load_vec3_cmp` | 6 | shaders.operator.float_compare.{equal, greaterThan, greaterThanEqual, lessThan, lessThanEqual}.highp_vec3_fragment, binary_operator.equal.highp_vec3_fragment | Fail/intval 6 | `nir_fs.rs:10690` (as `load_mat3`) | `ab9cde96` (ColourForm) 6 |
| `val16_abs_fold` | 6 | shaders.functions.datatypes 2, shaders.preprocessor.basic 2, shaders.preprocessor.predefined_macros 2 | Fail/intval 6 | `nir_fs.rs:10697` (`src32`, a 16-bit ALU's `val`) in `select_highp` `:12174` | **`0fd576ea` (compiled at `ab9cde96`: a regression)** 6 |
| `sqrt_op_value` | 5 | shaders.operator.exponential.sqrt 4, shaders.random.scalar_conversion.fragment 1 | Fail: ARITH 4, CONST_FOLD 1 | `nir_fs.rs:13198` (`operand`, `P::Op`'s `val`) from `op` `:13260`, `select` `:10332` | `0fd576ea` (ConstantFold) 3; already IrIndex at `ab9cde96^` 2 (`sqrt.{highp,mediump}_vec4`) |
| `mat3_uniform_conv` | 3 | shaders.matrix.mul.uniform_{highp,mediump,lowp}_mat3_float_fragment | Fail/unitype 3 | `nir_fs.rs:13112` (`conv_of`) from `op` `:13260`, `select` `:10332` | `0fd576ea` (ColourForm) 3 |
| **Total** | **187** | | | | |

### 2.1 Root causes, and the fix each needs

At `3497799a`. Section 5 gives the root causes at `670913e1`, with the
`Defect(LaneCycle)`, `Defect(Encode)` and `deqp_irindex2_op_val` ones and a
host-checked minimal pair for each.

**`pair_hi_unread`, `pair_lo_unread` (124): a two-lane conversion reads a lane
the colour never reads.** `bvec2 in0 = bvec2(v_in0); out0 = in0.x;` (or
`.yyyy`, `bool(in0)`, `ivec3(ivec4)`). Intval step 1 converts a varying
vector's aligned lane pair with one `F2f16` of width 2 (`V2F32_TO_V2F16`,
`vectorise_int_sources`; `select_highp` gives it arity 2, `:12171`). The
varying layout (`nir_fs.rs:8020-8075`) places only the lanes in `read[loc]`,
the lanes that reach a root (the colour, an `if`'s condition, a discard),
and sets `lane_of` for those alone. The pair's other lane is dead, so
`index` finds no `lane_of` entry and returns the defect. When the unread
lane is the pair's second, `src32` asks for it first
(`DIAG index loc=0 c=1 lane_of=[Some((0,0)), None, ..]`: `pair_hi_unread`,
64). When it is the first, `select_highp`'s load-block walk, which reads
each node's `src[..op.arity()]` (one source for `F2f16`), asks for it
(`loc=0 c=0 lane_of=[None, Some((0,1)), ..]`: `pair_lo_unread`, 60). This
was reached first at `ab9cde96`, the commit that made the conversion. Before
it, the shapes were refused as `IntValue`. It is a defect the lowering
exposed, not a regression: none compiled before. Fix: pair two lanes only
when both are read (else convert the read lane alone, `F32_TO_F16` or
`V2F32_TO_V2F16` with a lane Mesa draws, per the reference). Or keep the
pair, and have the layout and `index` give the unread lane the slot Mesa's
`LD_VAR` loads (the references show which: compare the `fs.main` words of
`deqp_irindex_pair_hi_unread` and `_pair_lo_unread`).

**`b2f16_pair` (15): no encoding for a two-lane `B2f` at fp16.**
`vec2(bvec2(v))`, `mat2(bvec2, bvec2)`, `not(bvec3)` into a colour.
`select_highp` (`:12247`) makes a row `(Alu::B2f, 16, 2)`, and `emit.rs`'s
table has no arm for it (`DIAG emit B2f bits=16 width=2`), so the
fall-through `_ => Err(Defect(IrIndex))` fires. Reached at `ab9cde96`.
Fix: emit what Mesa emits for this conversion, which is the `fs.main`
words of `deqp_irindex_b2f16_pair` (the reference decides whether it is
one two-lane instruction or two one-lane ones). Then add the arm to `emit`,
or split the row in `select_highp`.

**`load_mat3`, `load_vec3_cmp` (24): a conversion reads a load that was never
emitted.** The fragment shader reads a `mat3` varying (`varying mat3
out0`, `mat2(mat3)`, `mat3(vec3, vec3, vec3)` built in the vertex shader),
or two highp `vec4` varyings swizzled to `vec3` (`v_in0.zxy` against
`v_in1.yzx`) into a mediump colour. The pair `F2f16` of lanes `(Lane(1,0),
Lane(1,1))` maps through `index` to load `k = 1`, lane 0, and that load's
`lv.raw[1]` is all `None` (`DIAG raw loc=1 c=1 k=1 l=0 comps=4|2
raw=[None; 4] nvar=3|2`). `load()` (`nir_fs.rs:12922`) was never called for
the second compacted load before `src32` read it, so the walk emits loads
only for the slots another path asked for. Reached at `ab9cde96` (19, from
ColourForm) and, for the 5 `_vertex` cases whose vertex shader was refused
by `Arithmetic` until then, at `56bed483` (intval step 2, the vertex walk).
Fix: emit the load (`load(p, f, k, lv)`) wherever `src32` reads a varying
lane, as `conversion` does, and check the place of the load against the
reference's `LD_VAR_BUF_IMM` order.

**`mat4_pair_unread` (10): the mediump vectoriser pairs an unread lane.**
`res = v_mat4 + v_coords; gl_FragColor = vec4(res[0].xyz + res[1].yzw +
res[2].zwx + res[3].wxy, 1.0)` at mediump or lowp. Column 2 is read at
`z, w, x` only. `vectorise` (`nir_fs.rs:8713`, from `lane_tree` `:9353`)
pairs its lanes `x, y`, and `index` finds no `lane_of` for `y`
(`loc=2 c=1 lane_of=[Some, None, Some, Some]`). This is the same invariant as
`pair_*_unread`, in the mediump colour path. Reached at `0fd576ea`. Before
it, the shapes were refused as ColourForm or ConstantFold. Fix: as for
`pair_*_unread`, either a single lane where the partner is unread, or the
partner's slot as Mesa loads it (the reference decides).

**`val16_abs_fold` (6): a regression of `0fd576ea`.**
`bool isOk(float a, float b, float eps) { return abs(a-b) <= eps*abs(b) +
eps; }` with `a` a constant 0.0 (`out0 = 0.0`, `null_directive`, `__FILE__`)
or a sum of a varying's lanes (`float_mat4`, `struct_nested_struct`). At
`ab9cde96` the six **compiled, and `deqp_irindex_val16_abs_fold` was
byte-equal to Mesa** (scratch compare of the reference at `ab9cde96`: 0
differences). At `0fd576ea` (constop) they meet the defect: an `Ffma` (the
fused `eps*abs(b) + eps`) reads a 16-bit `Fabs` node (`DIAG val16 n=2
node=Alu(Fabs) src=[Lane(0,0)] bits=16 width=1`, `n=6 Alu(Fadd)` and
`n=1 Alu(Fneg)` in the other two), and `select_highp` gave that node no
value. `0fd576ea` added constant folding of `0.0 - b` and the `FmaA`
fusing of `abs` operands (op_abs, op_minus). The likeliest cause is that
the `abs` is now taken as a source modifier of one reader and skipped as a
node, while the `Ffma` still reads it as a value. Unverified beyond the
DIAG. Fix: give the node its value when any reader needs one. The test is
`deqp_irindex_val16_abs_fold` byte-equal again, as at `ab9cde96`.

**`sqrt_op_value` (5): the colour walk reads an operation before making
it.** `highp vec3 in0 = v_in0.zxy; res = sqrt(in0); mediump vec4 color;
color.xyz = res; color *= 0.30;`. The mediump colour walk's `operand`
(`nir_fs.rs:13198`) reads `val[x]` of a `P::Op` that `op` has not made yet
(order of the colour tree, or an operation the walk skipped). The `vec3`
forms and `scalar_conversion.fragment.84` reach it at `0fd576ea`, before
which they were refused as ConstantFold. The two `vec4` forms already met
`Defect(IrIndex)` at `ab9cde96^` (site not checked there). Fix: make each
`P::Op` before its first reader in `op` (by the colour tree's order), and
check the result against `deqp_irindex_sqrt_op_value`.

**`mat3_uniform_conv` (3): a varying's conversion the walk never made.**
`res = u_in0 * v_coords` (a `mat3` uniform by a float varying), `vec4(res[0]
+ res[1] + res[2], 1.0)`. `conv_of` (`nir_fs.rs:13112`) reads
`lv.conv[0][0]`, the fp16 conversion of `v_coords`, and the conversions of
load 0 are all `None` (`DIAG conv_of k=0 c=0 conv=[None; 4]`). The
conversions are made for the loads the colour's leaves name
(`conversion`), and this product's varying operand is not one of them.
Reached at `0fd576ea` (from ColourForm). Fix: list the varying of a
uniform-by-varying product among the converted leaves.

### 2.1a What the fix landed (the Mali compiler train, step 5)

`pair_hi_unread` and `pair_lo_unread` (124 of the 187 cases) are byte-equal
with Mesa. The cause was narrower than the two candidates above:
`convert_inputs16` counted the varying lanes read by every 16-bit node,
dead ones too. `bvec2 in0 = bvec2(v_in0)` leaves a `fneu` for each lane, and
the one of the lane nothing reads is dead, so the aligned pair was converted
as one `V2F32_TO_V2F16` although the layout places only the live lane. The
function now counts the lanes a live node reads (`Fs::read`), so the live
lane is converted alone, Mesa's `FADD.f32 r0.h0, r0^, 0x0.neg` after the
`.v2` load. `deqp_gaps_intval_int_uniform`
(`swizzles.vector_swizzles.mediump_ivec2_gggg_fragment`) is byte-equal by
the same change.

**Landed since (the Mali compiler train 2): `b2f16_pair` (15) and
`val16_abs_fold` (6) are byte-equal.** The two-lane `B2f.16` is one
`MUX.v2i16` of the mask (`emit.rs`), which `opt.rs` folds into its compare
(`FCMP_OR.v2f16.ne.f1`). A one-lane fp16 operation CSE'd with a later IR
instruction's stands at its first reader's place, as the 32-bit ones did
(`nir_fs.rs` `walk`): the `abs(b)` of `isOk` is made before the `FMA.v2f16`
that reads it. `deqp_constprod_fma_foldcall_acos_vs` and
`deqp_fmaloc_fma_const_asin` (the same `isOk` under a constant varying) are
byte-equal by the same change.

Still `Defect(IrIndex)` then: `load_mat3` (18) and `mat4_pair_unread` (10).
`load_vec3_cmp`, `sqrt_op_value` and `mat3_uniform_conv` were named
refusals, as before.

**Landed since (plan #402 item fix-irindex): no reference meets the defect.**
`load_mat3` compiles and differs from Mesa, `mat4_pair_unread` is refused
by name (the operand form), and `load_vec3_cmp` is byte-equal since
lower-mixprec3. Section 5 has each cause with its site, its minimal pair
and its fix.

### 2.2 Is it a regression of intval step 1 (`ab9cde96`)?

No case compiled at `ab9cde96^`. For 179 of the 187, the three commits
did not break a compile. They moved a named refusal (`IntValue`,
`ColourForm`, `ConstantFold`, `Arithmetic`) onto a defect behind it: the
lowering got further and found an invariant that does not hold.

| Commit | Cases | Shapes |
|---|--:|---|
| `ab9cde96` (intval step 1) | 158 | `pair_*_unread` 124, `b2f16_pair` 15, `load_mat3` 13, `load_vec3_cmp` 6 |
| `56bed483` (intval step 2, vertex walk) | 5 | `load_mat3` (`_vertex` cases) |
| `0fd576ea` (constop) | 16 | `mat4_pair_unread` 10, `sqrt_op_value` 3, `mat3_uniform_conv` 3 |
| `0fd576ea` (constop), **regression** | 6 | `val16_abs_fold`: compiled at `ab9cde96`, byte-equal to Mesa |
| before `ab9cde96` | 2 | `sqrt_op_value` (`sqrt.{highp,mediump}_vec4_fragment`) |
| **Total** | **187** | |

So section 18's suspicion holds in part. `ab9cde96` is where 158 cases
first meet the defect, mostly bool-vector shaders (`pair_*_unread`,
`b2f16_pair`), but it broke no compile. The one **true regression** is
`val16_abs_fold` (6 cases), from `0fd576ea`.

### 2.3 Forecast (HOST-ONLY)

The fix (item `irindex-fix`) removes this row of the ranked table, 187
must-pass cases. With `pair_*_unread` and `b2f16_pair` lowered, 139 of the
152 board-intval cases should compile. Whether a case then compiles or meets
its next refusal is not known until the fix. Those shaders refused by name
before the lowerings reached them, and the walk past the defect is
untested. `val16_abs_fold`'s 6 compiled byte-equal before and should compile
again. Whether any of them pass on the board is the board rerun's question,
not the host's.

## 3. Caveats

- HOST-ONLY: compile and link outcomes only.
- The site is the first `Defect(IrIndex)` raised in a compile. The causes
  are read from the scratch DIAG output and the code, without a fix: each
  "Fix" line is a direction for `irindex-fix`, checked against the
  reference, not a verified change.
- The 2 link-error cases (`shaders.preprocessor.basic.null_directive_vertex`
  and `shaders.preprocessor.predefined_macros.file_vertex`, both
  `val16_abs_fold`) meet the same fragment defect through the program link.
  Their fragment shader is the `isOk` compare of a uniform.
- The representative of `load_mat3` is a `_fragment` case
  (`conversions.matrix_to_matrix.mat3_to_mat3_fragment`). Its `_vertex`
  siblings have the same fragment shader (`varying mat3 out0`) and the
  conversion in the vertex shader.

## 4. Every case, by shape

The 187 cases (prefix `dEQP-GLES2.functional.`), grouped by dEQP group.

### `pair_hi_unread` (64)

- `shaders.conversions.vector_to_scalar`: `bvec2_to_bool_fragment`, `bvec2_to_float_fragment`, `bvec2_to_int_fragment`, `bvec3_to_bool_fragment`, `bvec3_to_float_fragment`, `bvec3_to_int_fragment`, `bvec4_to_bool_fragment`, `bvec4_to_float_fragment`, `bvec4_to_int_fragment`, `ivec2_to_int_fragment`, `ivec3_to_int_fragment`, `ivec4_to_int_fragment`
- `shaders.conversions.vector_to_vector`: `bvec4_to_bvec3_fragment`, `bvec4_to_ivec3_fragment`, `bvec4_to_vec3_fragment`, `ivec4_to_ivec3_fragment`
- `shaders.swizzles.vector_swizzles`: `mediump_bvec2_r_fragment`, `mediump_bvec2_rr_fragment`, `mediump_bvec2_s_fragment`, `mediump_bvec2_ss_fragment`, `mediump_bvec2_x_fragment`, `mediump_bvec2_xx_fragment`, `mediump_bvec3_r_fragment`, `mediump_bvec3_rb_fragment`, `mediump_bvec3_rbr_fragment`, `mediump_bvec3_rrr_fragment`, `mediump_bvec3_s_fragment`, `mediump_bvec3_sp_fragment`, `mediump_bvec3_sps_fragment`, `mediump_bvec3_sss_fragment`, `mediump_bvec3_x_fragment`, `mediump_bvec3_xxx_fragment`, `mediump_bvec3_xz_fragment`, `mediump_bvec3_xzx_fragment`, `mediump_bvec4_r_fragment`, `mediump_bvec4_rrrr_fragment`, `mediump_bvec4_s_fragment`, `mediump_bvec4_ssss_fragment`, `mediump_bvec4_x_fragment`, `mediump_bvec4_xxxx_fragment`, `mediump_ivec2_r_fragment`, `mediump_ivec2_rr_fragment`, `mediump_ivec2_s_fragment`, `mediump_ivec2_ss_fragment`, `mediump_ivec2_x_fragment`, `mediump_ivec2_xx_fragment`, `mediump_ivec3_r_fragment`, `mediump_ivec3_rb_fragment`, `mediump_ivec3_rbr_fragment`, `mediump_ivec3_rrr_fragment`, `mediump_ivec3_s_fragment`, `mediump_ivec3_sp_fragment`, `mediump_ivec3_sps_fragment`, `mediump_ivec3_sss_fragment`, `mediump_ivec3_x_fragment`, `mediump_ivec3_xxx_fragment`, `mediump_ivec3_xz_fragment`, `mediump_ivec3_xzx_fragment`, `mediump_ivec4_r_fragment`, `mediump_ivec4_rrrr_fragment`, `mediump_ivec4_s_fragment`, `mediump_ivec4_ssss_fragment`, `mediump_ivec4_x_fragment`, `mediump_ivec4_xxxx_fragment`

### `pair_lo_unread` (60)

- `shaders.swizzles.vector_swizzles`: `mediump_bvec2_gggg_fragment`, `mediump_bvec2_tttt_fragment`, `mediump_bvec2_yyyy_fragment`, `mediump_bvec3_bbg_fragment`, `mediump_bvec3_ppt_fragment`, `mediump_bvec3_zzy_fragment`, `mediump_bvec4_a_fragment`, `mediump_bvec4_aaa_fragment`, `mediump_bvec4_aaaa_fragment`, `mediump_bvec4_aaag_fragment`, `mediump_bvec4_abg_fragment`, `mediump_bvec4_ar_fragment`, `mediump_bvec4_gga_fragment`, `mediump_bvec4_gggg_fragment`, `mediump_bvec4_q_fragment`, `mediump_bvec4_qpt_fragment`, `mediump_bvec4_qqq_fragment`, `mediump_bvec4_qqqq_fragment`, `mediump_bvec4_qqqt_fragment`, `mediump_bvec4_qs_fragment`, `mediump_bvec4_ttq_fragment`, `mediump_bvec4_tttt_fragment`, `mediump_bvec4_w_fragment`, `mediump_bvec4_www_fragment`, `mediump_bvec4_wwww_fragment`, `mediump_bvec4_wwwy_fragment`, `mediump_bvec4_wx_fragment`, `mediump_bvec4_wzy_fragment`, `mediump_bvec4_yyw_fragment`, `mediump_bvec4_yyyy_fragment`, `mediump_ivec2_gggg_fragment`, `mediump_ivec2_tttt_fragment`, `mediump_ivec2_yyyy_fragment`, `mediump_ivec3_bbg_fragment`, `mediump_ivec3_ppt_fragment`, `mediump_ivec3_zzy_fragment`, `mediump_ivec4_a_fragment`, `mediump_ivec4_aaa_fragment`, `mediump_ivec4_aaaa_fragment`, `mediump_ivec4_aaag_fragment`, `mediump_ivec4_abg_fragment`, `mediump_ivec4_ar_fragment`, `mediump_ivec4_gga_fragment`, `mediump_ivec4_gggg_fragment`, `mediump_ivec4_q_fragment`, `mediump_ivec4_qpt_fragment`, `mediump_ivec4_qqq_fragment`, `mediump_ivec4_qqqq_fragment`, `mediump_ivec4_qqqt_fragment`, `mediump_ivec4_qs_fragment`, `mediump_ivec4_ttq_fragment`, `mediump_ivec4_tttt_fragment`, `mediump_ivec4_w_fragment`, `mediump_ivec4_www_fragment`, `mediump_ivec4_wwww_fragment`, `mediump_ivec4_wwwy_fragment`, `mediump_ivec4_wx_fragment`, `mediump_ivec4_wzy_fragment`, `mediump_ivec4_yyw_fragment`, `mediump_ivec4_yyyy_fragment`

### `load_mat3` (18)

- `shaders.conversions.matrix_combine`: `bool_bvec2_int_vec4_bool_to_mat3_vertex`, `bool_float_int_vec2_bool_bvec2_float_to_mat3_vertex`, `float_bvec4_ivec2_bool_bool_to_mat3_vertex`, `ivec3_ivec3_ivec3_to_mat3_vertex`, `vec2_ivec2_float_float_int_bool_bool_to_mat3_vertex`, `vec3_vec3_vec3_to_mat3_fragment`, `vec3_vec3_vec3_to_mat3_vertex`
- `shaders.conversions.matrix_to_matrix`: `mat2_to_mat3_vertex`, `mat3_to_mat2_fragment`, `mat3_to_mat3_fragment`, `mat3_to_mat3_vertex`, `mat3_to_mat4_fragment`, `mat4_to_mat3_vertex`
- `shaders.conversions.scalar_to_matrix`: `bool_to_mat3_vertex`, `float_to_mat3_vertex`, `int_to_mat3_vertex`
- `shaders.functions.datatypes`: `float_mat3_fragment`
- `shaders.linkage`: `varying_type_mat3`

### `b2f16_pair` (15)

- `shaders.conversions.matrix_combine`: `bvec2_bvec2_to_mat2_fragment`, `bvec3_float_to_mat2_fragment`, `bvec4_bvec4_bvec4_bvec4_to_mat4_fragment`, `vec2_bvec2_to_mat2_fragment`
- `shaders.conversions.vector_combine`: `bvec2_bvec2_to_vec4_fragment`, `bvec2_float_to_vec3_fragment`, `bvec3_float_to_vec4_fragment`, `vec2_bvec2_to_vec4_fragment`
- `shaders.conversions.vector_to_vector`: `bvec2_to_vec2_fragment`, `bvec3_to_vec2_fragment`, `bvec3_to_vec3_fragment`, `bvec4_to_vec2_fragment`, `bvec4_to_vec4_fragment`
- `shaders.operator.bool_compare.not`: `bvec3_fragment`, `bvec4_fragment`

### `mat4_pair_unread` (10)

- `shaders.matrix.add`: `dynamic_lowp_mat4_float_fragment`, `dynamic_mediump_mat4_float_fragment`
- `shaders.matrix.mul`: `dynamic_lowp_mat4_float_fragment`, `dynamic_mediump_mat4_float_fragment`
- `shaders.matrix.post_decrement`: `dynamic_lowp_mat4_fragment`, `dynamic_mediump_mat4_fragment`
- `shaders.matrix.post_increment`: `dynamic_lowp_mat4_fragment`, `dynamic_mediump_mat4_fragment`
- `shaders.matrix.sub`: `dynamic_lowp_mat4_float_fragment`, `dynamic_mediump_mat4_float_fragment`

### `load_vec3_cmp` (6)

- `shaders.operator.binary_operator.equal`: `highp_vec3_fragment`
- `shaders.operator.float_compare.equal`: `highp_vec3_fragment`
- `shaders.operator.float_compare.greaterThan`: `highp_vec3_fragment`
- `shaders.operator.float_compare.greaterThanEqual`: `highp_vec3_fragment`
- `shaders.operator.float_compare.lessThan`: `highp_vec3_fragment`
- `shaders.operator.float_compare.lessThanEqual`: `highp_vec3_fragment`

### `val16_abs_fold` (6)

- `shaders.functions.datatypes`: `float_mat4_fragment`, `struct_nested_struct_fragment`
- `shaders.preprocessor.basic`: `null_directive_fragment`, `null_directive_vertex`
- `shaders.preprocessor.predefined_macros`: `file_fragment`, `file_vertex`

### `sqrt_op_value` (5)

- `shaders.operator.exponential.sqrt`: `highp_vec3_fragment`, `highp_vec4_fragment`, `mediump_vec3_fragment`, `mediump_vec4_fragment`
- `shaders.random.scalar_conversion.fragment`: `84`

### `mat3_uniform_conv` (3)

- `shaders.matrix.mul`: `uniform_highp_mat3_float_fragment`, `uniform_lowp_mat3_float_fragment`, `uniform_mediump_mat3_float_fragment`

## 5. Root causes

**HOST-ONLY.** Plan #402 items `note-irindex` (the causes, traced at
`670913e1`) and `fix-irindex` (the fixes; this section as rewritten with
them). It covers every `Defect(IrIndex)`, `Defect(LaneCycle)` and
`Defect(Encode)` root cause the references name. **Line numbers are those
of the commit that carries this text** (the fix-irindex commit, on
`fde9ab6e`): each "site" is where the defect was raised before its fix, at
that line today, and each "fix" is where the fix stands.

- **Sites.** The sites were first traced at `670913e1` (every
  `Defect::{IrIndex, LaneCycle, Encode}` construction made lazy and printing
  its `file:line` with the `shaderc/online/mali` frames) and re-traced at
  `59422d42` by plan #402's `proto-irindex-tip`. For fix-irindex the two
  that changed their story (5.3 and 5.9) were traced again on `fde9ab6e`
  with prints in `src32` and in `select_highp`'s source loop; the others are
  mapped to today's lines by their code.
- **Pins after the fix.** Run with
  `cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b --test mali_deqp_c -- mali_deqp_irindex:: mali_deqp_irindex2:: mali_deqp_irindex3:: mali_deqp_irindex4:: mali_deqp_defects::`.
  No reference of these five tests meets `Defect(IrIndex)` or
  `Defect(LaneCycle)` any more, and none met `Defect(Encode)` since
  `5f934cc6`. What each is now is in the table below; `refusals_pinned` /
  `defects_pinned` assert it.
- **Minimal pairs.** Each pair was compiled through `tests/mali_ref`'s
  `compile_pair` with the vertex shader shown, on `fde9ab6e` (the comment's
  first outcome) and with the fix (the second). All fragment shaders begin
  `precision mediump float;`, which is left out below. "Compiles" means
  `compile_pair` returned `Ok`, not that the words equal Mesa's. The
  vertex shaders are:
  - `v2`: `attribute vec4 p; attribute vec2 a; varying vec2 v; void main() { gl_Position = p; v = a; }`
  - `m3`: the same with `attribute vec3 a; varying mat3 m; ... m = mat3(a, a, a);`
  - `v4w`: `attribute vec4 a; attribute float c; varying mediump vec4 m; varying mediump float w; ... m = a; w = c;`
  - `v4`: `attribute highp vec4 a_position; attribute mediump vec4 a_m; varying mediump vec4 m; void main() { gl_Position = a_position; m = a_m; }`
  - `f1`: `attribute float a; varying mediump float b; ... b = a;`
  - `n`: `attribute vec4 p; void main() { gl_Position = p; }`
- **Case counts.** The counts are the cases of the `8ff01055` slices'
  `refusals.tsv` (`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/`).
  There, 206 cases have `Defect(IrIndex)` as their first refusal (204
  directly in the fragment shader, 2 through a link), 9 `Defect(LaneCycle)`
  and 6 `Defect(Encode)`. Each count is split by shape as the HOST-ONLY
  re-measure of `tests/mali_deqp_c/mali_deqp_irindex2.rs`'s header assigns them (at
  `51af40b3`). They were not re-measured with the fix: what the fix does to
  the dEQP counts is plan #402's `remeasure-402`.

| Cause | Site of the defect (today's line) | Fixed by | References, and what they are now | Cases (host, `51af40b3`) |
|---|---|---|---|---|
| 5.1 unread lane of a highp `V2F32_TO_V2F16` pair | `nir_fs.rs:11481` (`index`) from `src32` `:15705` or `load_lane` `:15481` | `65a9ba11` (`convert_inputs16`, `nir_fs.rs:17641`) | `pair_hi_unread`, `pair_lo_unread`: byte-equal | 64 + 60 |
| 5.2 unread lane in the mediump lane tree | `nir_fs.rs:11481` (`index`) from `split_lanes` `:11930`, `split_sum` `:11979`, `lane_tree` `:13798`; and from `vectorise`'s match guard `:12671` (U1) | fix-irindex: `placed` `:11472`, `split_lanes` `:11926`, `vectorise`'s `Leaf::Splat` arm `:12666` | `mat4_pair_unread`, `deqp_irindex3_mat4_{mat4,addassign,preinc}`, `deqp_irindex4_u1_*`: refused by name (operand form) | 20 |
| 5.3 a two-lane conversion's second load stands after it, or nowhere | `nir_fs.rs:15706` (`src32`, `lv.raw`) from `select_highp`'s source loop `:18405` | fix-irindex: the two-lane arity in `move_loads` `:15591` and in `select_highp`'s load scans `:18063`, `:18116` | `load_mat3`: compiles, differs from Mesa | 18 |
| 5.4 no `emit` arm for `B2f` at 16 bits, width 2 | `emit.rs:549` (`emit`'s fall-through) | `85ef7ea6` (the arm, `emit.rs:402`); its `ROWS` entry `emit.rs:70` is fix-irindex's | `b2f16_pair`: byte-equal | 15 |
| 5.5 an fp16 `fabs` read by two readers has no value | `nir_fs.rs:15713` (`src32`, a 16-bit ALU's `val`) | `85ef7ea6` (the walk's order, not a modifier fold; see 5.5) | `val16_abs_fold`: byte-equal | 5 |
| 5.6 `lane_tree`/`vectorise` cycle | `nir_fs.rs:13756` (`pair_node`, `Defect(LaneCycle)`) | fix-irindex: `lane_tree`'s `open` test `:13794` and the lane's own node `:13805-13809` | `deqp_defects_lanecycle_{fs,reduced}`: compile, differ from Mesa | 8 (9 on the board) |
| 5.7 `LD_ATTR_IMM` record past 15 | `pack.rs:180` (`Fill::done`, `Defect(Encode)`) | `5f934cc6` (`deferred_vertex`, `mod.rs:2395`; `AttribLocationsAtLink`, `mod.rs:2550`) | `deqp_defects_encode_{max_cond_float,reduced}`: refused by name unbound; bound, they compile and differ | 6 |
| 5.8 an int uniform pair under `fneg` has no value | `nir_fs.rs:19490` (`operand`) from `op` `:19636`, `select` `:15236` | fix-irindex: `op`'s `Leaf::IntWide` arm `:19602`, `int_wide` `:19432` | `deqp_irindex2_op_val`: compiles, differs from Mesa | 2 |
| 5.9 the colour's copy is stale after `vectorize16` | `nir_fs.rs:15713` (`src32`, a 16-bit ALU's `val`) from `select_highp`'s colour | fix-irindex: `select_highp` `:17918-17930` | `deqp_irindex4_u2_not_bvec{3,4}`: byte-equal | 2 (in the slices as IrIndex), and 5.4's minimal pair |
| past the defect: a named refusal | `mod.rs:1900` (`if f.mixed`, mixed precision); `nir_fs.rs:2232` (`Fs::op`'s `shared_factor` arm, algebraic rewrite) | not a defect | `sqrt_op_value` (mixed precision); `mat3_uniform_conv` (algebraic rewrite; byte-equal since the factored column sums, mali-deqp-misc.md "algebraic_rewrite"); `load_vec3_cmp` is byte-equal since lower-mixprec3 | 6 mixed precision; 8 algebraic rewrite (1 is `mat3_uniform_conv`'s shape, 7 the misc family) |
| no refusal on the host | none (`compile_pair` succeeds) | | none | 9 |

Every shape of `tests/mali_deqp_c/mali_deqp_irindex.rs`, `irindex2.rs`, `irindex3.rs`
and `irindex4.rs` maps to one row. What is left after the fix is lowering,
not a defect: the operand forms of the mat4 column sums and of U1's packed
`FRCP.f16` pair, Mesa's per-load conversions of `load_mat3`, the fp32
subtraction of `op_val`, and the `x * 0.0` lane Mesa keeps in the
`lanecycle` products (each named in its section).

### 5.1 An unread lane of a highp two-lane conversion (`pair_hi_unread`, `pair_lo_unread`; 124 cases)

- **Site.** `index` (`nir_fs.rs:11481`) found no `f.lane_of` entry for the
  lane. With the second lane unread, it was called from `src32`
  (`nir_fs.rs:15705`, in `select_highp`'s source loop `:18405`). With the
  first lane unread, it was called from `load_lane` (`nir_fs.rs:15481`, in
  `select_highp`'s load scans `:18080`).
- **Root cause.** `bvec2(v)` makes one `F2f16` of width 2 over `v.x, v.y`
  (`V2F32_TO_V2F16`). `select_highp` gives it arity 2 (`:18402`). The
  varying layout gives `lane_of` only to the lanes the colour reads. So a
  pair with one dead lane asked `index` for a lane that has no slot.
- **Minimal pair** (`v2`). The only difference is converting the vector
  versus the lane:

  ```glsl
  varying vec2 v; void main() { gl_FragColor = vec4(float(bvec2(v).x)); }  // was Defect(IrIndex) (index from src32); compiles since 65a9ba11
  varying vec2 v; void main() { gl_FragColor = vec4(float(bool(v.x))); }   // compiles
  varying vec2 v; void main() { gl_FragColor = vec4(float(bvec2(v).y)); }  // was Defect(IrIndex) (index from load_lane); compiles since 65a9ba11
  varying vec2 v; void main() { gl_FragColor = vec4(float(bool(v.y))); }   // compiles
  ```

- **Fix** (`65a9ba11`, section 2.1a). `convert_inputs16`
  (`nir_fs.rs:17641`) counts the varying lanes a live node reads
  (`Fs::read`), so the live lane is converted alone, as Mesa does. Both
  references are byte-equal.

### 5.2 An unread lane in the mediump lane tree (`mat4_pair_unread`, the irindex3 shapes, U1; 20 cases)

- **Site.** `index` (`nir_fs.rs:11481`) was called from `split_lanes`
  (`:11930`: the `?` on `index(f, w, j)` for the reference and the pair
  below, on `index(f, v, i)` for `.zwy`). `split_lanes` is called from
  `split_sum` (`:11979`), and `split_sum` from `lane_tree` (`:13798`). The
  same lookup failed in a match guard of `vectorise` (`:12671`,
  `index(f, v, i)?.0 == index(f, w, j)?.0`): a `?` in a guard fails the
  shader where the arm should not apply. That is shape U1 of
  `mali-deqp-irindex4.md` (a varying pair times a uniform pair).
- **Root cause.** The varying layout places only the lanes a root reads
  (`lane_of`). `lane_tree` asks `split_sum` whether a lane pair of a wide
  sum (`m + w`) is two sums kept one lane each, and `vectorise` asks whether
  the two lanes are one load's. Both looked up both source lanes through
  `index`. When the swizzle reads the pair's other lane nowhere (`.zwx`
  reads `x` but not `y`), the lookup failed instead of answering "this lane
  is nowhere". This is a mediump vector, not something specific to mat4:
  the vec4 pairs below show it.
- **Minimal pair** (`v4w`). The two shaders differ in one swizzle lane:

  ```glsl
  varying mediump vec4 m; varying mediump float w;
  void main() { gl_FragColor = vec4((m + w).zwx, 1.0); }   // was Defect(IrIndex) (index from split_lanes); compiles with the fix
  void main() { gl_FragColor = vec4((m + w).zwz, 1.0); }   // compiles
  ```

  `(m + w).zwy` and `(m + 1.0).zwx` hit it too and compile with the fix.
  U1's pair (`v4`): `varying vec4 m; uniform vec4 u;` with
  `vec4((m * u).zwx, 1.0)` was `Defect(IrIndex)` (the guard) and compiles
  with the fix; `.xyz` always compiled.
- **Fix** (fix-irindex). `placed` (`nir_fs.rs:11472`) says whether a lane
  has a slot. `split_lanes` answers `Ok(false)` for a lane without one
  (`:11926`). `vectorise` makes a pair one of whose lanes is not placed a
  `Leaf::Splat` of the live lane (`:12666`, before the guard that looked
  both up), the conversion of that lane alone in both halves.
- **What is left.** The minimal pairs compile. The references do not:
  `deqp_irindex_mat4_pair_unread`, the three `deqp_irindex3_*` and the two
  `deqp_irindex4_u1_*` are refused by name with the operand-form text
  (`MaliError::FsOperandForm`), `select`'s admitted-forms check: the column
  sums read a lane alone first in a sum, and U1 reads a packed pair of
  `FRCP.f16` second in a product (`FRCP.f16 r0, u3.w1.h11`, `FRCP.f16 r7,
  u3.w1.h00`, `MKVEC.v2i16 r0, r7^.h0, r0^.h0`, `FMA.v2f16 r0, r2^, r0^,
  0x0.neg` in Mesa's words). Admitting those forms is a lowering, with one
  more gap behind it for the two-varying shapes: Mesa stores only the
  varying lanes the fragment shader reads (83 `vs.varying` words where ours
  has 134, measured by plan #402's `proto-irindex-mix`).

### 5.3 A two-lane conversion's second load stands after it, or nowhere (`load_mat3`; 18 cases)

- **Site.** `src32` (`nir_fs.rs:15706`). `lv.raw[k][l]` was `None` for the
  input's load (`ok_or(defect)`; the `defect` is built at `:15700`), read
  from `select_highp`'s source loop (`:18405`).
- **Root cause.** Not a load that nothing asks for, as this section said
  before: the load has its event, in the wrong place. A two-lane `F2f16`
  (`V2F32_TO_V2F16`) reads two sources, and `select_highp` selects it so
  (`:18402`), but three scans counted its sources with `Alu::arity`, which
  is 1 for `F2f16`:
  - `move_loads`' `reads` (`nir_fs.rs:15591`), the `nir_opt_move` of the
    loads: it did not see the conversion as a reader of its second
    source's load, so that load moved to a later reader, after the
    conversion. This is `deqp_irindex_load_mat3` (a column of a `mat3`
    varying whose lanes are in two compacted loads; the trace on
    `fde9ab6e`: `k=1`, `raw=None`, reader `F2f16` of `[Lane(1, 0),
    Lane(1, 1)]`).
  - `select_highp`'s deferred-load scan (`:18116`): a load that only such a
    second lane reads counted as read by the colour's conversions alone, so
    it got no event before the nodes at all. This is
    `deqp_highpfs_l3_mat3_to_mat2_fs` (`mat2(in0)` of a `mat3` varying).
  - `select_highp`'s load-block scan (`:18063`), which finds the block a
    load belongs to from its readers.
- **Minimal pair** (`m3`). The two shaders differ in reading one column or
  two:

  ```glsl
  varying mat3 m;
  void main() { bool k = all(lessThanEqual(m[1], vec3(0.05)));        gl_FragColor = vec4(k, k, k, 1.0); }  // compiles
  void main() { bool k = all(lessThanEqual(m[0] + m[1], vec3(0.05))); gl_FragColor = vec4(k, k, k, 1.0); }  // was Defect(IrIndex) (src32's lv.raw); compiles with the fix
  ```

  `max(m[0], m[1])` in place of the sum hit it too, and so did
  `mat2 o = mat2(m); ... lessThanEqual(max(o[0], o[1]), vec2(0.05))`
  (with `o[0]` or `o[1]` alone it compiled). All compile with the fix.
- **Fix** (fix-irindex). The three scans give a two-lane `F2f16` two
  sources (`nir_fs.rs:15591`, `:18063`, `:18116`).
- **What is left.** `deqp_irindex_load_mat3` compiles and differs from
  Mesa (34 `fs.fragment` words, Mesa's 30; the first difference is ours
  `FADD.f32 r1.h0, r2^, 0x0.neg` where Mesa has `V2F32_TO_V2F16 r1, r2^,
  r3^`): Mesa converts each load's lanes apart and packs the column
  (`MKVEC.v2i16 r1, r1^.h1, r2.h0`). The siblings (`deqp_highpfs_l3_*`,
  `deqp_irdef_mat3_*`, `deqp_t4gap_highpfs_l3_*`) are the same: they
  compile and differ.

### 5.4 No encoding for a two-lane fp16 `B2f` (`b2f16_pair`; 15 cases)

- **Site.** `emit::emit`'s fall-through `_ => Err(Defect(IrIndex))`
  (`emit.rs:549`), reached through `row` (`nir_fs.rs:18936`) from
  `select_highp`. The row is
  `(Alu::B2f, bits 16, width 2)`.
- **Root cause.** `select_highp` keeps a `bvec2 -> vec2` conversion as one
  two-lane fp16 `B2f`, and `emit`'s table had no arm for it. The same row
  comes from `vec4(b.x, b.y, ..)` of a `bvec2 b` and from
  `vec2(float(bool(v.x)), float(bool(v.y)))`: the front end vectorises the
  two lanes into it.
- **Minimal pair** (`v2`). The two shaders differ in the `bvec2` conversion:

  ```glsl
  varying vec2 v; void main() { gl_FragColor = vec4(vec2(bvec2(v)), 0.0, 1.0); }  // was Defect(IrIndex); compiles with the fix
  varying vec2 v; void main() { gl_FragColor = vec4(vec2(v), 0.0, 1.0); }         // compiles
  ```

  The first shader met two defects in a row. The arm (`85ef7ea6`) took the
  first, and the reference `deqp_irindex_b2f16_pair` was byte-equal from
  then on, but this pair still refused on `fde9ab6e`: its colour reads the
  two-lane `B2f` through a stale copy, which is 5.9.
- **Fix.** `85ef7ea6` added the arm (`emit.rs:402`: one `MUX.v2i16` of the
  mask whole, which `opt.rs` folds into its compare,
  `FCMP_OR.v2f16.ne.f1`). fix-irindex adds its row to `emit::ROWS`
  (`emit.rs:70`) and `deqp_irindex_b2f16_pair.frag` to the references that
  draw the rows (`tests.rs` `fs_reference_sources`), so
  `the_selection_rows_are_the_references` holds the row to a reference.

### 5.5 An fp16 `fabs` read by two readers has no value (`val16_abs_fold`; 5 cases)

- **Site.** `src32` (`nir_fs.rs:15713`). `val[n]` of a 16-bit `Kind::Alu`
  node was `None` (`ok_or(defect)`; the `defect` is built at `:15700`).
- **Root cause.** Event order, not a modifier fold as this section said
  before. In `isOk`'s `abs(a-b) <= eps*abs(b) + eps`, the one `fabs` node
  (CSE) is read by the compare and by the fused `eps*abs(b) + eps`. The
  node kept the place of the later of the two IR instructions CSE merged,
  so the fused `Ffma` that reads it was selected before it: the value was
  made, but after its first reader. The pair shows that both readers are
  needed. It was a regression of `0fd576ea` (section 2.2): the reference
  was byte-equal at `ab9cde96`.
- **Minimal pair** (`n`). The two shaders differ in `abs(r)` versus `r`
  inside the product:

  ```glsl
  uniform float r;
  void main() { bool k = abs(r) <= 0.05 * abs(r) + 0.05; gl_FragColor = vec4(k, k, k, 1.0); }  // was Defect(IrIndex); compiles since 85ef7ea6
  void main() { bool k = abs(r) <= 0.05 * r + 0.05;      gl_FragColor = vec4(k, k, k, 1.0); }  // compiles
  ```

  `abs(r) <= abs(r) + 0.05` hit it too, and `r <= 0.05 * abs(r) + 0.05`
  compiled.
- **Fix** (`85ef7ea6`, section 2.1a). A one-lane fp16 operation CSE'd with
  a later IR instruction's stands at its first reader's place, as the
  32-bit ones did (`nir_fs.rs` `walk`, `:5755`). `deqp_irindex_val16_abs_fold`
  is byte-equal, and so are `deqp_constprod_fma_foldcall_acos_vs` and
  `deqp_fmaloc_fma_const_asin`.

### 5.6 The `lane_tree`/`vectorise` cycle (`Defect(LaneCycle)`; 8 cases on the host, 9 in the slices)

- **Site.** `pair_node` (`nir_fs.rs:13756`) refuses a pair that is asked
  for again while its own `vectorise` is open. The frames were `select ->
  vectorise -> lane_tree -> pair_node -> vectorise -> lane_tree ->
  pair_node`. The guard is that of `mali-deqp-defects.md` 4.1 and stays, as
  the backstop of a cycle nobody has seen yet.
- **Root cause.** `mali-deqp-defects.md` 3.2 gives it. In `vectorise`'s
  computed-lane-then-constant arm, a pair `(z, Const)` builds lane `z`
  alone through `lane_tree`. `lane_tree` asked `Fs::pair_lane(z)` and got
  the same pair back, so the same `vectorise` was entered again.
- **Minimal pair** (`f1`). The same value either way; the two shaders
  differ in which factor holds the zero lanes:

  ```glsl
  varying mediump float b;
  void main() { gl_FragColor = vec4(2.0) * b * vec4(0.0, 0.0, b, 0.0); }  // was Defect(LaneCycle); compiles with the fix
  void main() { gl_FragColor = vec4(0.0, 0.0, 2.0, 0.0) * b * vec4(b); }  // compiles
  ```

  `(b + b) * vec4(0.0, 0.0, b, 0.0)` cycled too and compiles with the fix.
- **Fix** (fix-irindex). `lane_tree` does not take the pair path for a
  pair that is open (`nir_fs.rs:13794`, `pr.open`): the lane is built
  alone, below. And where it does take a pair that `vectorise` made a lane
  beside a constant (`Leaf::Zext`, `Leaf::Lane`), it returns that lane's
  own node, no `Leaf::Part` of the pair (`:13805-13809`): a `Part` of such
  a leaf never gets a value, which turned the cycle into `Defect(IrIndex)`
  when only the first half of the fix was tried.
- **What is left.** `deqp_defects_lanecycle_reduced` compiles and differs
  (10 `fs.fragment` words, Mesa's 11; `lanecycle_fs` 11 and 12): our front
  end folds the w lane's `2b * 0.0` to 0.0, and Mesa keeps it as the other
  lane of the pair's product (`U16_TO_U32 r0, r0^.h0`, then one `FMA.v2f16
  r0, r1^, r0^, 0x0.neg`). The siblings moved with it:
  `deqp_kfold_c_{cmp29,conv29}_fs` and `deqp_newtext_lanecycle_tex83`
  compile and differ, `deqp_kfold_c_conv74_fs` is at the operand-form
  refusal, and `deqp_constres_nsz_basic_expression_fragment_4` at the
  colour-lane refusal.

### 5.7 An attribute record past `LD_ATTR_IMM`'s 4 bits (`Defect(Encode)`; 6 cases)

- **Site.** `Fill::done` (`pack.rs:180`) maps `isa::encode`'s
  `TooWide { value: 16, bits: 4 }` on `attribute_index` to
  `Defect(Encode)`. It was reached from the vertex shader's
  glCompileShader.
- **Root cause.** This is `mali-deqp-defects.md` 2.2. The vertex shader was
  compiled unbound (glCompileShader), and each read attribute location got
  a record. More than 16 read locations gave record 16, which does not fit
  the 4-bit field.
- **Minimal pair.** This is a vertex shader defect, so the pair differs in
  the vertex shader. The fragment shader is `void main() { gl_FragColor =
  vec4(1.0); }`.

  ```glsl
  attribute float a0; ... attribute float a15; void main() { gl_Position = vec4(a0 + ... + a15); }  // compiles
  attribute float a0; ... attribute float a16; void main() { gl_Position = vec4(a0 + ... + a16); }  // was Defect(Encode), pack.rs:180; since 5f934cc6 refused by name (AttribLocationsAtLink)
  ```

- **Fix** (`5f934cc6`, before fix-irindex; fix A and B of
  `mali-deqp-defects.md` 4). A vertex shader whose active attributes take
  more than 16 locations compiles to a record that waits for the link
  (`deferred_vertex`, `mod.rs:2395`), and `compile_vs_mapped_blocks`
  (`mod.rs:2918`) builds it at the link's locations. Without the link's
  locations the program is refused by name (`mod.rs:2550`,
  `MaliError::AttribLocationsAtLink`), which is what `compile_pair` gives
  the second shader and what `tests/mali_deqp_b/mali_deqp_defects.rs` pins for the two
  `encode` references unbound.
- **Deferred.** fix-irindex changes nothing here; the item's hand-off
  allowed deferring 5.7, and on `fde9ab6e` nothing of the defect is left to
  fix. What is left is not a defect: with their bindings the two `encode`
  references compile and differ from Mesa (the mediump vertex arithmetic is
  fp32 here and fp16 in Mesa, issue #4536; their tests' `#[ignore]` says
  so).

### 5.8 An int uniform pair under a negation has no value (`deqp_irindex2_op_val`; 2 cases)

- **Site.** `operand` (`nir_fs.rs:19490`, the `| P::Op(..)` arm's
  `val[x].ok_or(..)`, which also serves `Leaf::IntWide`). It was called from
  `op` (`:19636`, `s[k] = operand(..)`), from `select` (`:15236`). The node:
  `x = Op(Fneg, [1])` reads `y = Leaf(IntWide { base: 0, comp: 0 })`, whose
  `val` was `None`.
- **Root cause.** A `Leaf::IntWide` got its value (two `I2f` and one
  two-lane `F2f16`) only when it is a colour root (`nir_fs.rs:15281-15285`).
  `op`'s operand set-up (`:19587-19636`) makes `Mk`, `Lanes`, `Wide`,
  `WideLane`, `Zext`, `Lane` and `Pack` on demand, but did not make
  `IntWide`. So an `fneg` of an int uniform pair, which is what
  `c - vec4(j, i, ..)` and `-vec4(j, i, ..)` become, read a value nobody
  made.
- **Minimal pair** (`n`). The two shaders differ by one operator:

  ```glsl
  uniform int j; uniform int i;
  void main() { gl_FragColor = vec4(1.0) - vec4(j, i, 0.0, 0.0); }  // was Defect(IrIndex) (operand); compiles with the fix
  void main() { gl_FragColor = vec4(1.0) + vec4(j, i, 0.0, 0.0); }  // compiles
  ```

  `-vec4(j, i, 0.0, 0.0)` hit it too and compiles with the fix.
- **Fix** (fix-irindex). `int_wide` (`nir_fs.rs:19432`) makes the value
  (`S32_TO_F32` of each word, one `V2F32_TO_V2F16`); the colour's root path
  (`:15283`) and a new `Leaf::IntWide` arm in `op`'s operand set-up
  (`:19602`) both call it.
- **What is left.** `deqp_irindex2_op_val` compiles and differs (10
  `fs.fragment` words, Mesa's 12): Mesa subtracts at fp32, one lane at a
  time, and narrows after (`S32_TO_F32 r0, u2.w0`, `FADD.f32 r0, u3.w0,
  r0^.neg`, then `MKVEC.v2i16`); ours narrows the pair and subtracts at
  fp16.

### 5.9 The colour's copy is stale after `vectorize16` (`deqp_irindex4_u2_*`, `deqp_mixprec4_ge_vec4`; 2 cases as IrIndex)

- **Site.** `src32` (`nir_fs.rs:15713`): `val[n]` of a one-lane 16-bit
  `B2f` was `None`, read for a colour lane by `select_highp`. This is shape
  U2 of `mali-deqp-irindex4.md`, and what stood behind
  `deqp_mixprec4_ge_vec4` before lower-mixprec3 took that reference.
- **Root cause.** `select_highp` copies the colour's four lanes into `c`
  (`nir_fs.rs:17847`) before `vectorize16` runs (`:17919`). The pairing
  folds two one-lane `B2f.16` (`float(b)`, `float(c)`) into one two-lane
  node and rewrites the stores' sources to its halves, but `c` still named
  the one-lane nodes left behind, which are dead and never get a value.
  Only a `TEX_MULTI` shader and a loop unrolled by the array it reads
  re-read the colour from the stores (`:17955-17959`).
- **Minimal pair** (`v4`). The two shaders differ in the second boolean
  lane:

  ```glsl
  varying vec4 m;
  void main() { bool b = m.x > 0.0; bool c = m.y > 0.0; gl_FragColor = vec4(float(b), float(c), 0.0, 1.0); }  // was Defect(IrIndex) (src32's 16-bit val); compiles with the fix
  void main() { bool b = m.x > 0.0;                     gl_FragColor = vec4(float(b), 0.0, 0.0, 1.0); }       // compiles
  ```

  5.4's minimal pair (`vec4(vec2(bvec2(v)), 0.0, 1.0)`) was this cause too
  once its arm was there.
- **Fix** (fix-irindex). `select_highp` notes the stores' sources before
  `vectorize16` and, after it, moves each colour lane whose store moved to
  the store's new source (`nir_fs.rs:17918-17930`); a lane the copy had
  already changed otherwise is left alone. `deqp_irindex4_u2_not_bvec3`
  and `_bvec4` are byte-equal (`FCMP_OR.v2f16.ge.f1 r0, 0x0, r0^, 0x0`, the
  colour's words its halves), and so are `deqp_irdef_not_bvec{3,4}`.

### 5.10 An unrolled pass's look-up and discard stand at the loop's IR instruction (`deqp_irx_disc_static_loop_texture`, `_function_static_loop_texture`; with `deqp_texcoord_disc_texture`'s shared pair)

- **Site.** `operand` (`nir_fs.rs:23020` before the fix, `:23073` after):
  the look-up's texel (`lv.tex`) had no value when the discard's compare
  read it. Found by triage-irindex2; fix prototyped by proto-irindex3 (base
  `f24b0b6ff`), landed by lower-irindex3 (plan #402).
- **Root cause.** `select` placed a look-up and a discard at the key of
  their own IR instruction: `events[ne] = (key_of(t.at)?, 0, TEX, ..)`
  (`nir_fs.rs:18055` before) and `f.keys[f.origin[id] as usize]` for each
  discard (`:17773`, `:17800`, `:17822`, `:17829` before). In a loop that
  `walk_loop` unrolls, the pass's nodes (the coordinate's `FMA` among them)
  all stand where the loop's last instruction does (`Fs::key`), so the
  look-up was ordered before its own coordinate and the discard before its
  texel. A second, link-side half: when the colour reads the same converted
  pair as the computed coordinate (`v_color = vec4(a_coords.xyz, 1.0)`,
  `v_coords = a_coords`), `varying_coord_tree` (`:17213` before) counted
  the colour's reader as another reader of the coordinate's load and the
  shader was refused with the texture coordinate text.
- **Minimal pair** (vertex shader `gl_Position = a_position; v_color =
  a_position; v_coords = a_coords;`, fragment varyings `mediump vec4
  v_color, v_coords`, `uniform sampler2D ut_brick`). Measured with
  `tests/mali_ref` `compile_pair` at `b7c820fb3`, with and without the
  fix (line numbers above and below: the fix re-applied on `1d245f102`):

  ```glsl
  void main() { gl_FragColor = v_color; for (int i = 0; i < 2; i++) { if (i > 0) if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard; } }  // was Defect(IrIndex); compiles with the fix
  void main() { gl_FragColor = v_color; if (texture2D(ut_brick, v_coords.xy*0.25+0.5).x < 0.7) discard; }                                            // compiles (before and after)
  ```

  With the dEQP vertex shader (`v_color = vec4(a_coords.xyz, 1.0)`) the
  second one was refused with "a texture coordinate other than a vec2
  varying read whole or two constants" before the fix (the shared pair);
  it compiles with it, and so does the first.
- **Fix** (lower-irindex3). `select` keys each discard with `disc_key`
  (`nir_fs.rs:17381`, `f.key(Val::Lane(id, 0))`: the pass's key in an
  unrolled loop) at `:17806`, `:17832`, `:17854`, `:17861`; a look-up whose
  node origin differs from its own instruction (`unrolled`, `:18103`)
  stands at its node's key (`:18105`) and ranks after the pass's nodes
  (`rank`, `:18171`: `2 * (NODE + 1) + 1`). `varying_coord_tree` (`:17229`)
  no longer counts the colour's `Half { h: 0 }` reader and the lane-2 `Mk`
  of the same load (`shared`, `:17254`); `select` passes that load as
  `coord_load` to `conversion_order` (`:17940`), which puts the colour's
  lanes of it at the load (`:15608`), after the pair, as Mesa does
  (`V2F32_TO_V2F16 r0, r0^, r1^`, `FADD.f32 r1.h0, r2^, 0x0.neg`, then the
  coordinate's `FMA.v2f16`). `deqp_irx_disc_static_loop_texture`,
  `deqp_irx_disc_function_static_loop_texture` and
  `deqp_texcoord_disc_texture` are byte-equal (`tests/mali_deqp_c/mali_deqp_irx.rs`,
  `tests/mali_deqp_d/mali_deqp_texcoord.rs`, `LOWERED`). No glmark2 verdict moved.
- **Caveat.** The colour-lane rule rests on these three references; ctrlflow
  `disc_basic_dynamic`, which narrows its colour at the store, does not
  take it. Other colour-plus-computed-coordinate shapes need re-measuring.
