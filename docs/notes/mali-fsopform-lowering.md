<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): fsopform, the fragment operand-form (`FsOperandForm`) residue after train 5a, a lowering design

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `8f9651ce`, `48c048c0`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item `fsopform-refs`. This note is **HOST-ONLY**: a design and
Mesa references. It changes no compiler code, and nothing ran on a board.

**Step FO1 is done** (plan #494, item `fix-fsopform-admit`): section 7 says
what the gate admits now and how its refusal waits for the link. Sections
0 to 6 are the design as it was written and are not updated.

Host-measure-5 (`mali-deqp-families.md` section 22, at `34e59c8df`, after
train 4) found that `FsOperandForm` was the first refusal of **231**
must-pass dEQP-GLES2 cases, and that no train step named them. At the
integration tip `ccc1dc05` (train 5a merged), the same measure gives
**176**. This note:

- lists the 176 by shape and refusal site;
- draws 31 Mesa 26.2.1 references for the shapes that no reference
  covered (`tools/mali/testdata/deqp_fsopform_*`, pinned by
  `tests/mali_deqp_nir/mali_deqp_fsopform.rs`);
- gives every shape a step (FO1-FO9).

The text is `MaliError::FsOperandForm` (`mod.rs:543`):

> Valhall: a fragment shader operand of a form or in a place no reference
> draws (a lane alone first in a sum, a uniform first) is not lowered yet

Earlier work on this text is `mali-opform-lowering.md` (classes MA, MB,
SA, NS, AB, NF, X2, OB, HO, HS, MM, BM, NM, IF, SO, CN and SC, and steps
O1-O8). Of those steps, these have landed:

- in train 3a: O2 (uniform matrix only) and O3 (HS);
- in train 3c: O4, O6, O8-SC and O8-SO.

These remain open: O1 (the general per-read lane regrouping), O2's
constant matrix, O3-HO, O5, O7 and O8-CN (section 10 of that note).
`mali-arith-lowering.md` step 4 (the pair trees, A4a/A4b) is the same
mechanism as O1.

Citations are `<file>:<line>` under `src/shaderc/online/mali/` at
`ccc1dc05` (`ccc1dc05fe8fc083c23f1fdcd43a1236f9a991c7`). Mesa's words are
quoted from the `text` of the references' own `.expect.json`, which is Mesa
26.2.1's disassembler output.

## 0. Summary

1. **176 cases, 177 programs, 6 sites.** All 176 fail on the NanoPC-T6
   board, and the host refuses each in the fragment shader. There are 177
   programs because `attribute_location.bind_time.reattach` links two;
   its second is `attribute_location.bind.vec2`'s.
   - **152** stop at the productions gate of `select`
     (`nir_fs.rs:15454`, the `return` of `if f.prods & !admitted != 0`).
   - **8** stop in `lane_tree`'s `B2f` arm (`:14450`).
   - **7** stop in `cmp_node` (`:13955` 6, `:13951` 1).
   - **5** stop at the two-load check after `vector_mates` (`:15344`).
   - **4** stop in `vectorise`'s `Fexp2` arm (`:12579`).
2. **From 231 to 176.** Train 5a's five commits landed between
   `34e59c8df` and `ccc1dc05`: FC-R1, FC-R2, AR-AR1, IR-R1 and AR-AR3. The
   whole host refusal count fell from 3,573 to 3,286 over the same span.
   The 231 cases of section 22 were not re-measured at `34e59c8df`, so
   this note does not split the 55-case drop by case. The table here
   accounts for the 176 measured at `ccc1dc05`.
3. **The gate's 152 are opform's open classes.** At the gate, the probe
   printed the productions that `ADMITTED` and its extensions lack
   (section 2). They are opform's MA, MB, OB, HO, NS, SA, CN, NF and AB,
   and MB's FMA form. These are the forms opform left to O1, O2-constant,
   O3-HO and O8-CN.
4. **With the gate off, 54 of the 152 are already byte-equal to Mesa.**
   Section 1 describes the run: a throw-away copy, and a Mesa reference
   drawn for every one of the 176 programs. Of the other gate cases:
   - 63 compile with other words than Mesa's;
   - 21 stop at another text: `ColourForm` 11, `MixedPrecision` 9 and
     `ControlFlow` 1;
   - 13 of the 14 HO cases stop at `FsVaryingLoad` 11 or
     `Defect(Operand)` 2, and the fourteenth has no Mesa reference
     (section 2);
   - 1 compiles but has no Mesa reference to compare with: Mesa refuses
     its link (section 2).

   So the first step (FO1) is an admission rule with no new emission. It
   must admit exactly the 54 and keep the 63 refused (section 5).
5. **31 new references, 36 cases already covered.** Thirty-six of the 176
   cases have a program whose vertex and fragment sources equal those of
   an existing reference. The 31 new pairs give every shape and every
   sub-form of section 5 at least one reference. All 31 refuse at
   `ccc1dc05` with the whole `FsOperandForm` text, at the site named for
   them.
6. **Criterion c2.** Each step's forecast is the number of cases that
   leave this text (section 5):
   - FO1 takes the text from 176 to 122.
   - FO1 plus the small fixed-site steps FO6, FO7 and FO9 take it to 103.
   - If FO1's rule also admits the 21 cases that stop at another text
     (FO4), it falls to **82**, under the 100 line.

## 1. What was measured

- **The run.**
  `tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --out <dir> --jobs 3 --chunk 100`
  ran at `ccc1dc05` over the default slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608` (NanoPC-T6). The
  script prepared VK-GL-CTS `93bca01` itself. The run gave 10,597 cases,
  and 3,286 of them had a host refusal. Then
  `python3 -I tools/mali/host-rank.py <dir>` put this text at rank 6 with
  **167** cases. The tool truncates texts, and the same text appears
  again at rank 26 with **9** more cases. Together they are **176**, all
  in stage fs.
- **The site.** Each of the 177 programs was compiled with
  `tests/mali_corpus_diff.rs` (`mali_ref::compile_pair`, the GL link
  path). This ran in a scratch copy of the tree in `$TMPDIR`. In that copy
  each of the 27 `Err(MaliError::FsOperandForm)` raises of `nir_fs.rs`
  printed `file!():line!()`, and no line moved. At the gate the copy also
  printed `f.prods & !admitted`, decoded as `Form@Place`
  (`bit = form * 10 + place`, `nir_fs.rs:1123`/`:1144`). Every program
  printed exactly one site, so no raise was recovered by a caller. The
  copy was not committed.
- **Gate off, against Mesa.** All 177 programs were drawn with
  `tools/mali/deqp_ref.sh --instrument shim` into a scratch directory.
  One draw failed: `linkage.varying_type_mismatch_2`, whose link Mesa
  refuses, as the case expects. The same copy then had the gate switched
  off (`if false && f.prods & !admitted != 0`), and each program was
  byte-compared with its Mesa words (`mali_corpus_diff`, EQUAL, DIFFER or
  REFUSED).
- **Unlanded work.** Two finished items of plan #367 have not landed:
  `lower-train-5` (`ba3316bc`) and `apply-g1` (`8f9651ce`). Their `src/`
  diffs, applied onto `ccc1dc05`, leave all 176 at this text, and
  `tests/mali_deqp_nir/mali_deqp_fsopform.rs` passes on both.
- **The Verdin iMX95.** The G310's words equal the G610's
  (`mali-g310-vs-g610.md`), so the same steps serve both boards. These
  references are not yet in a G310 check (`g310-equiv-5`'s list).

## 2. The 176 cases, by shape

"Site" is the raise at `ccc1dc05`. "Productions" is what the gate
printed. "Gate off" is the outcome with the gate switched off, compared
with Mesa's words: = byte-equal, ≠ other words, or the text it stops at
next. "Refs" names references whose pair is one of the cases: this
item's are **bold**, earlier ones plain. Group names drop
`dEQP-GLES2.functional.`.

| Shape | Productions / site | What the walk meets | Cases | Gate off | dEQP groups | Refs |
|---|---|---|--:|---|---|---|
| MA | `Mk@AddA` | a `vec2` of halves of two words (`MKVEC`) first in a sum | **28** | = 22, ≠ 5, `ColourForm` 1 | `shaders.random` 19, `fragment_ops.interaction` 5, `shaders.matrix.post_{increment,decrement}` 4 | **`ma_rnd_expr3`, `ma_inter_25`, `ma_rnd_swz0`, `ma_inter_95`**; `deqp_highpfs_m4_{postdec,postinc}`, `deqp_irdef_mat4_postdec` |
| MB | `Mk@MulB` | such a `vec2` second in a product (`float / vecN`: the reciprocals' `vec2`) | **25** | = 11, ≠ 9, `ColourForm` 4, `ControlFlow` 1 | `shaders.random` 19, `operator.binary_operator.div` 4, `fragment_ops.interaction` 2 | **`mb_div_float_vec3`, `mb_div_float_vec4`, `mb_inter_45`**; `deqp_arith_random_storeoutput_fs_mediump`, `deqp_intrnd_dead_cond_fs`, `deqp_kfold_c_conv74_fs`, `deqp_ctrlres_vs_one_side_lane` |
| MF | `Mk@FmaB` 10, `Mk@MulB`+`Mk@FmaB` 10, `Mk@AddA`+`Mk@FmaB` 3 | the `vec2` as an FMA's multiplicand: `mix`, `reflect`, `mat3`/`mat4` division | **23** | = 7, ≠ 14, `MixedPrecision` 2 | `shaders.matrix.div{,_assign}` 10, `operator.common_functions.mix` 5, `operator.geometric.reflect` 2, `shaders.random` 6 | **`mbf_matdiv_mat3`, `mbf_mix_vec3`, `mbf_rnd_expr51`, `mafma_rnd_exp9`**; `deqp_arith_op_common_mix_fs_mediump`, `deqp_arith_op_geometric_reflect_fs_{mediump,highp}`, `deqp_irindex4_u1_div{,assign}_mediump`, `deqp_misc2_algebraic_random13`, `deqp_intrnd_dead_bool_cmp_fs` |
| OB | `Op@AddB` | an operation's result second in a sum, outside opform O2's uniform-matrix rule | **22** | = 2, ≠ 15, `MixedPrecision` 5 | `shaders.random` 12, `shaders.matrix` 8 (`const_*_mat3_float`, `const_*_mat4_mat4`, the `highp mat3` ones), `fragment_ops.interaction` 2 | **`ob_rnd_expr0`, `ob_matmul_const_mat4`, `ob_matadd_highp_mat3`**; `deqp_arith_matrix_storeout_fs_mediump`, `deqp_constres_sf_mul_uniform_highp_mat3`, `deqp_kfold_k2_neglit_conv_fs`, `deqp_posvary_flat_sep_kau_bs26` |
| HO | `HalfSwapped@Output` | a varying's swapped pair as an output word (`vec4(c, c, b, a)`, `a_0.yx`) | **14** | `FsVaryingLoad` 11, `Defect(Operand)` 2, (no Mesa words) 1 | `shaders.return.*_never` 4, `shaders.random` 6, `attribute_location` 2, `fragment_ops.interaction` 1, `shaders.linkage` 1 | **`ho_rnd_expr89`, `ho_inter_39`**; `deqp_opform_ret_never`, `deqp_varyres_ret_never`, `deqp_arith_other_storeoutput_fs_none`, `deqp_cfdead_fs_colour_stored_again` |
| NS | `Mk@NegSrc` 6, `Splat@NegSrc` 2, `Splat@NegSrc`+`Op@AddB` 3 | a pair or a splat under `fneg` | **11** | = 4, ≠ 6, `MixedPrecision` 1 | `shaders.matrix.sub` 5, `operator.unary_operator.minus` 2, `shaders.random` 4 | **`ns_rnd_expr64`, `ns_matsub_const_mat2`, `ns_matsub_const_mat3`**; `deqp_arith_op_unary_unary_minus_fs_mediump` |
| MAOB | `Mk@AddA`+`Op@AddB` 6, `Mk@AddA`+`Mk@NegSrc`+`Op@AddB` 2, `Mk@NegSrc`+`Op@AddB` 1 | MA and OB in one colour | **9** | = 2, ≠ 7 | `shaders.random` 9 | **`maob_rnd_cond40`, `maob_rnd_expr1`**; `deqp_mixprec2_rnd_swz4` |
| CN | `Const@NegSrc` with others (5 sets) | a constant/lane pair under `fneg` | **9** | = 1, ≠ 2, `ColourForm` 6 | `shaders.random` 9 | **`cn_rnd_expr5`, `cn_rnd_expr59`**; `deqp_opform_rnd_constneg85` |
| SA | `Splat@AddA` 4, `Splat@AddA`+`Mk@NegSrc` 2 | a lane in both halves first in a sum (`float + vec4`, `float - vec3`) | **6** | = 4, ≠ 2 | `operator.binary_operator.{add,sub}` 6 | **`sa_add_float_vec4`**; `deqp_highpfs_pt_sub_float_vec4`, `deqp_arith_op_binary_sub_fs_mediump` |
| NF | `Neg@FmaC` 2, `Mk@NegSrc`+`Neg@FmaC` 1 | a negation as an FMA's addend | **3** | = 1, ≠ 1, `MixedPrecision` 1 | `shaders.random` 2, `operator.geometric.cross.highp_vec3` 1 | **`nf_rnd_expr40`, `nf_cross_highp`** |
| AB | `Mk@AbsSrc`+`Abs@FmaA` | `abs` of a pair under the colour's FMA | **2** | ≠ 2 | `operator.common_functions.abs` 2 | `deqp_arith_op_common_abs_fs_mediump` |
| BM | `nir_fs.rs:14450` | `lane_tree`'s `B2f` arm: the 16-bit mask is no `Fcmp` (an `isOk` of an int- or bool-converted lane) | **8** | (not the gate) | `shaders.conversions.vector_combine` 5, `matrix_combine` 3 | **`bm_conv_float_int_vec2`, `bm_conv_mat4`**; `deqp_opform_conv_vec3`, `deqp_arith_other_storeoutput_fs_mediump` |
| IF | `nir_fs.rs:13955` 6, `:13951` 1 | `cmp_node` of a flattened `if`: an operand that is not a constant, a uniform half or a pair-read varying lane (`:13955`), or a varying lane converted alone (`:13951`) | **7** | (not the gate) | `shaders.return.*_dynamic` 3, `fragment_ops.interaction` 2, `shaders.random.conditionals` 2 | **`if_inter_21`**; `deqp_opform_ret_dynamic`, `deqp_ctrlres_fs_float_ne_const_nested`, `deqp_mixres_rnd_block_store` |
| TV | `nir_fs.rs:15344` | two varyings' lanes taken apart by `vector_mates` (`two_loads && pr.apart`): their loads and the vertex stage are not Mesa's yet | **5** | (not the gate) | `shaders.matrix.{add,sub}.dynamic_*_mat4_float` 4, `shaders.random.texture` 1 | **`two_rnd_tex112`**; `deqp_irdef_mat4_float_lowp`, `deqp_highpfs_m4_{add_lowp_float,sub_float}`, `deqp_irindex_mat4_pair_unread` |
| X2 | `nir_fs.rs:12579` | `vectorise`'s `Fexp2` pair: varying lanes that are not one aligned pair (`.yzwx`, `.zxy`) | **4** | (not the gate) | `operator.exponential.exp2` 4 | **`x2_exp2_vec4`**; `deqp_arith_op_exponential_exp2_fs_{mediump,highp}` |
| | **total** | | **176** | gate: = 54, ≠ 63, other text 21 (+ HO 14) | `shaders.random` 88, `shaders.matrix` 32, `shaders.operator` 26, `fragment_ops.interaction` 12, `shaders.conversions` 8, `shaders.return` 7, `attribute_location` 2, `shaders.linkage` 1 | |

The cases of each shape (each `fragment` in the random groups is
`fragment`, never `vertex`, unless named):

- **MA** (28): `fragment_ops.interaction.basic_shader.{25,48,50,55,95}`;
  `shaders.matrix.post_{decrement,increment}.dynamic_{lowp,mediump}_mat4_fragment`;
  `shaders.random.basic_expression.combined.{3,23,56,77,98}`,
  `.fragment.{3,23,77,98}`; `shaders.random.comparison_ops.fragment.3`;
  `shaders.random.conditionals.combined.57`, `.fragment.{38,57}`;
  `shaders.random.scalar_conversion.{combined,fragment}.{3,90}`;
  `shaders.random.swizzle.fragment.{0,3}`.
- **MB** (25): `fragment_ops.interaction.basic_shader.{45,80}`;
  `shaders.operator.binary_operator.div.{lowp,mediump}_float_{vec3,vec4}_fragment`;
  `shaders.random.basic_expression.combined.{11,15,19,55,63}`,
  `.fragment.{11,15,19,63,70}`; `shaders.random.comparison_ops.fragment.{14,28}`;
  `shaders.random.conditionals.combined.66`, `.fragment.{4,66}`;
  `shaders.random.scalar_conversion.{combined,fragment}.{70,74}`.
- **MF** (23): `shaders.matrix.div.{dynamic,uniform}_{lowp,mediump}_mat3_mat3_fragment`,
  `div.dynamic_{lowp,mediump}_mat4_mat4_fragment`,
  `div_assign.dynamic_{lowp,mediump}_{mat3,mat4}_fragment`;
  `shaders.operator.common_functions.mix.{highp,lowp,mediump}_vec3_fragment`,
  `mix.{lowp,mediump}_vec3_float_fragment`;
  `shaders.operator.geometric.reflect.{highp,mediump}_vec3_fragment`;
  `shaders.random.basic_expression.{combined,fragment}.51`;
  `shaders.random.comparison_ops.fragment.13`;
  `shaders.random.{exponential,texture,trigonometric}.fragment.9`.
- **OB** (22): `fragment_ops.interaction.basic_shader.{6,26}`;
  `shaders.matrix.add.const_{lowp,mediump}_mat3_float_fragment`,
  `add.uniform_highp_mat3_{float,mat3}_fragment`,
  `mul.const_{highp,lowp,mediump}_mat4_mat4_fragment`,
  `mul.uniform_highp_mat3_float_fragment`, `sub.uniform_highp_mat3_mat3_fragment`;
  `shaders.random.basic_expression.fragment.0`; `comparison_ops.fragment.10`;
  `{exponential,texture,trigonometric}.fragment.67`;
  `scalar_conversion.{combined,fragment}.{1,10}`; `swizzle.fragment.{14,40}`.
- **HO** (14): `attribute_location.bind.vec2`,
  `attribute_location.bind_time.reattach` (its second program is
  `bind.vec2`'s); `fragment_ops.interaction.basic_shader.39`;
  `shaders.linkage.varying_type_mismatch_2` (a negative case: Mesa refuses
  the link, so there are no Mesa words);
  `shaders.random.basic_expression.{combined,fragment}.89`;
  `conditionals.{combined,fragment}.45`; `scalar_conversion.vertex.68`;
  `swizzle.fragment.45`;
  `shaders.return.{conditional_return,output_write,output_write_in_func,return_in_static_loop}_never_fragment`.
- **NS** (11): `shaders.matrix.sub.const_{lowp,mediump}_{mat2,mat3}_float_fragment`,
  `sub.uniform_highp_mat3_float_fragment`;
  `shaders.operator.unary_operator.minus.{lowp,mediump}_vec3_fragment`;
  `shaders.random.basic_expression.{combined,fragment}.64`;
  `scalar_conversion.{combined,fragment}.81`.
- **MAOB** (9): `shaders.random.basic_expression.{combined,fragment}.1`;
  `conditionals.{combined,fragment}.{40,42}`; `swizzle.fragment.{1,4,42}`.
- **CN** (9): `shaders.random.basic_expression.combined.{5,43,59,95}`,
  `.fragment.{5,59,95}`; `scalar_conversion.{combined,fragment}.85`.
- **SA** (6): `shaders.operator.binary_operator.add.{lowp,mediump}_float_vec4_fragment`,
  `sub.{lowp,mediump}_float_{vec3,vec4}_fragment`.
- **NF** (3): `shaders.operator.geometric.cross.highp_vec3_fragment`;
  `shaders.random.basic_expression.{combined,fragment}.40`.
- **AB** (2): `shaders.operator.common_functions.abs.{lowp,mediump}_vec3_fragment`.
- **BM** (8): `shaders.conversions.vector_combine.{bool_float_int_bool_to_vec4,bool_float_int_to_vec3,bool_float_ivec2_to_vec4,float_int_to_vec2,vec2_ivec2_to_vec4}_fragment`,
  `matrix_combine.{bool_bvec2_int_vec4_bool_to_mat3,bool_float_int_vec2_bool_bvec2_float_to_mat3,float_ivec3_bvec3_vec4_ivec2_float_vec2_to_mat4}_fragment`.
- **IF** (7): `fragment_ops.interaction.basic_shader.{1,21}` (21 is the
  `:13951` one); `shaders.random.conditionals.{combined,fragment}.39`;
  `shaders.return.{conditional_return,output_write,output_write_in_func}_dynamic_fragment`.
- **TV** (5): `shaders.matrix.{add,sub}.dynamic_{lowp,mediump}_mat4_float_fragment`;
  `shaders.random.texture.fragment.112`.
- **X2** (4): `shaders.operator.exponential.exp2.{highp,mediump}_{vec3,vec4}_fragment`.

Note on `combined` against `fragment`: nine random programs have the same
fragment source as their `fragment` twin. The only difference is the
vertex shader, which in the `combined` case writes some varyings as
constants. With the gate off, the `combined` program is byte-equal and
the `fragment` one differs. The nine pairs are:

- `scalar_conversion.*.1` and `.10`;
- `conditionals.*.40` and `.42`;
- `basic_expression.*.11`, `.15`, `.40`, `.51` and `.98`.

For example, `scalar_conversion.fragment.1` pushes two constant words
(`48c048c0`, `46004600`) that the `combined.1` link folds away. So FO1's
rule must read the linked fragment IR, not the fragment source.

## 3. The references

Each pair is the program dEQP-GLES2 writes for the case, verbatim from
the measure's `.qpa` (`programs/<hash>.vert|.frag`). The `.license` beside
each shader names the case. Each was drawn with
`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_fsopform_<name> --instrument shim`.
That uses the shim that `tools/mali/drm_shim_ref.sh build` made from the
pinned `mesa-26.2.1.tar.xz` (sha256 in `third_party/mesa-26.2.1/UPSTREAM`)
in `$CONNECTED_DEPS_DIR/mesa-shim`, with `--uniform-values` for all 31.
The `.nir.sha` files come from
`tools/mali/nir_refs.sh 'deqp_fsopform_*'` (31 written, 0 errors). No
file was edited by hand.

"fs words" is the `fs.fragment` region's word count (`FS_WORDS` in the
test). "Gate off" is the reference's outcome with the gate switched off
(section 1).

| Reference | Case (`dEQP-GLES2.functional.`) | Shape | Step | fs words | Gate off |
|---|---|---|---|--:|---|
| `ma_rnd_expr3` | shaders.random.basic_expression.fragment.3 | MA | FO1 | 12 | = |
| `ma_inter_25` | fragment_ops.interaction.basic_shader.25 | MA | FO1 | 12 | = |
| `mb_div_float_vec3` | shaders.operator.binary_operator.div.mediump_float_vec3_fragment | MB | FO1 | 19 | = |
| `mb_div_float_vec4` | shaders.operator.binary_operator.div.mediump_float_vec4_fragment | MB | FO1 | 21 | = |
| `mbf_matdiv_mat3` | shaders.matrix.div.uniform_mediump_mat3_mat3_fragment | MF | FO1 | 23 | = |
| `ns_rnd_expr64` | shaders.random.basic_expression.fragment.64 | NS | FO1 | 15 | = |
| `sa_add_float_vec4` | shaders.operator.binary_operator.add.mediump_float_vec4_fragment | SA | FO1 | 15 | = |
| `ob_rnd_expr0` | shaders.random.basic_expression.fragment.0 | OB | FO2a | 9 | ≠ (11) |
| `maob_rnd_expr1` | shaders.random.basic_expression.fragment.1 | MAOB | FO2a | 14 | ≠ (16) |
| `mafma_rnd_exp9` | shaders.random.exponential.fragment.9 | MF | FO2a | 14 | ≠ (15) |
| `ma_inter_95` | fragment_ops.interaction.basic_shader.95 | MA | FO2a | 9 | ≠ (10) |
| `mbf_rnd_expr51` | shaders.random.basic_expression.fragment.51 | MF | FO2a | 17 | ≠ (18) |
| `ma_rnd_swz0` | shaders.random.swizzle.fragment.0 | MA | FO2b | 15 | ≠ (15) |
| `mbf_mix_vec3` | shaders.operator.common_functions.mix.mediump_vec3_fragment | MF | FO2c | 26 | ≠ (27) |
| `mb_inter_45` | fragment_ops.interaction.basic_shader.45 | MB | FO2d | 9 | ≠ (10) |
| `maob_rnd_cond40` | shaders.random.conditionals.fragment.40 | MAOB | FO2d | 11 | ≠ (12) |
| `nf_rnd_expr40` | shaders.random.basic_expression.fragment.40 | NF | FO2d | 17 | ≠ (17) |
| `ob_matmul_const_mat4` | shaders.matrix.mul.const_mediump_mat4_mat4_fragment | OB | FO3 | 7 | ≠ (44) |
| `ns_matsub_const_mat2` | shaders.matrix.sub.const_mediump_mat2_float_fragment | NS | FO3 | 11 | ≠ (13) |
| `ns_matsub_const_mat3` | shaders.matrix.sub.const_mediump_mat3_float_fragment | NS | FO3 | 14 | ≠ (13) |
| `cn_rnd_expr5` | shaders.random.basic_expression.fragment.5 | CN | FO4 | 16 | `ColourForm` |
| `cn_rnd_expr59` | shaders.random.basic_expression.fragment.59 | CN | FO4 | 16 | `ColourForm` |
| `ob_matadd_highp_mat3` | shaders.matrix.add.uniform_highp_mat3_mat3_fragment | OB | FO4 | 24 | `MixedPrecision` |
| `nf_cross_highp` | shaders.operator.geometric.cross.highp_vec3_fragment | NF | FO4 | 19 | `MixedPrecision` |
| `ho_rnd_expr89` | shaders.random.basic_expression.fragment.89 | HO | FO5 | 10 | `FsVaryingLoad` |
| `ho_inter_39` | fragment_ops.interaction.basic_shader.39 | HO | FO5 | 8 | `FsVaryingLoad` |
| `bm_conv_float_int_vec2` | shaders.conversions.vector_combine.float_int_to_vec2_fragment | BM | FO6 | 21 | (site `:14450`) |
| `bm_conv_mat4` | shaders.conversions.matrix_combine.float_ivec3_bvec3_vec4_ivec2_float_vec2_to_mat4_fragment | BM | FO6 | 67 | (site `:14450`) |
| `if_inter_21` | fragment_ops.interaction.basic_shader.21 | IF | FO7 | 8 | (site `:13951`) |
| `two_rnd_tex112` | shaders.random.texture.fragment.112 | TV | FO8 | 20 | (site `:15344`) |
| `x2_exp2_vec4` | shaders.operator.exponential.exp2.mediump_vec4_fragment | X2 | FO9 | 24 | (site `:12579`) |

At `ccc1dc05` every reference is refused with exactly the
`FsOperandForm` text, at the site of its shape. The test also passes on
the two unlanded items of section 1.

## 4. What Mesa does

These quotes come from the references' `fs.fragment` text. The varying
loads, `BLEND` and the blend branch are left out.

- **The admitted forms are already ours (FO1).** In `ma_rnd_expr3` the
  `MKVEC` pair is first in a sum, the lane narrowed per read:
  `FADD.f32.discard r0.h0, r0^, 0x0.neg`, `MKVEC.v2i16 r0, u2.w0.h0, r0^.h0`,
  `FADD.v2f16 r0, r0^, r1^.neg`. In `mb_div_float_vec4`, the reciprocals'
  `vec2` is second in a product: `FRCP.f16 r3, r2.h11`,
  `FRCP.f16 r2, r2^.h00`, `MKVEC.v2i16 r2, r3^.h0, r2^.h0`,
  `FMA.v2f16 r2, r0.h00, r2^, 0x0.neg`. In `sa_add_float_vec4`, the
  splat is first in a sum: `FADD.v2f16 r2, r0.h00, r2^.h10`. In
  `ns_rnd_expr64`, the pair is under `fneg` as a modifier:
  `FMA.v2f16 r0, r0^.neg, u2.w1, r2^`. The walk draws each of these
  words with the gate off. Only the gate stops them.
- **Constant chains (FO2a).** Mesa sums a lane's constants before it
  emits them (`nir_opt_algebraic`'s reassociation of `(a + #b) + #c`).
  `ob_rnd_expr0` has one `FADD_IMM.v2f16 r0, r0^, #0xC4004100` and one
  `FADD_IMM.v2f16 r1, r1^, #0x3D004400`, where ours with the gate off
  has two of each (`#0xCA004500` then `#0x4800C100`). In `ma_inter_95`,
  Mesa adds the constant half to the narrowed lane in place:
  `FADD.v2f16 r0, r0^.h00, 0x40000000.h11`. Ours has
  `MKVEC.v2i16 r0, r0^.h0, u2.w0.h0` and then `FADD_IMM.v2f16`.
- **Order only (FO2b).** `ma_rnd_swz0` has Mesa's words in another
  order. Mesa builds pair 0's `MKVEC.v2i16 r0, r0^.h0, u2.w0.h0` before
  pair 1's `MKVEC.v2i16 r1, r1^.h0, u2.w1.h0`. Ours builds them the other
  way round, so the pushed constant words come out swapped.
- **Lane regrouping (FO2c).** In `mix(vec3, vec3, vec3)`
  (`mbf_mix_vec3`), Mesa keeps lanes apart in `FMA.v2f16` of single
  halves (`FMA.v2f16 r1, r5.h11, r6^.h00, r1^.h00`,
  `FMA.v2f16 r3, r4^.h00, r3^.h00, r0.h00`). It joins them with one
  `MKVEC.v2i16` last. Ours packs first (`MKVEC.v2i16 r4, r5.h1, r4^.h0`,
  `MKVEC.v2i16 r3, r6^.h0, r3^.h0`) and then has one `FMA.v2f16` of
  pairs. This is opform O1's per-read regrouping.
- **Other (FO2d).** `mb_inter_45` has Mesa's product at fp32 before the
  narrowing (`FMA.f32.discard r0, u2.w0, r0^, 0x0.neg`, then
  `FADD.f32 r0.h0`). Ours narrows first and multiplies with
  `FMA.v2f16`. In `maob_rnd_cond40`, Mesa converts the pair swapped
  (`V2F32_TO_V2F16.discard r0, r1^, r0^`), reads `r0.h1` in the `MKVEC`,
  and takes the difference as `FADD.v2f16 r0, r0^, r1^.neg`. Ours
  multiplies by a constant (`FMA.v2f16 r1, r1^, u2.w1, 0x0.neg`). In
  `nf_rnd_expr40`, Mesa takes the negated addend as the third source of
  `FMA.v2f16 r1, u3.w0, u3.w1, r1^.neg`. Ours has
  `FMA.v2f16 r1, r1^.neg, u2.w1, r3^` after a `MOV.i32`.
- **Constant matrices (FO3).** `ob_matmul_const_mat4` is folded whole:
  `MOV.i32.discard r0, u2.w0`, `MOV.i32.wait r1, u2.w1` (7 words). Ours
  computes the product (44 words with the gate off). In
  `ns_matsub_const_mat3`, Mesa's first column sum is
  `FADD.v2f16 r2, 0x3C000000.h11, r0.neg.h00`, where ours folds it into
  an FMA. In `ns_matsub_const_mat2`, Mesa's `.h11` sum reads the column
  results in another register order.
- **HO (FO5).** In `ho_rnd_expr89`, Mesa's swapped pair is the
  conversion's operand order (`V2F32_TO_V2F16.wait0126 r0, r1^, r0^`).
  The uniform splat is `IADD.v2u16.discard r1, u2.w0.h00, 0x0`, which is
  opform O8-SO's form and is already ours.
- **BM (FO6).** In `bm_conv_float_int_vec2`, the `isOk` mask of an
  int-converted lane is `FCMP_OR.v2f16.ge.m1 r0, r1^, r0^.abs, 0x0`, then
  `LSHIFT_AND.v2i16 r0, r0^.h11, 0x0.b00, r0^` and
  `MUX.v2i16 r0, 0x0, 0x3C000000.h11, r0^.h00`. These are opform O5's
  words. The int conversion is `F16_TO_F32`, `FROUND.f32.rtz` and
  `FADD.f32 r1.h0`.
- **IF (FO7).** In `if_inter_21`, the vertex stage writes the compared
  varying as a constant, so Mesa's link folds the compare away. The
  program is 8 words: one load, `MKVEC.v2i16.discard r1, u2.w0.h0, r0^.h0`
  and `MOV.i32.wait r0, u2.w1`. `deqp_opform_ret_dynamic` is O7's
  run-time compare.
- **TV (FO8).** `two_rnd_tex112` draws the two varyings' lanes as
  `MKVEC.v2i16 r3, r0.h0, u2.w0.h0` and `MKVEC.v2i16 r0, r0^.h1, u2.w1.h0`,
  after a swapped `V2F32_TO_V2F16.discard r0, r1^, r0^`. Then come
  `FADD.v2f16 r1, r1^, r3^.neg` and an `FMA.v2f16` by the uniform per
  pair, after the two `FADD_IMM.v2f16` of the constant pairs
  (nir_opt_algebraic.py:2400). Ours is byte-equal (`LOWERED` in
  `tests/mali_deqp_nir/mali_deqp_fsopform.rs`): the lane of the vector `fneg` beside
  its folded constant lane is the negated `vec2`
  (`nir_fs/vectorise.rs` `negated_lane_const`), and the constant pair is
  added first (`nir_fs/selection.rs` `negated_mk_sums`).
- **X2 (FO9).** `exp2` of `v_in0.yzwx` is computed at fp32 per lane
  (`FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32`, four times), then narrowed
  in pairs (`V2F32_TO_V2F16 r0, r1^, r0^`). The swizzle is undone by
  `MKVEC.v2i16 r2, r1.h1, r0.h1` and `MKVEC.v2i16.wait0126 r1, r0.h0, r1^.h0`.

## 5. Lowering steps

"Forecast" is the HOST-ONLY number of cases that leave this text, out of
the 176 at `ccc1dc05`. Where the gate-off outcome is known, it says how
many compile with Mesa's words (=). A case passes only if nothing refuses
after the step and the board draws the right pixels.

The FO2 split uses an automatic rule on the gate-off word lists, so it
is a forecast, not a proof:

- **FO2a:** ours has more `FADD_IMM` words than Mesa.
- **FO2b:** the same words in another order.
- **FO2c:** a different number of `MKVEC` words.
- **FO2d:** the rest.

| Step | Shapes | Site | Change | References that must become byte-equal | Forecast | dEQP groups |
|---|---|---|---|---|--:|---|
| **FO1** | MA 22, MB 11, MF 7, NS 4, SA 4, OB 2, MAOB 2, CN 1, NF 1 | gate `nir_fs.rs:15454` | **Admission only.** Admit the productions of section 2 where the walk already draws Mesa's words. The rule must admit the 54 and refuse the 63 of FO2/FO3. The production alone does not decide it: 22 MA cases are equal and 5 differ. The `combined`/`fragment` twins (section 2) show that the rule must read the linked IR. A first cut: admit when no lane chain carries two constants (FO2a), no pair is regrouped (FO2c) and no constant matrix is folded (FO3). Then check the result against the whole gate-off list. | **`ma_rnd_expr3`, `ma_inter_25`, `mb_div_float_vec3`, `mb_div_float_vec4`, `mbf_matdiv_mat3`, `ns_rnd_expr64`, `sa_add_float_vec4`**; `deqp_highpfs_m4_{postdec,postinc}`, `deqp_irdef_mat4_postdec`, `deqp_highpfs_pt_sub_float_vec4`, `deqp_arith_random_storeoutput_fs_mediump`, `deqp_intrnd_dead_cond_fs` | **54** (= 54) | `shaders.random` 33, `shaders.matrix` 10, `operator.binary_operator` 8, `fragment_ops.interaction` 3 |
| **FO2a** | MA, MB, MF, OB, MAOB, CN | gate | Mesa's constant reassociation: one constant word per lane chain (`(a + #b) + #c` folded with Mesa's fp16 rounding, the `libm-fold` helper `mesa_fold.rs`), and a constant half read in place (`0x40000000.h11`) instead of a `MKVEC` | **`ob_rnd_expr0`, `maob_rnd_expr1`, `mafma_rnd_exp9`, `ma_inter_95`, `mbf_rnd_expr51`**; `deqp_opform_rnd_constneg85`, `deqp_kfold_k2_neglit_conv_fs`, `deqp_misc2_algebraic_random13` | **21** | `shaders.random` 19, `fragment_ops.interaction` 2 |
| **FO2b** | MA, MB, AB | gate | Mesa's emission order: pair 0's `MKVEC` before pair 1's, and the FAU words in that order | **`ma_rnd_swz0`**; `deqp_arith_op_common_abs_fs_mediump` | **6** | `shaders.random` 4, `operator.common_functions.abs` 2 |
| **FO2c** | MF, MB | gate | opform O1's per-read regrouping: single-half `FMA.v2f16`, one `MKVEC` last (`mix`, the `mat4` division) | **`mbf_mix_vec3`**; `deqp_arith_op_common_mix_fs_mediump`, `deqp_irindex4_u1_div{,assign}_mediump` | **10** | `operator.common_functions.mix` 4, `shaders.matrix.div{,_assign}` 4, `shaders.random` 1, `fragment_ops.interaction` 1 |
| **FO2d** | MA, MB, MAOB, NS, SA, NF, OB, MF | gate | the rest of O1 and O2: the fp32 product before narrowing (`mb_inter_45`), a difference as a `.neg` modifier and a swapped conversion (`maob_rnd_cond40`), a negated FMA addend (`nf_rnd_expr40`), `vec3` sub/minus (arith refs), the random `Op@AddB` sums | **`mb_inter_45`, `maob_rnd_cond40`, `nf_rnd_expr40`**; `deqp_arith_op_unary_unary_minus_fs_mediump`, `deqp_arith_op_binary_sub_fs_mediump`, `deqp_arith_op_geometric_reflect_fs_mediump`, `deqp_posvary_flat_sep_kau_bs26`, `deqp_mixprec2_rnd_swz4` | **18** | `shaders.random` 11, `shaders.operator` 5, `fragment_ops.interaction` 2 |
| **FO3** | OB, NS (constant matrices) | gate | O2's constant matrix: fold a constant `mat4 * mat4` to its constant colour (constres/K fold), and draw the constant `mat2`/`mat3` column sums as Mesa does (`0x3C000000.h11` with a `.neg` lane) | **`ob_matmul_const_mat4`, `ns_matsub_const_mat2`, `ns_matsub_const_mat3`**; `deqp_arith_matrix_storeout_fs_mediump` | **8** | `shaders.matrix.{add,sub}.const_*` 6, `mul.const_*_mat4_mat4` 2 |
| **FO4** | MA 1, MB 5, MF 2, OB 5, NS 1, NF 1, CN 6 | gate | No change of its own. FO1's rule admits these too, and they then stop at their next text: `ColourForm` 11 (FC-F2C, 5d), `MixedPrecision` 9 (the highp matrices and `mix`/`reflect`/`cross` highp, mixres), `ControlFlow` 1 (5e). Each reference here pins the text it reaches with the gate off. | none (they move to another text): **`cn_rnd_expr5`, `cn_rnd_expr59`, `ob_matadd_highp_mat3`, `nf_cross_highp`** | **21** (= 0) | `shaders.random` 11, `shaders.matrix` 6, `shaders.operator` 3, `fragment_ops.interaction` 1 |
| **FO5** | HO | gate | opform O3-HO: admit `HalfSwapped@Output` once `conversion_order` builds Mesa's swapped conversion (`V2F32_TO_V2F16 r0, r1^, r0^`). That is an `FsVaryingLoad` step for 11 cases. The 2 `Defect(Operand)` cases are `deqp_arith_other_storeoutput_fs_none`'s. `linkage.varying_type_mismatch_2` has no Mesa words. | **`ho_rnd_expr89`, `ho_inter_39`**; `deqp_opform_ret_never`, `deqp_varyres_ret_never`, `deqp_cfdead_fs_colour_stored_again` | **14** (they move to `FsVaryingLoad` 11, `Defect(Operand)` 2) | `shaders.random` 6, `shaders.return` 4, `attribute_location` 2, `fragment_ops.interaction` 1, `shaders.linkage` 1 |
| **FO6** | BM | `nir_fs.rs:14450` | opform O5: `b2f` of a 16-bit mask from an `isOk` over int- and bool-converted lanes, `FCMP_OR.v2f16`, `LSHIFT_AND.v2i16`, `MUX.v2i16` | **`bm_conv_float_int_vec2`, `bm_conv_mat4`**; `deqp_opform_conv_vec3`, `deqp_arith_other_storeoutput_fs_mediump` | **8** | `shaders.conversions` 8 |
| **FO7** | IF | `nir_fs.rs:13955`, `:13951` | opform O7: `cmp_node` with a computed operand (`ret_dynamic`). Also a compare whose varying operand the link makes constant (`if_inter_21`: the compare folds away). | **`if_inter_21`**; `deqp_opform_ret_dynamic`, `deqp_ctrlres_fs_float_ne_const_nested`, `deqp_mixres_rnd_block_store` | **7** | `shaders.return` 3, `fragment_ops.interaction` 2, `shaders.random` 2 |
| **FO8** | TV | `nir_fs.rs:15344` | 5a's `vector_mates` for two loads: the two varyings' loads in Mesa's order and the matching vertex stage; then drop the `two_loads && pr.apart` refusal | **`two_rnd_tex112`**; `deqp_irdef_mat4_float_lowp`, `deqp_highpfs_m4_{add_lowp_float,sub_float}`, `deqp_irindex_mat4_pair_unread` | **5** | `shaders.matrix` 4, `shaders.random` 1 |
| **FO9** | X2 | `nir_fs.rs:12579` | opform O1's X2: `exp2` of unaligned varying lanes at fp32 per lane, narrowed in pairs, the swizzle undone by `MKVEC` | **`x2_exp2_vec4`**; `deqp_arith_op_exponential_exp2_fs_{mediump,highp}` | **4** | `operator.exponential.exp2` 4 |
| | | | | | **176** | |

### Order, dependencies and trains

- **FO1 first.** It needs no new emission, only the gate's rule. On its
  own it takes the text to 122. Its risk is admitting a form that FO2 or
  FO3 would draw otherwise: those references must stay refused (the test
  catches it, because `refusals_pinned` fails on a refused reference
  that now compiles). It edits only `select`'s admission
  (`nir_fs.rs:15325-15456`), so it fits **with train 5c or right after
  it**. 5c edits other arms of `nir_fs.rs` (textures, ints), not the
  gate.
- **FO6, FO7 and FO9 are one arm each** (opform O5, O7 and O1's X2).
  They do not touch the gate and do not depend on FO1. They also fit
  **with 5c or after it**. With FO1 they take the text to **103**.
- **FO4 comes with FO1.** If FO1's rule admits the 21 cases whose next
  text is another, the text falls to **82**, under the 100 line, with no
  wrong words (they are refused by their next text). Their owners are:
  - FC-F2C (`mali-fcf2c-lowering.md`, schedule 5d) for `ColourForm`;
  - mixres (`mali-mixres-lowering.md`) for `MixedPrecision`;
  - 5e's CT steps for `ControlFlow`.
- **FO2a depends on the constant-fold helper** (`mesa_fold.rs`,
  `libm-fold-helper`): the folded constant must have Mesa's fp16 bits.
  It shares its rule with constres's K8/A8 (`Rebalance`, `AlgebraicForm`).
  Put it with those steps.
- **FO2c is opform O1** (`mali-opform-lowering.md` section 5), the same
  mechanism as arith step 4's pair trees. It builds on 5a's
  `vector_mates`. Do FO2b in the same series: both change the emission
  order of the pairs.
- **FO2d and FO3 come last.** Each sub-form there is small and needs its
  own reference work. FO3's `mat4 * mat4` fold is a constant fold (K
  family). The `mat2`/`mat3` sums are opform O2's constant matrix.
- **FO5 waits for 5e** (VR1/VR2, `FsVaryingLoad`): admitting
  `HalfSwapped@Output` alone moves 11 cases to `FsVaryingLoad` and 2 to
  `Defect(Operand)`. Do not admit it before `conversion_order` draws
  Mesa's swapped pair.
- **FO8 follows train 5a** (merged). It extends the same
  `vector_mates`, so it can join 5c or the FO2 train.
- **Proposed placement:** FO1 (+FO4), FO6, FO7, FO9 and FO8 as one train
  after 5c (fragment only: 78 cases, 99 with FO4). FO2a with constres's K8/A8.
  FO2b/FO2c with opform O1. FO5 after 5e. FO2d and FO3 last.

## 6. Caveats

- HOST-ONLY: the host library reads black pixels, so only compile and
  link outcomes are real. The forecasts count cases that leave this
  text, and words equal to Mesa's, not passes.
- The gate-off outcome is measured with every production admitted at
  once. A rule that admits only some forms can change which words are
  drawn, so recheck FO1's 54 after the rule is written.
- FO2's split into a-d is an automatic rule on the word lists.
  `ns_matsub_const_mat2` counts under FO3, not FO2c.
- `mali-deqp-families.md` section 22's 231 were not re-measured at
  `34e59c8df`, so the 55-case difference to the 176 here is not
  attributed case by case. Train 5a's commits are the change in between.
- `linkage.varying_type_mismatch_2` is a negative case: dEQP expects
  the link to fail. Mesa fails it, and it has no reference. We refuse
  the fragment shader at compile time.
- The references are drawn on the G610. Their G310 check is
  `g310-equiv-5`'s.

## 7. FO1 is done: what the gate admits

Plan #494, item `fix-fsopform-admit` (issue #28537). **HOST-ONLY**: the
compare is `tests/mali_ref`'s against Mesa 26.2.1's words on the drm-shim,
and nothing ran on a board. Step FO1 is an admission rule with no new
emission. It has three parts.

### 7.1 The forms

`drawn_forms` (`nir_fs/admitted.rs`) adds productions to the gate's
`admitted` set in `select` (`nir_fs/selection.rs`). It reads the pair
graph of the colour. A production is taken only when **every** node of
that form in that place has an admitted shape, so one other shape keeps
the refusal for the whole colour. Each shape is one that a dEQP-GLES2
program draws byte-equal to Mesa, and no shape admits a program measured
to differ.

- **`Mk@AddA`** (shape MA), first in a sum that is a colour word no other
  operation reads. The first operand is one of:
  - a varying's lane beside a constant (`Leaf::Mk`);
  - a `vec2` of one one-lane operation and a varying's lane (`Leaf::Pack`);
  - a one-lane operation beside a constant (`Leaf::Lane`), with a constant
    pair as the other operand and a constant pair as the colour's other
    word.

  The other operand is a varying's or a uniform's pair in order, its
  negation, or a constant pair. A constant pair has two different halves,
  neither a zero. It stands in the first word, or in both words with four
  different halves.
- **`Mk@MulB`** (shape MB), second in a product. The admitted products
  are:
  - a colour word whose first factor is a varying's or a uniform's pair in
    order;
  - both colour words with a constant pair first, the four constant halves
    different;
  - the reciprocals' `vec2` second in a colour word's product with a lane
    alone (`float / vecN`);
  - a constant pair of one value other than zero first, the product read
    once, by a colour word's product with a uniform's pair;
  - a constant pair first and a one-lane operation beside a constant
    second, in a colour word, with a constant pair as the colour's other
    word.
- **`Mk@NegSrc`** (shape NS): the lane beside a constant under an `fneg`
  whose only reader is a fused product. The `fneg` is its first factor, the
  second is a constant pair of two different halves, and the addend is a
  constant or a pair in order.
- **`Splat@AddA`** (shape SA): a lane alone first in a sum with a
  varying's pair read swapped, or with its negation, in both colour words
  (`float + vec4`, `float - vec4`).

`Mk@FmaB`, `Neg@FmaC`, `Const@NegSrc` and `Op@AddB` have no shape of their
own. The programs of section 2 that hold them and are byte-equal are
`combined` programs: the link folds those forms away (7.2).

### 7.2 The refusal waits for the link

Section 2's note on twins is the reason. A `combined` case and its
`fragment` twin share one fragment source, and glCompileShader compiles
the fragment shader alone, so a gate at glCompileShader reads the same
graph for both. Mesa compiles a fragment shader only for its program,
after the link has folded the vertex shader's constant lanes into it.

So the gate's refusal of a shader alone waits for the link
(`compile_linked_blocks`, `mod.rs`), as `ControlFlow` already does
(`MaliShader::undef_inputs`):

1. The shader alone is compiled again with the gate open (`FsGate::Open`).
   Its record answers glCompileShader and is marked
   `MaliShader::forms_at_link`. When the open gate does not lift the
   refusal (another site raises the text, or another refusal follows), the
   refusal stands at glCompileShader as before.
2. At the link, a vertex shader that stores constant lanes has the
   program's fragment shader compiled again with them
   (`compile_fs_for_vs`). The gate reads that folded graph and admits or
   refuses it.
3. A link that would keep the marked record (the vertex shader stores no
   constant lane that the fragment shader reads) is refused with the
   gate's own text (`program_reads`). The graph is the shader's own, and
   the gate refused it.

The only gate that waits is the productions gate of `select`. The other
raises of the text are not changed.

### 7.3 A negative zero folded at the link

With the wait, some `combined` programs reach the link for the first
time, and three of them differ from Mesa in a way the forms do not show.
Their folded graph holds only forms the gate admitted before FO1. The
difference is the sign of a zero that the fold makes of the link's
constant lanes, in both directions:

- `shaders.random.conditionals.combined.4`: the vertex shader stores
  `float(l) * -0.25` of a false `l`. Ours is -0.0, Mesa's is 0.0.
- `shaders.random.scalar_conversion.combined.70`: the folded `0.0 * -1.0`
  is our 0.0 and Mesa's -0.0.
- `shaders.random.scalar_conversion.combined.74`: one -0.0 of ours is
  Mesa's 0.0, and Mesa also reassociates the constants (FO2a).

The cause is in the constant fold, not in the gate
(`mali-deqp-negzero.md` has the family). Until it is fixed, the link's
compile refuses a colour constant with a negative zero half for a shader
that FO1 lets through (`FsGate::Linked`, `negative_zero`). The rule must
not reach a program that compiled before FO1: such programs hold negative
zeros too, and they keep the code they had. So when the link's first
compile refuses, `compile_fs_for_vs` asks whether the gate without FO1's
forms refuses the shader alone (`FsGate::Own`). If it does, the refusal
stands. If it does not, the program is compiled as before FO1
(`FsGate::Closed`).

Remove the negative-zero rule when the fold gives Mesa's signs:
`tests/mali_deqp_nir/mali_deqp_fsopform.rs` pins `mb_cond4_combined` as refused, and its
reference has Mesa's words.

### 7.4 The pins

`tests/mali_deqp_nir/mali_deqp_fsopform.rs`:

- `LOWERED` holds the references that FO1 makes byte-equal: `ma_rnd_expr3`,
  `ma_inter_25`, `mb_div_float_vec3`, `mb_div_float_vec4`, `ns_rnd_expr64`,
  `sa_add_float_vec4`, and the new `mb_cond4`
  (`shaders.random.conditionals.fragment.4`) and `ob_cond40_combined`
  (`shaders.random.conditionals.combined.40`, the twin of
  `maob_rnd_cond40`).
- `STAYS_REFUSED` holds references that differ with the gate open and must
  keep the text, among them `maob_rnd_cond40` and the new
  `mb_cond4_combined` (`shaders.random.conditionals.combined.4`).
- `a_refused_form_waits_for_the_link` and
  `a_negative_zero_folded_at_the_link_is_refused` check the route:
  glCompileShader takes the fragment shader, and the link refuses or links.

The three new references are programs of the set that
`tools/cts/deqp-es2-programs.sh` extracts, drawn with
`tools/mali/deqp_ref.sh --instrument shim` like the others.

### 7.5 What stays refused

- **A shape whose words differ.** These keep the text until their own
  step: a sum that another operation reads (FO2a's constant chains), a
  constant pair with a zero half in a sum (Mesa drops `x + 0.0`), a second
  `vec2` as the other operand (FO2b), more than one one-lane tree in the
  colour (FO2b, FO2c), the lane of a load whose pair is read swapped, and
  a `vec2` of two slots under `fneg` (FO2d).
- **One constant vector with a repeated component.** Mesa's
  `nir_opt_shrink_vectors` drops the repeated component of a `load_const`.
  The second word's pair is then no aligned pair of it, and Mesa draws
  that word's operation per lane. So a constant pair is admitted only
  where the rule sees every half it depends on (7.1).
- **The matrix cases of section 2 that are byte-equal with the gate
  open** (`shaders.matrix.div` and `div_assign` of `mat3`,
  `post_increment` and `post_decrement` of `mat4`). Their shapes are not
  in 7.1. They belong to the matrix step.
- **A `fragment` twin** (7.2) and **a negative zero at the link** (7.3).

### 7.6 How to measure a later step

1. Take the programs from the set of `tools/cts/deqp-es2-programs.sh`, or
   from a `tools/mali/deqp-host-measure.sh` run (`programs/`).
2. Run `tests/mali_corpus_diff.rs` over all of them at main and keep the
   programs refused with this text.
3. Draw their Mesa references with
   `python3 -I tools/mali/corpus_diff.py <out> --pairs <dir> --stage ref`.
4. Print at the gate, under `cfg(feature = "host-test")`: the gate mode
   (`f.prec.gate`), whether the compile is the link's
   (`!f.prec.consts.is_empty()`), `f.prods & !admitted` decoded as
   `form * PLACES + place`, and `pr.nodes[..pr.n]`. Add a switch that
   opens the gate in every compile. Neither is committed.
5. Compare three runs of the corpus test: main, the gate open, and the new
   rule. The rule is right when every program it newly compiles is
   byte-equal, and no verdict moves for a program outside the list.
