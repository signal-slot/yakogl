<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): fsarx, the fragment `Arithmetic` residue after trains 5a-5h-v, clusters, Mesa references and steps

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item `fsarx-refs`. This note is **HOST-ONLY**: a design and Mesa
references. It changes no compiler code, and nothing ran on a board.

Host-measure-6 (`mali-deqp-families.md` section 23, at `37c926741`) found
that `MaliError::Arithmetic` is the first refusal of **645** must-pass
dEQP-GLES2 cases in the fragment stage, and that no train step names most
of them. At the integration tip `45cc999e7` (trains 5b, 5c, 5e, 5f, 5h-v
and fsunires merged) the same measure gives **644**. This note:

- clusters the 644 by refusal site, operation, operand kind, precision and
  lane pattern (section 2; the clusters sum to 644);
- draws 25 Mesa 26.2.1 references for programs no earlier reference
  covers, at least one per cluster that had none
  (`tools/mali/testdata/deqp_fsarx_*`, pinned by
  `tests/mali_deqp_b/mali_deqp_fsarx.rs`, all `REFUSED` with the whole text);
- quotes the words Mesa draws for each cluster and the arm of `nir_fs.rs`
  where the lowering goes (section 4);
- orders the steps FX1-FX10 with a forecast each, and names the
  conflicts with trains 5d, 5h-f and 5g (sections 5 and 6).

The text is `MaliError::Arithmetic` (`mod.rs`, `message()`):

> Valhall: arithmetic other than +, -, * and a dot or matrix product (in a
> fragment shader: +, -, * and abs) is not lowered yet

Earlier designs for the same text: `mali-arith-lowering.md` (steps 1a-8,
X1, X2), `mali-arithres-lowering.md` (its F1-F18 table at `7183f6713` and
AR1-AR5), `mali-highpfs-lowering.md` (HF1), `mali-ar4dyn-lowering.md`,
`mali-libm-fold.md`, `mali-constres-lowering.md`, `mali-idxloc*`/
`mali-loops2-lowering.md`. What landed of them: arith 1a/1b/2/3/4a in
trains 1-2, AR-AR1 (part), AR-AR3 in 5a, AR-AR2, AR-AR5 in 5b. The
clusters below are what is still refused; section 2 maps each to the
earlier row and says whether a train owns it (none does: every owner named
by the earlier notes is a design step with no train, see section 6).

Citations are `nir_fs.rs:<line>` under `src/shaderc/online/mali/` at
`45cc999e7` (`45cc999e7af1bb36664e57e8fadbc14f2193a4fb`). Lines move with
every compiler commit; the arm name is the stable handle. Mesa's words are
quoted from the `text` of the references' own `.expect.json` (Mesa
26.2.1's disassembler output).

## 0. Summary

1. **644 cases, 639 programs, 14 raise sites, 10 clusters.** 525 fail on
   the NanoPC-T6, 119 are NotSupported there (all the dynamic-indexing
   cluster X). Four sites hold 82 % of the cases: the `Bcsel` arm (184),
   the `Fceil|Ffloor` arm (162), the `Fsin|Fcos|Flog2` arm (99) and the
   `Fexp2` arm (51).
2. **The largest group is constant folding (K, 197).** A built-in of a
   constant (`sin cos log2 exp2 sqrt inversesqrt`, a float `!=` of two
   constants, a highp constant expression) reaches the walk unfolded.
   Mesa folds every one of them (`nir_opt_constant_folding`) and draws only
   the rest of the program. This needs the `mesa_fold.rs` helper
   (`libm-fold-helper`, merged, no caller), which train 5d holds.
3. **The second is the `isOk` integer harness (I, 162):**
   `ivecN(floor(a + 0.5)) == b` (148) and its two relatives (14). Opening
   the floor arm in a scratch copy moved 156 of the 162 to `ColourForm`
   (the `b2f` of a 32-bit int mask, train 5d's FC-F2C F2C-5..7 arm) and 6
   to the `Bcsel` arm (cluster S). FX1 forecasts 162 leaving this text, 0
   compiling before 5d.
4. **The third is the select chain of a dynamic index (X, 119)**, the
   NotSupported cases. Then the 16-bit-mask selects (S, 33), the
   composites `atan`/`atan2`/`faceforward` (A, 32), the fp32 `sign` of
   `acos`/`asin`/highp `sign` (G, 32), kernels of a computed operand
   (CK, 33), `frcp` of other operands (R, 16), the vector `tan`/`pow` left
   by AR1 (V, 14) and a float `!=` with a uniform or constant (FN, 6).
5. **Every step edits `nir_fs.rs`**, which train 5d holds, so none can start
   before 5d merges. FX2 also needs `mesa_fold.rs` (5d). The select steps
   (FX3-FX5) and FX1 meet 5d's `lane_tree` `Bcsel`/`B2f` arms; FX9 meets
   5g's FO9 in `vectorise`. 5h-f's texture arms are not edited by any FX
   step (section 6).
6. **Criterion c2.** FX1 + FX2 + FX3 take the fragment text from 644 to
   166 (upper bound); with FX4 and FX5, 101; with FX7 or FX6, under 100.
   With the vertex 308 the whole text stays above 100 until the vertex
   residue moves (5v/5k, not this note).

## 1. What was measured

- **The run.** `tools/mali/deqp-host-measure.sh --cts
  "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --out <dir> --jobs 3 --chunk 100` at
  `45cc999e7` over the default slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608` (NanoPC-T6); the
  script prepared VK-GL-CTS `93bca01` itself. 10,597 cases, **2,822** with a
  host refusal (3,214 at `37c926741`), no process crashed. `Arithmetic`:
  **644 fs**, 308 vs (952; `host-rank.py` rank 1).
- **The site.** A scratch `git worktree` of `45cc999e7` (not committed)
  printed `file!():line!()` at every `Err(MaliError::Arithmetic)` of
  `nir_fs.rs`, `nir.rs` and `vec16.rs` without moving a line, and at eight
  fragment sites also the operand's kind (constant, varying lane, uniform
  word, or the computing op with its bit size and operands). The 639
  programs of the 644 cases (`programs/` of the measure) ran through
  `tests/mali_corpus_diff.rs` (`mali_ref::compile_pair`, the GL link path)
  in case order; a case's site is the last site its first refused program
  printed. All 644 refuse with the same text on that path. Ten programs
  print two sites (a raise a caller recovered); the last is counted.
- **The next refusal of cluster I.** In the same copy the `Fceil|Ffloor`
  arm accepted any computed fp16 lane (behind an environment variable);
  the 162 programs then refused with the `gl_FragColor` lane text
  (`ColourForm`) 156 and `Arithmetic` at the `Bcsel` arm 6.
- **Coverage.** A program is covered when an existing
  `tools/mali/testdata/*.expect.json` reference has the same vertex and
  fragment source. 138 of the 644 cases are; the 25 new references are
  programs of uncovered cases, chosen so each cluster that had no reference
  of its own gets one (I2, I3, IS, SI, FN had none).
- **From 645 to 644.** Section 23's per-case measure is not kept, so the
  one case is not named. Trains 5b, 5c, 5e, 5f, 5h-v and fsunires landed in
  between; none edits these arms' refusals.
- **Unlanded work.** `lower-train-6` (`6f965df4`, plan #367) and
  `apply-g1` (`48f3953c`, plan #367): their `src/` diffs applied onto
  `45cc999e7` (`git apply --3way`) leave every `deqp_fsarx_*` reference
  refused with the same text; `tests/mali_deqp_b/mali_deqp_fsarx.rs` passes there too.
- **The Verdin iMX95.** The G310's words are the G610's
  (`mali-g310-vs-g610.md`), so the steps serve both boards. These
  references are not yet in a G310 check.

## 2. The 644 cases, by cluster

"Site" is the raise at `45cc999e7` and its arm. "Operand" is what the probe
printed for the refused lane (`/16`, `/32`: the bit size the walk gives
it). "Board" is the NanoPC-T6 status at `37305608`. "Was" is the row of
`mali-arithres-lowering.md` section 2.2 the cases were under at
`7183f6713`. "Refs" are the references whose pair is one of the cases:
this item's **bold**, earlier ones plain.

| Cl. | Site (arm) | Operation, operand, precision, lanes | Cases | Board | dEQP groups | Was | Refs |
|---|---|---|--:|---|---|---|---|
| **I4** | `:9141` (`Fceil\|Ffloor`) | `isOk(vec4 a, ivec4 b)`: `ivec4(floor(a + 0.5)) == b`; `Fadd/16[varying, 0.5]`; mediump; a `vec4` varying in two pairs | 59 | Fail | `swizzles.vector_swizzles` 39, `conversions.*` 18, `struct`/`functions` 2 | F1 | **`i4_conv_float_ivec4`**; `deqp_arith_isok_int_round_fs_mediump` |
| **I3** | `:9141` | the same, `vec3`/`ivec3`: x, y one pair, z alone | 50 | Fail | `swizzles` 33, `conversions` 17 | F1 | **`i3_conv_float_ivec3`** |
| **I2** | `:9141` | the same, `vec2`/`ivec2`: one pair | 39 | Fail | `swizzles` 21, `conversions` 18 | F1 | **`i2_conv_float_ivec2`** |
| **IS** | `:9141` | struct `==`/`!=` with members `floor(v.x + 0.5)`, `floor(v.y + 1.0)`; next the select of the member compares (S) | 6 | Fail | `struct.local` 4, `struct.uniform` 2 | F1 | **`is_struct_local_eq`** |
| **IM** | `:9141` | `gl_Max* == k + int(floor(v.x * 4.0) + 0.05)`: `Fmul/16[varying, 4.0]` | 8 | Fail | `builtin_variable.max_*` 8 | F2 | **`im_max_draw_buffers`**; `deqp_arith_other_ffloor_fs_none` |
| | | **I total** | **162** | | | | |
| **XV** | `:9473` (`Bcsel`) | dynamic vector subscript: `bcsel(ilt(idx, k), ..)` on a 32-bit int compare, arms varying lanes or `Fmul/16` | 42 | NS | `indexing.vector_subscript` 42 | F3 | **`xv_vec2_direct_dyn`**; `deqp_idxloc_fs_vec3_component_dl`, `deqp_loops2_fs_idx_vec_*` |
| **XM** | `:9473` | dynamic matrix column: the same on whole column pairs, one arm undef (the column not written) | 21 | NS | `indexing.matrix_subscript` 21 | F3 | **`xm_mat2_dyn_static`**; `deqp_idxloc_fs_mat2_dd`, `deqp_fsintres_idx_mat4_dyn_static`, `deqp_loops2_fs_idx_mat4_dd` |
| **XT** | `:9473` | dynamic index of a local array: `iand` of two int compares (the range tree), arms lanes or constants | 32 | NS | `indexing.tmp_array` 32 | F3 | **`xt_float_dyn_static`**; `deqp_arith_indexing_dynamic_select_fs_none`, `deqp_fsintres_idx_*` (4), `deqp_intval3_idx_tmp_vec3_dynwrite_fs` |
| **XA** | `:9473` | dynamic index of a varying array: both arms varying lanes (fp32 words) | 16 | NS | `indexing.varying_array` 16 | F3 | **`xa_vec2_dyn_read`**; `deqp_idxloc_fs_var_*`, `deqp_posvaryres_var_*`, `deqp_loops2_fs_idx_var_vec4_sd` |
| **XS** | `:9473` | dynamic index of a struct array member | 5 | NS | `struct.local` 3, `struct.uniform` 2 | F3 | `deqp_fr6u_struct_{local,unif}_nsa_dyn` |
| **XL** | `:9473` | `ub ? ui * k : 0` of the dynamic loop count: an int select on a bool word | 3 | NS | `loops.*_dynamic_iterations.select_iteration_count` 3 | F3 | `deqp_loops2_fs_{do,for}_dyn_select_iteration_count` |
| | | **X total** | **119** | | | | |
| **SV** | `:9473` | `b ? x : y` of float/vec: a 16-bit compare mask (`Fcmp(Lt)[0, varying]`), both arms varying lanes; lowp, mediump, highp | 12 | Fail | `operator.selection.*_{float,vec2,vec3,vec4}` 12 | F3 | **`sv_sel_vec3`**; `deqp_arith_op_selection_select_fs_{mediump,highp}` |
| **SI** | `:9473` | the same with int arms (`F2i/32[varying]`) | 12 | Fail | `operator.selection.*_{int,ivec2,ivec3,ivec4}` 12 | F3 | **`si_sel_ivec3`** |
| **SB** | `:9473` | the same with bool arms (compare masks) | 4 | Fail | `operator.selection.{bool,bvec2,bvec3,bvec4}` 4 | F3 | **`sb_sel_bvec3`**; `deqp_arith_op_selection_select_fs_none` |
| **SA** | `:9473` | `isOk` of an array argument: compare of an `Fmax/16` tree with 0.1, arms 1.0 / undef | 4 | Fail | `functions.array_arguments` 4 | F3 | **`sa_arrarg_local_in`**; `deqp_arith_other_bcsel_fs_mediump` |
| **SH** | `:9473` | `hsl_to_rgb`'s select of computed arms | 1 | Fail | `algorithm.hsl_to_rgb` 1 | F3 | `deqp_arith_other_bcsel_fs_none` |
| | | **S total** | **33** | | | | |
| **AT** | `:9473` | `atan`'s range select: `bcsel(1.0 >= abs(x), x, frcp(x))`, mediump `/16` and highp `/32` | 24 | Fail | `operator.angle_and_trigonometry.{atan,atan2}` 16, `random.trigonometric` 8 | F4 | **`at_atan_vec2`**; `deqp_arith_op_angle_{atan,atan2}_fs_*` |
| **AF** | `:9473` | `faceforward`: `bcsel(dot(Nref, I) < 0, N, -N)`, `Ffma` dot | 8 | Fail | `operator.geometric.faceforward` 8 | F4 | **`af_faceforward_vec2`**; `deqp_arith_op_geometric_faceforward_fs_*` |
| | | **A total** | **32** | | | | |
| **G** | `:9678` (`Fsign` highp), `:9687` (1) | an fp32 `sign`: `acos`/`asin` (built at 32 bits for every precision), highp `sign`, random trees with them | 32 | Fail | `acos` 8, `asin` 8, `common_functions.sign.highp` 4, `random.*` 12 | F10 | **`g_acos_vec2`**; `deqp_arith_op_angle_{acos,asin}_fs_*`, `deqp_arith_op_common_sign_fs_highp` |
| **KS** | `:9507` (`Fsin\|Fcos\|Flog2`) | a kernel of a **constant** (`const(..)`) | 75 | Fail | `random.all_features` 30, `random.trigonometric` 27, `random.exponential` 18 | F5 | **`ks_rnd_all2`**; `deqp_constres_cfd_trig_fragment_3`, `deqp_fr6u_trig_frag70` |
| **KE** | `:9548` (`Fexp2`) | `exp2` of a constant | 42 | Fail | `random.exponential` 32, `random.all_features` 10 | F8 | **`ke_rnd_all31`**; `deqp_constrnd_rnd_fragment43`, `deqp_arith_random_frsq_fs_mediump` |
| **KR** | `:9634` (`Frsq\|Fsqrt`) | `sqrt`/`inversesqrt` of a constant | 28 | Fail | `random.exponential` 12, `random.all_features` 10, `random.trigonometric` 6 | F9 | **`kr_rnd_all6`**; `deqp_arith_random_fsqrt_fs_mediump` |
| **KN** | `:9720` (`Fne`) | float `!=` of two constants (often a varying the link made constant) | 22 | Fail | `random.conditionals` 15, `fragment_ops.interaction` 5, `random.all_features` 2 | F11 | **`kn_inter_76`**; `deqp_arith_random_fne_fs_mediump`, `deqp_posvary_flat_sep_vec4_bs51` |
| **KH** | `:5233` (`lane32` catch-all) | a highp constant built-in in the fp32 walk (`sin cos tan`, `all`/`any` of constant compares) | 20 | Fail | `constant_expressions.*` 19, `misc.compound_assignment` 1 | F12, F16 | **`kh_const_sin_vec2`**; `deqp_arith_constexpr_{ball,bany,fcos,fsin}_fs_highp` |
| **KB** | `:1691` (`builtin16`) | a built-in of a constant whose fp16 halves repeat across pairs | 10 | Fail | `random.all_features` 9, `random.exponential` 1 | F17 | **`kb_rnd_all13`**; `deqp_arith_random_fcos_fs_mediump` |
| | | **K total** | **197** | | | | |
| **CK** | `:9507` 24, `:9550` 9 | a kernel of a computed or int-converted operand: `sin(sin(x))` (the `flush_finish` loop, 7), `I2f` (`float(int)`, 9), `Fmul/16`, `Fadd/16` trees (11), `sin` of a uniform (1), highp `exp` (`Fmul/32[x, log2 e]`, 5) | 33 | Fail | `random.trigonometric` 13, `random.exponential` 9, `flush_finish` 5, `operator.exponential.exp.highp` 4, `random.all_features` 2 | F5, F18 | **`ck_exp_highp_vec2`**; `deqp_highpfs_hp_exp_{float,vec3}`, `deqp_arith_other_fsin_fs_none`, `deqp_intval3_rsg_exp76_fs`, `deqp_fclane_op_pair_x` |
| **R** | `:9295` (`Frcp`) | `frcp` of: a highp `mat3` divisor (`F2f16` of a uniform/varying word, 4), `gl_FragCoord.w` (1), a sum (`max + min`, a constant plus a lane, 6), `sin`/`cos` of a uniform (2), `I2f` (1), `B2f` (1), `Fneg` (1) | 16 | Fail | `random.trigonometric` 8, `matrix.div{,_assign}.*highp_mat3*` 4, `random.texture` 2, `algorithm.rgb_to_hsl` 1, `builtin_variable.fragcoord_w` 1 | F13-F15 | **`r_rgb_to_hsl`**; `deqp_arithres_matdiv_hp_mat3_{float,mat3}`, `deqp_ar4dyn_mat3_mat3`, `deqp_arith_other_frcp_fs_none`, `deqp_arith_random_frcp_fs_mediump` |
| **V** | `:14927` (`lane_tree` kernel) 10, `:12887` (`vectorise`) 4 | a vector `tan` (all precisions, `vec2`-`vec4`) and `pow` (`vec3`, `vec4`) of varying lanes: AR1's remainder | 14 | Fail | `operator.angle_and_trigonometry.tan` 9, `operator.exponential.pow` 4, `random.all_features` 1 | F6, F7 | `deqp_arithres_fsvec_{tan,pow}_vec4`, `deqp_highpfs_hp_{tan,pow}_vec3` |
| **FN** | `:9720` (`Fne`) | float `!=` of a uniform or a constant and a varying lane | 6 | Fail | `random.conditionals` 5, `functions.control_flow` 1 | F11 | **`fn_rnd_cond15`** |
| | | **Total** | **644** | 525 Fail, 119 NS | | | |

The sum: I 162 + X 119 + S 33 + A 32 + G 32 + K 197 + CK 33 + R 16 + V 14 +
FN 6 = **644**, the measured fragment total.

The arithres rows F1-F18 (666 at `7183f6713`) map as: F1+F2 → I (162,
unchanged), F3+F4 → X+S+A (149 → 184: the 35 more are cases whose earlier
refusal fell, e.g. `struct`, `functions`, the `selection` int forms), F5 →
KS+CK (113 → 99), F8 → KE (41 → 42), F9 → KR (35 → 28), F10 → G (33 → 32),
F11 → KN+FN (29 → 28), F12+F16 → KH (28 → 20), F17 → KB (6 → 10), F13-F15 →
R (14 → 16), F6+F7 → V (49 → 14; 5a's AR1 took the rest), F18 → CK.

## 3. The references

Each pair is the program dEQP-GLES2 writes for the case, verbatim from the
measure's `.qpa` (`programs/<hash>.vert|.frag`); the `.license` beside each
shader names the case. Each was drawn with
`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_fsarx_<name> --instrument shim`,
on the shim `tools/mali/drm_shim_ref.sh build` made from the pinned
`mesa-26.2.1.tar.xz` in `$CONNECTED_DEPS_DIR/mesa-shim`, with
`--uniform-values`. The `.nir.sha` files are
`tools/mali/nir_refs.sh 'deqp_fsarx_*'` (25 written, 0 errors). No file was
edited by hand. Before drawing, `deqp_fsopform_ma_rnd_expr3` was redrawn on
the same shim and was byte-equal to the committed one.

| Reference (`deqp_fsarx_`) | Case (`dEQP-GLES2.functional.`) | Cl. | Step | fs words | Site at `45cc999e7` |
|---|---|---|---|--:|---|
| `i4_conv_float_ivec4` | shaders.conversions.scalar_to_vector.float_to_ivec4_vertex | I4 | FX1 | 26 | `:9141` |
| `i3_conv_float_ivec3` | shaders.conversions.scalar_to_vector.float_to_ivec3_vertex | I3 | FX1 | 23 | `:9141` |
| `i2_conv_float_ivec2` | shaders.conversions.scalar_to_vector.float_to_ivec2_vertex | I2 | FX1 | 17 | `:9141` |
| `is_struct_local_eq` | shaders.struct.local.basic_equal_fragment | IS | FX1 (+FX4) | 30 | `:9141` |
| `im_max_draw_buffers` | shaders.builtin_variable.max_draw_buffers_fragment | IM | FX1 | 16 | `:9141` |
| `ks_rnd_all2` | shaders.random.all_features.fragment.2 | KS | FX2 | 13 | `:9507` |
| `ke_rnd_all31` | shaders.random.all_features.fragment.31 | KE | FX2 | 21 | `:9548` |
| `kr_rnd_all6` | shaders.random.all_features.fragment.6 | KR | FX2 | 95 | `:9634` |
| `kn_inter_76` | fragment_ops.interaction.basic_shader.76 | KN | FX2a | 16 | `:9720` |
| `kh_const_sin_vec2` | shaders.constant_expressions.builtin_functions.trigonometry.sin_vec2_fragment | KH | FX2 | 13 | `:5233` |
| `kb_rnd_all13` | shaders.random.all_features.fragment.13 | KB | FX2 | 43 | `:1691` |
| `xv_vec2_direct_dyn` | shaders.indexing.vector_subscript.vec2_direct_write_dynamic_subscript_read_fragment | XV | FX3 | 17 | `:9473` |
| `xm_mat2_dyn_static` | shaders.indexing.matrix_subscript.mat2_dynamic_write_static_read_fragment | XM | FX3 | 16 | `:9473` |
| `xt_float_dyn_static` | shaders.indexing.tmp_array.float_dynamic_write_static_read_fragment | XT | FX3 | 53 | `:9473` |
| `xa_vec2_dyn_read` | shaders.indexing.varying_array.vec2_static_write_dynamic_read | XA | FX3 | 59 | `:9473` |
| `sv_sel_vec3` | shaders.operator.selection.mediump_vec3_fragment | SV | FX4 | 22 | `:9473` |
| `si_sel_ivec3` | shaders.operator.selection.mediump_ivec3_fragment | SI | FX4 | 32 | `:9473` |
| `sb_sel_bvec3` | shaders.operator.selection.bvec3_fragment | SB | FX4 | 26 | `:9473` |
| `sa_arrarg_local_in` | shaders.functions.array_arguments.copy_local_in_on_call_fragment | SA | FX4 | 37 | `:9473` |
| `at_atan_vec2` | shaders.operator.angle_and_trigonometry.atan.mediump_vec2_fragment | AT | FX5 | 37 | `:9473` |
| `af_faceforward_vec2` | shaders.operator.geometric.faceforward.mediump_vec2_fragment | AF | FX5 | 26 | `:9473` |
| `g_acos_vec2` | shaders.operator.angle_and_trigonometry.acos.mediump_vec2_fragment | G | FX6 | 33 | `:9678` |
| `ck_exp_highp_vec2` | shaders.operator.exponential.exp.highp_vec2_fragment | CK | FX7 | 20 | `:9550` |
| `r_rgb_to_hsl` | shaders.algorithm.rgb_to_hsl_fragment | R | FX8 | 36 | `:9295` |
| `fn_rnd_cond15` | shaders.random.conditionals.fragment.15 | FN | FX10 | 16 | `:9720` |

Every reference refuses at `45cc999e7` with exactly the `Arithmetic` text,
at the site of its cluster (the probe of section 1). V has no new
reference: `deqp_arithres_fsvec_{tan,pow}_vec4` and
`deqp_highpfs_hp_{tan,pow}_vec3` already pin it. XS and XL are pinned by
`fr6u` and `loops2` references (section 2).

The `_vertex` names of I2-I4 are the shader library's vertex variants: the
vertex shader computes the output and the fragment shader runs the
`isOk` check on the varying, so the refusal is in the fragment stage.

## 4. What Mesa draws, per cluster

Quoted from `fs.fragment`; loads, `ATEST`, `BLEND` and the blend branch
left out.

- **I (`isOk` of `ivecN(floor(a + 0.5))`).** The varying is narrowed in
  pairs, the `+ 0.5` is one `FADD_IMM.v2f16 r0, r0^, #0x38003800` per pair
  (a lone z: `FADD.v2f16 r1, r1^.h00, 0x38000000.h11`), the floor
  `FROUND.v2f16.rtn` per pair, then **one `F16_TO_S32.rtz` per lane**
  (`r0.h0`, `r0^.h1`). The compare against the `ivecN` uniform is a 32-bit
  `ICMP_OR.u32.eq.m1 r, lane, u2.w0, 0x0` and `ICMP_AND.u32.eq.m1 ..,
  u2.w1, r1^` fused onto it for a pair; pairs of results are joined with
  `LSHIFT_AND.i32 r0, r1^, 0x0.b00, r0^` (i4: last pair first, then x).
  The `bvec4(RES, RES, RES, 1.0)` colour is `MUX.v2i16 r0, 0x0,
  0x3C000000.h11, r0^.h00`, `IADD.v2u16 r1, r0.h00, 0x0` and `MKVEC.v2i16
  r2, r0^.h0, u3.w0.h0` (17/23/26 words for widths 2/3/4). IM:
  `FMA.v2f16 r0, r0^.h00, 0x44000000.h11` (`* 4.0`), `FROUND.v2f16.rtn`,
  `FADD.v2f16 r0, r0^.h00, u2.w0` (`+ 0.05`), `F16_TO_S32.rtz`,
  `IADD_IMM.i32 #0x1`, `ICMP_OR.u32.eq.m1` against an immediate byte and
  two `MUX.v2i16`. IS: the floors of the struct members as pairs
  (`FROUND.v2f16.rtn r1, r0.h10`), member compares as
  `FCMP_OR.v2f16.eq.m1` folded with `LSHIFT_AND.v2i16`, the int member as
  `ICMP_OR.u32.eq.m1`.
- **K (built-ins of constants).** No kernel word of the constant: Mesa
  folds it and keeps only what reads run-time values. `ks_rnd_all2` (13
  words) is `S32_TO_F32` of an int uniform, `FMA.f32 .., u2.w1` by the
  folded constant, then one `exp2` (`FMA_RSCALE.f32`, `F32_TO_S32`,
  `FEXP.f32`). `kh_const_sin_vec2` (13) has no `sin`: the folded values sit
  in FAU words and only the highp `isOk`'s `FMA.f32 .abs`, `FADD.f32`,
  `FCMP_OR.f32.ge.m1` remain. `kn_inter_76` (16) has no compare of the two
  constants; the rest is `FROUND.f32.rtz`, `FCMP_OR.v2f16.ge.m1`,
  `S16_TO_S32` + `CSEL.u32.eq`. `kb_rnd_all13` (43) folds the repeated
  constant tree and still draws `sin`/`cos`/`tan` and two `exp2` kernels of
  the varying-dependent part. The folded value must have Mesa's bits:
  fp16 for a mediump op after `nir_lower_mediump` (the value Mesa's
  constant folder gives for the 16-bit op), fp32 for highp.
  `ke_rnd_all31` ends in a `TEX_SINGLE .. 2d.computed_bias` (5h-f's TK1
  bias) and `kr_rnd_all6` in an `if` with fp32 `asin`/`atan` and a
  computed `2d.computed` texture: they also need G/A and 5h-f.
- **X (dynamic index selects).** Mesa lowers the indirect deref to a
  `bcsel` chain on `ilt(idx, k)`: `ICMP_OR.s32.lt.m1 r2, u2.w0,
  0x1000000.b3, r1` (the constant from a byte of an immediate table word),
  then `MUX.v2i16 r2, r0.h11, r0.h00, r2^.h00` on fp16 lanes (XV, XM: a
  whole column pair `MUX.v2i16 r2, r1, r0, r3.h00`). XT builds the range
  tree with `LSHIFT_OR.i32 r5, r4, 0x0.b00, r3` and `LSHIFT_AND.i32 ..
  r4.not` before each `MUX.v2i16`. XA selects the **fp32 loaded words**
  with `CSEL.u32.eq r6, r1, 0x0, r4, r2` and narrows after the select
  (`FADD.f32 r6.h0`), then pairs with `MKVEC.v2i16` (59 words).
- **S (16-bit mask selects).** SV: `FCMP_OR.v2f16.lt.m1 r4, 0x0,
  r4^.h00, 0x0`, then `MUX.v2i16 r0, r3^.h10, r0^.h10, r4.h00` per pair
  (arms' lanes as the swizzle reads them). SI: the arms are fp32 words
  converted `F32_TO_S32.rtz`, the mask widened `S16_TO_S32 r0, r0^.h0`, a
  `CSEL.u32.eq r1, r0, 0x0, r2^, r1^` per lane, then `S32_TO_F32` and the
  narrowing. SB: `MUX.v2i16 r1, r2^, r1^, r4.h00` of compare-mask pairs,
  then `MUX.v2i16 .., 0x0, 0x3C000000.h11` to the colour. SA: an
  `FMAX.v2f16 .abs` tree, `FCMP_OR.v2f16.lt.m1 .., 0x2E660000.h11`,
  `MUX.v2i16` of the arms, `LSHIFT_AND.v2i16` of the per-element results.
- **A.** `at_atan_vec2` (37): `FRCP.f16` of each lane,
  `FCMP_OR.v2f16.ge.m1 r2, 0x3C000000.h11, |x|` on the pair, two
  `MUX.v2i16` (x or 1/x), `MKVEC`, the polynomial as `FMA.v2f16` on FAU
  coefficients (`u2.w0` .. `u4.w0`), `MUX.v2i16 r2, u4.w1, 0x0, r2^` (the
  pi/2 offset), and copysign by `LSHIFT_AND.v2i16 .., u5.w0` /
  `LSHIFT_OR.v2i16`. `af_faceforward_vec2` (26): the dot as
  `FMA.v2f16 .h00` products, `FCMP_OR.v2f16.lt.m1 r2, r2^.h00,
  r3^.neg.h00`, `FADD.v2f16 r4, r1.neg.h00, 0x0.neg` (`-N`) and
  `MUX.v2i16` per lane.
- **G.** `g_acos_vec2` (33) is fp32 throughout although mediump: per lane
  `FMA.f32 r0, |x|, u2.w0, u2.w1` .. the polynomial, `FADD.f32 r2,
  0x3F800000, |x|.neg`, `FRSQ.f32` + `FRCP.f32` (the `sqrt`), the sign as
  `FCMP_OR.f32.lt.f1` twice and `FADD.f32 r1, r1^, r2^.neg`, the final
  `FMA.f32 r0, sign.neg, r0^, u4.w0` (pi/2), then `FADD.f32 .h0` narrowing
  and `MKVEC.v2i16`.
- **CK.** `ck_exp_highp_vec2` (20): `FMA.f32 r0, x, u2.w0, 0x0.neg`
  (log2 e from the FAU), the scale word moved once (`MOV.i32 r2, u2.w1`),
  `FMA_RSCALE.f32 r0, r0^, 0x3F800000, 0x0.neg, r2`, `F32_TO_S32`,
  `FEXP.f32` per lane, then `FADD.f32 .h0` and `MKVEC.v2i16`.
- **R.** `r_rgb_to_hsl` (36): `FMIN.v2f16`/`FMAX.v2f16` trees,
  `FADD.v2f16 r4, r2.h00, r3.h00` (`max + min`), a `MUX.v2i16` of the two
  denominators on `FCMP_OR.v2f16.lt.m1`, then `FRCP.f16 r4, r4^.h00` of
  that select and `FRCP.f16 r6, r6^.h00` of `max - min`, products by
  `FMA.v2f16`.
- **FN.** `fn_rnd_cond15` (16): `FCMP_OR.f32.ne.m1 r0, u3.w0, r0^, 0x0` of
  a uniform word against the loaded fp32 lane, a second `FCMP_OR.f32.ne.m1`
  of an `S32_TO_F32` uniform accumulated onto it, and a mediump
  `FCMP_OR.v2f16.ne.f1 r0, u2.w0.h00, r0^.h00`.

## 5. Lowering steps

"Forecast" is the HOST-ONLY number of cases that leave this text, out of
the 644 at `45cc999e7`: an upper bound. A case passes only if nothing
refuses after the step and the board draws the right pixels. Every
step moves its references in `tests/mali_deqp_b/mali_deqp_fsarx.rs` (to `LOWERED`,
`DIFFERS`, or to the new text in `REFUSED`) in its own commit.

| Step | Clusters | Where in `nir_fs.rs` | Change | References | Forecast | dEQP groups |
|---|---|---|---|---|--:|---|
| **FX1** | I4, I3, I2, IS, IM | `walk_nodes`, `Fceil\|Ffloor` arm (`:9122`, raise `:9141`) | Accept a computed fp16 lane (`Fadd`/`Fmul` of a narrowed varying lane and a constant) as `floor`'s operand: `FROUND.v2f16.rtn` on the pair op's result. The conversion `F16_TO_S32.rtz` per lane and the 32-bit `ICMP_OR/ICMP_AND.u32.eq.m1` against the int uniform's words with `LSHIFT_AND.i32` joins are the walk's existing int compares (5c's FS-FR); the colour's `b2f` of the 32-bit mask is **5d's F2C-5..7** (`lane_tree` last arm). Probe: 156 of 162 move to `ColourForm` with this arm alone | **`i2_conv_float_ivec2`, `i3_conv_float_ivec3`, `i4_conv_float_ivec4`, `im_max_draw_buffers`, `is_struct_local_eq`**; `deqp_arith_isok_int_round_fs_mediump`, `deqp_arith_other_ffloor_fs_none` | **162** (compile: 0 before 5d; IS 6 need FX4) | `swizzles.vector_swizzles` 93, `conversions` 53, `builtin_variable` 8, `struct` 6, `functions` 2 |
| **FX2a** | KN | `Fne` arm (`:9707`, raise `:9720`) | Fold a float `!=` of two constants to the bool constant before the arm (no libm: an exact compare of the two values at the op's bit size) | **`kn_inter_76`**; `deqp_arith_random_fne_fs_mediump` | **22** | `random.conditionals` 15, `fragment_ops.interaction` 5 |
| **FX2** | KS, KE, KR, KH, KB | `Fsin\|Fcos\|Flog2` (`:9484`), `Fexp2` (`:9523`), `Frsq\|Fsqrt` (`:9626`) arms, `Fs::lane32` (`:5195-5233`), `builtin16` (`:1677`) | Fold each built-in of a constant with Mesa's bits through `mesa_fold.rs` (the `libm-fold-helper` helper: fp16 for a mediump op as `nir_lower_mediump` leaves it, fp32 for highp), then go on with the constant; the highp `all`/`any` of constant compares in `lane32` too. Shares the helper and its rule with constres CF-B/C/D, negzero N1/N2 and 5g's FO2a | **`ks_rnd_all2`, `ke_rnd_all31`, `kr_rnd_all6`, `kh_const_sin_vec2`, `kb_rnd_all13`**; `deqp_arith_constexpr_*_fs_highp`, `deqp_constres_cfd_trig_fragment_3`, `deqp_constrnd_rnd_fragment43` | **175** (KS 75, KE 42, KR 28, KH 20, KB 10) | `random.*` 155, `constant_expressions` 19, `misc` 1 |
| **FX3** | XV, XM, XT, XA, XS, XL | `Bcsel` arm (`:9427`, raise `:9473`): a `bool32` condition (int compare, `iand` of compares) with non-constant arms | `ICMP_OR.s32.lt.m1` of the index word against a byte of an immediate table word; `MUX.v2i16` of fp16 lanes or whole pairs (XV, XM, XT; XT's `LSHIFT_OR/AND.i32` range tree), `CSEL.u32.eq` of fp32 varying words narrowed after the select (XA); an undef arm is the other arm (XM, XT). XL: `CSEL.u32` of an int product on a bool word | **`xv_vec2_direct_dyn`, `xm_mat2_dyn_static`, `xt_float_dyn_static`, `xa_vec2_dyn_read`**; `deqp_idxloc_fs_*`, `deqp_loops2_fs_idx_*`, `deqp_fsintres_idx_*`, `deqp_posvaryres_var_*`, `deqp_fr6u_struct_*_nsa_dyn`, `deqp_loops2_fs_{do,for}_dyn_select_iteration_count` | **119** (all board NS) | `indexing` 111, `struct` 5, `loops` 3 |
| **FX4** | SV, SI, SB, SA, SH (+ IS after FX1) | `Bcsel` arm: a `mask16` condition with two non-constant arms | `MUX.v2i16` of the arms' pairs on the 16-bit mask (SV, SB); int arms: `F32_TO_S32.rtz`, `S16_TO_S32` of the mask, `CSEL.u32.eq` per lane, `S32_TO_F32` (SI); a compare of an `Fmax/16` tree (SA) | **`sv_sel_vec3`, `si_sel_ivec3`, `sb_sel_bvec3`, `sa_arrarg_local_in`**; `deqp_arith_op_selection_select_fs_*`, `deqp_arith_other_bcsel_fs_*` | **33** (+6 IS) | `operator.selection` 28, `functions.array_arguments` 4, `algorithm` 1 |
| **FX5** | AT, AF | `Bcsel` arm (after FX4), the `Frcp` of a varying lane (exists) | `atan`'s range select and polynomial on FAU coefficients, copysign by `LSHIFT_AND/OR.v2i16`; `faceforward`'s `MUX.v2i16` of `N`/`-N`. Arith step 7. The `atan2` and highp forms: byte-compare the existing `deqp_arith_op_angle_atan2_fs_*` | **`at_atan_vec2`, `af_faceforward_vec2`**; `deqp_arith_op_angle_{atan,atan2}_fs_*`, `deqp_arith_op_geometric_faceforward_fs_*` | **32** | `operator.angle_and_trigonometry` 16, `random.trigonometric` 8, `operator.geometric.faceforward` 8 |
| **FX6** | G | `Fsign` highp arm (`:9677`, raise `:9678`); `:9687` (sign of a constant: FX2's fold) | the fp32 `sign` (`FCMP_OR.f32.lt.f1` twice, `FADD.f32 .neg`) through `Fs::op32`/`alu32`, and the fp32 `acos`/`asin` chain (`FRSQ.f32`, `FRCP.f32`, `FMA.f32` polynomial) narrowed at the colour. Arith step 7's `acos asin`, highpfs HF1's `sign` | **`g_acos_vec2`**; `deqp_arith_op_angle_{acos,asin}_fs_*`, `deqp_arith_op_common_sign_fs_highp`, `deqp_highpfs_hp_sign_vec3` | **32** | `acos` 8, `asin` 8, `sign.highp` 4, `random` 12 |
| **FX7** | CK | `Fsin\|Fcos\|Flog2` (`:9507`), `Fexp2` (`:9550`) arms | a kernel of a computed fp16 lane (`F16_TO_F32` widening, as the uniform case does), of `I2f` (`S32_TO_F32` then the fp32 kernel), and highp `exp` (`FMA.f32 x, log2e` from the FAU, the scale word moved once, `FMA_RSCALE.f32`/`F32_TO_S32`/`FEXP.f32` per lane). Arith 1b's random half; HF1's `exp` | **`ck_exp_highp_vec2`**; `deqp_highpfs_hp_exp_{float,vec3}`, `deqp_arith_other_fsin_fs_none`, `deqp_intval3_rsg_exp76_fs` | **33** | `random.trigonometric` 13, `random.exponential` 9, `flush_finish` 5, `exp.highp` 4 |
| **FX8** | R | `Frcp` arm (`:9248`, raise `:9295`) | `FRCP.f16` of any computed fp16 lane (a sum, a select, a kernel of a uniform) beside AR3's product; `FRCP.f32` of a highp `mat3` word (AR4, `ar4dyn`); `1/gl_FragCoord.w` (arith 1a) | **`r_rgb_to_hsl`**; `deqp_arithres_matdiv_hp_mat3_*`, `deqp_ar4dyn_mat3_mat3`, `deqp_arith_other_frcp_fs_none`, `deqp_arith_random_frcp_fs_mediump` | **16** | `random.trigonometric` 8, `matrix.div*` 4 |
| **FX9** | V | `lane_tree` kernel refusal (`:14927`), `vectorise` (`:12887`) | AR1's open parts (arithres 4.3): `tan`'s interleaved reductions, `FRCP.f16` per cosine half and the reassociated quotient; `pow`'s `log2`s, second load, `exp2` halves | `deqp_arithres_fsvec_{tan,pow}_vec4`, `deqp_highpfs_hp_{tan,pow}_vec3` | **14** | `tan` 9, `pow` 4 |
| **FX10** | FN | `Fne` arm (`:9720`) | `FCMP_OR.f32.ne.m1` of a uniform word (or a constant) against the varying's fp32 word; the mask's `MUX.v2i16` as for two varyings. Arith step 3's operand rule | **`fn_rnd_cond15`** | **6** | `random.conditionals` 5, `functions.control_flow` 1 |
| | | | | | **644** | |

## 6. Order, and conflicts with trains 5d, 5h-f and 5g

All ten steps edit `nir_fs.rs`. Train 5d holds it (with `link.rs` and
`mesa_fold.rs`); 5h-f and 5g queue behind 5d on the same file. So the FX
steps form trains that start **after 5d merges**, and serialize with 5h-f
and 5g on the file.

- **5d (FC-R5, FC-R6, FC-R4, FC-F2C).** Two real dependencies, one
  textual:
  - FX1's cases finish only through F2C-5..7 (`lane_tree`'s last arm: a
    `B2f`/`Bcsel` of a 32-bit mask). FX1 after 5d; if FX1 goes first, its
    162 cases move to `ColourForm` and compile none.
  - FX2 calls `mesa_fold.rs`, which 5d edits: after 5d.
  - FX3-FX5 add forms to `walk_nodes`' `Bcsel` arm; 5d's F2C edits
    `lane_tree`'s `Bcsel`/`B2f` arms and `Fs::op`'s `fmul(b2f(a), b)` select
    chain (`mali-fcf2c-lowering.md`). The nodes FX3-FX5 make are drawn by
    those `lane_tree` arms: rebase onto 5d and rerun
    `mali_deqp_fcf2c.rs`.
- **5h-f (texmisc-lower-2..6, TM1, TM2).** No FX step edits the texture
  arms (`Tex2DProj`, `Tex2DBias`, `LodMode::ComputedBias`) or the
  `gl_FragCoord` fp16 forms. Two FX2 references depend on them for a pass:
  `ke_rnd_all31` ends in a computed-bias `texture2D` (texmisc-lower-4) and
  `kr_rnd_all6` in a computed `texture2D`. Only textual merge conflicts in
  `walk_nodes` are expected; either order works.
- **5g (FsOperandForm FO1-FO9, two_rnd_tex112, VR1 inflow, VL-X, IR-X,
  PV-P5).**
  - FX9 edits `vectorise` next to FO9 (`Fexp2` of unaligned varying
    lanes, fsopform section 5): the same per-lane fp32 kernels narrowed in
    pairs. Do FX9 in or after 5g, one author for `vectorise`'s kernel arms.
  - FX2 shares the `mesa_fold.rs` fold rule with FO2a (constant
    reassociation with Mesa's fp16 rounding): the same helper, one rule.
  - FO6 (`b2f` of an `isOk` mask of int-converted lanes, `lane_tree` `B2f`
    arm) and FX1 both draw `isOk` harnesses: FX1's 16-bit `FROUND` and 32-bit
    `ICMP`, FO6's 16-bit `FCMP` and `LSHIFT_AND.v2i16`. Different arms;
    land FX1 after 5d and rerun `mali_deqp_fsopform.rs`.
- **Proposed order and trains** (cumulative fragment forecast in brackets):
  1. **Train 5i** after 5d (and 5g if it is ready first): FX2a (22,
     [622]), FX2 (175, [447]), FX1 (162, [285]), FX10 (6, [279]). The
     constant folds and the `isOk` floor: one `mesa_fold.rs` caller and two
     small arms.
  2. **Train 5j** after 5i: FX3 (119, [160]), FX4 (33 + IS, [127]), FX5
     (32, [95]): the `Bcsel` arm in three commits; below 100 here.
  3. With 5j or after: FX6 (32, [63]), FX7 (33, [30]), FX8 (16, [14]).
  4. FX9 (14, [0]) in 5g or after it.

  By cases, FX2 (with FX2a) is first (197) and FX1 second (162). Both wait
  for 5d. Every forecast is an upper bound: section 23
  of `mali-deqp-families.md` measured train 5a's at 73 % of its forecast.

## 7. Caveats

- HOST-ONLY: the host library reads black pixels, so only compile and link
  outcomes are real. Forecasts count cases that leave this text, not passes.
- Only FX1's next refusal was measured (by opening its arm). The other
  steps' next texts are not known; the random programs (K, CK, R, FN, part
  of G and A) finish only when every op in them is lowered.
- The X cluster is all NotSupported on the board: the board's NS is this
  refusal, so lifting it can turn them into passes or fails; the
  `idxloc`/`loops2` designs describe the same chains from the loop side.
- The operand kinds come from a probe at eight sites (section 1); the
  clusters at `:5233`, `:1691`, `:9678`, `:14927`, `:12887` were split by
  case group and source, not by a probe.
- The references are drawn on the G610 only; their G310 check is still to
  do (the `g310-equiv` items).
- 645 (section 23) against 644 here: the one case is not named (no
  per-case measure of section 23 is kept).
