<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): fsunires, the mediump fragment uniform (`FsUniform`) residue after train 3c, a lowering design

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `ae2fe717`, `d5c76221`, `9ce264f3`, `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item `fsunires-refs`. **HOST-ONLY**: a design and Mesa references.
Sections 0 to 7 are the design as written at `9ff4131a`, when the compiler
was not changed; section 8 records what plan #387 item `mali-train-fsunires`
landed of it. Nothing ran on a board. Host-measure-4
(`mali-deqp-families.md` section 21) found that `FsUniform` is still the first
refusal of **122** must-pass dEQP-GLES2 cases after train 3c, and no note
named a step for them. This note lists the 122 by shape and refusal site,
draws 19 Mesa 26.2.1 references for the shapes that no reference covered
(`tools/mali/testdata/deqp_fsunires_*`, pinned by
`tests/mali_deqp_c/mali_deqp_fsunires.rs`) and gives every shape a step.

Earlier work on this text: `mali-unifmp-lowering.md` (steps U1-U8, which the
schedule calls FM1-FM8; FM1-FM3 landed in train 3a, but its section 8 says U3
(c)/(d) did **not** land), `mali-deqp-fsunif.md`, `mali-deqp-fsunif2.md` and
`mali-deqp-fsunif4.md` (plan #402: shapes S2-S5 and S9 of the operand arm).

Citations: ours is `<file>:<line>` under `src/shaderc/online/mali/` at the
tip `9ff4131a`. Mesa's words are quoted from the `text` of the references'
own `.expect.json` (Mesa 26.2.1's disassembler).

## 0. Summary

1. **122 cases, 121 programs, 6 sites.** At `9ff4131a` the count is the same
   as in host-measure-4: 121 Fail and 1 NotSupported on the board, all with
   the refusal in the fragment shader. Seventy-one stop at the catch-all of
   the fp16-block arm of `vectorise` (`nir_fs.rs:12414`). There, one fp16
   uniform half sits beside a constant or another lane, and the pair is an
   operation's operand or a colour word that the arm does not take.
   Thirty-four stop at `nir_fs.rs:12375`: two halves of **different words of
   one** matrix or vector uniform. Eight stop at the fp32-uniform arm
   (`nir_fs.rs:11835`), 6 at `mod.rs:1824` (struct members in a bool
   colour), 2 at `nir_fs.rs:11852` and 1 at `mod.rs:1743`.
2. **Two-thirds of it is the operand form that unifmp U2 left out.** U2
   (train 3a) took one uniform half beside a varying's or a computed lane
   only as a **word of the colour**, and never beside a constant. Fifty-three
   cases need a half beside a constant as an operand (FR1), 15 a half beside
   another lane as an operand (FR2), and 3 a colour word with a constant
   (FR3). Those are fsunif4's S2-S5 and S9 plus one new form (A6).
3. **One-quarter is unifmp U3 (c)/(d), which was planned but did not land
   (FR4, 34 cases).** It covers single halves of `mat2`/`mat3`/`mat4` column
   words as `.h00`/`.h11` operands, `.h10` for a swizzled `vec4`, and the
   slot interleave of two matrices.
4. **The tail is unifmp U4-U6, as designed (FR5-FR7, 16 cases).** These are
   FM4, FM6 and FM5 of schedule 5.4. Their landing was planned for train 3c,
   but their sites still refuse at the tip. U8 (1 case) has no reference.
5. **19 new references, 30 cases already covered.** Thirty of the 122 cases
   have a program whose fragment source equals that of an existing reference.
   The 19 new pairs cover every shape (section 3). All 19 refuse at the tip
   with the whole `FsUniform` text, at the site named for them.
6. **Pending work moves 10 cases.** These are the finished but not yet
   landed `lower-train-3` (ae2fe717), `lower-vsuniarr` (d5c76221) and
   `lower-mixprec3` (9ce264f3) (section 6).

## 1. What was measured

- **The run.** `tools/mali/deqp-host-measure.sh --out build/measure --jobs 3
  --chunk 100` at `9ff4131a`, over the default slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608` (NanoPC-T6). VK-GL-CTS
  `93bca01` was prepared by the script in `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`.
  The run gave 10,597 cases and 4,249 with a host refusal. Then
  `python3 -I tools/mali/host-rank.py build/measure` put
  `FsUniform` at **122** cases (row 7, stage fs). That is host-measure-4's
  count; the total differs (4,339 there) because the tip moved.
  `measure.tsv`'s shape column for the 122 is `fs_other` 46,
  `fs_mat_uniform` 36, `fs_int_uniform` 27 and `fs_struct_uniform` 13 (the
  script's type classes; section 2's shapes replace them).
- **The site.** Each of the 121 programs was compiled with
  `tests/mali_corpus_diff.rs` (`mali_ref::compile_pair`, the GL link path) in
  a scratch copy of the tree in `$TMPDIR`. In that copy every raise of
  `MaliError::FsUniform` in `{mod,select,nir_fs,vec16}.rs` printed
  `file!():line!()` through a lazy `ok_or_else`, so no line moved. At
  `nir_fs.rs:12414` and `:12375` the copy also printed which lane was the
  uniform half, whether the other lane was a constant, whether the pair was
  a colour word, and the uniform's component count. The site is the last one
  printed before the refusal. The copy was not committed; the tree is
  unchanged.
- **The Verdin iMX95.** The 472 `FsUniform` lines of its run (plan text) are
  console lines, not first refusals per case, and they come from an older
  tip. They were not re-measured here. The G310's words equal the G610's
  (`mali-g310-vs-g610.md`), so the same steps serve both boards.

## 2. The 122 cases, by shape

"Site" is the raise at `9ff4131a`. "Refs" names a reference whose fragment
source is the case's program: this item's are **bold**, earlier ones plain.
Every case is in `tools/cts/gles2-mustpass.txt`. Group names drop
`dEQP-GLES2.functional.`.

| Shape | What the walk meets | Site | Cases | dEQP groups | Refs | Step |
|---|---|---|--:|---|---|---|
| A1 | one fp16 uniform half, **then a constant**, as an operation's operand (fsunif4 S2) | `nir_fs.rs:12414` | **29** | `shaders.random.basic_expression` 10, `scalar_conversion` 8, `swizzle` 3, `comparison_ops` 2, `conditionals` 2, `texture` 1; `fragment_ops.interaction.basic_shader` 3 | **`inter_75`, `rsg_tex65`**; `deqp_unifmp_rsg_expr10`, `deqp_intval3_rsg_swizzle12_fs`, `deqp_texmiscres_fcm_rnd_cmp_ops` | FR1 |
| A2 | **a constant, then** one fp16 uniform half, as an operand (fsunif4 S3) | `nir_fs.rs:12414` | **24** | `shaders.random.basic_expression` 10, `scalar_conversion` 8, `conditionals` 2, `comparison_ops` 1, `swizzle` 1; `fragment_ops.interaction.basic_shader` 2 | **`inter_9`, `rsg_cmp4`**; `deqp_fsunif4_s3_{interaction_30,expr_fs_20,conv_fs_4}` | FR1 |
| A3 | one fp16 uniform half, then a varying's or a computed lane, as an operand (fsunif4 S4) | `nir_fs.rs:12414` | **9** | `shaders.random.basic_expression` 6, `scalar_conversion` 2, `comparison_ops` 1 | **`rsg_expr12`, `rsg_cmp40`**; `deqp_unif2_fs_other` | FR2 |
| A4 | another lane, then one fp16 uniform half, as an operand (fsunif4 S5) | `nir_fs.rs:12414` | **6** | `shaders.random.basic_expression` 4, `scalar_conversion` 2 | `deqp_fsunif4_s5_{expr_fs_74,expr_fs_97,conv_fs_63}` | FR2 |
| A5 | colour x,y: a constant, then one uniform half (fsunif4 S9) | `nir_fs.rs:12414` | **2** | `shaders.random.scalar_conversion.{fragment,combined}.94` | `deqp_fsunif4_s9_conv_{fs,combined}_94` | FR3 |
| A6 | colour x,y: one uniform half, then a constant (new) | `nir_fs.rs:12414` | **1** | `fragment_ops.interaction.basic_shader.64` | **`inter_64`** | FR3 |
| B1 | halves of two different column words of a `mediump`/`lowp` `mat4` | `nir_fs.rs:12375` | **16** | `shaders.matrix.{add,sub}` 8 (`mat4_float`, `mat4_mat4`), `mul` 4, `div` 2, `matrixcompmult` 2 | **`mat4_add_mat4`, `mat4_div_mat4`, `mat4_compmult_dyn`**; `deqp_fsunif_mat4_add_float`, `deqp_unifmp_{vec4_mat4_mul,mat4_sub_mat4}` | FR4 |
| B2 | the same for a `mat2` | `nir_fs.rs:12375` | **14** | `shaders.matrix.mul` 6, `add` 2, `sub` 2, `div` 2, `mul_assign` 2 | **`mat2_add_float`, `mat2_div_mat2`**; `deqp_fsunif_mat2_mul_mat2` | FR4 |
| B3 | the same for a `mat3` (two words a column, the last half unused) | `nir_fs.rs:12375` | **2** | `shaders.matrix.mul.uniform_{lowp,mediump}_vec3_mat3_fragment` | **`vec3_mat3_mul`** | FR4 |
| B4 | a swizzle across the two words of a `mediump vec4` (`a.ywxz`) | `nir_fs.rs:12375` | **2** | `shaders.random.conditionals.{fragment,combined}.61` | **`rsg_cond61`** | FR4 |
| C1 | two fp32 words of a `highp mat3` that are not consecutive | `nir_fs.rs:11835` | **4** | `shaders.matrix.mul` 3, `mul_assign` 1 (all `highp_mat3`) | **`highp_mat3_dyn_mul`**; `deqp_unifmp_{highp_mat3_mul,highp_vec3_mat3}` | FR5 |
| C2 | two fp32 struct-member words that are not consecutive | `nir_fs.rs:11835` | **4** | `shaders.struct.uniform.{nested,struct_array,loop_struct_array,dynamic_loop_struct_array}_fragment` | **`struct_loop_array`**; `deqp_unifmp_{struct_nested,struct_array}` | FR5 |
| D | an fp32 struct-member word beside a lane that is no fp32 word (struct with a sampler) | `nir_fs.rs:11852` | **2** | `shaders.struct.uniform.sampler{,_array}_fragment` | **`struct_sampler_array`**; `deqp_unifmp_struct_sampler` | FR6 |
| E | `bool_colour` route reading struct-member words apart (`reads_member_words_apart`) | `mod.rs:1824` | **6** | `shaders.linkage.uniform_struct_{,fragment_only_}{vec4,vec4_float,vec4_vec3}` | **`lk_struct_vec4_float`, `lk_struct_fo_vec4_vec3`**; `deqp_boolpix_lk_uniform_struct_{vec4,fragment_only_vec4}` | FR7 |
| F | an fp32 float uniform past the 64th row (`fp32_uniforms`, `checked_shl`) | `mod.rs:1743` | **1** | `uniform_api.random.23` | none (Mesa's shim cannot draw it: `mali-deqp-fsunif2.md` section 2) | none (U8) |
| | **total** | | **122** | `shaders.random` 67, `shaders.matrix` 36, `fragment_ops.interaction` 6, `shaders.struct` 6, `shaders.linkage` 6, `uniform_api.random` 1 | | |

The cases of each shape:

- **A1** (29): `fragment_ops.interaction.basic_shader.{75,86,99}`;
  `shaders.random.basic_expression.{combined,fragment}.{6,10,26,29,80}`;
  `shaders.random.comparison_ops.fragment.{24,26}`;
  `shaders.random.conditionals.{combined,fragment}.55`;
  `shaders.random.scalar_conversion.{combined,fragment}.{26,48,62,76}`;
  `shaders.random.swizzle.fragment.{8,12,48}`; `shaders.random.texture.fragment.65`.
- **A2** (24): `fragment_ops.interaction.basic_shader.{9,30}`;
  `shaders.random.basic_expression.{combined,fragment}.{14,20,24,36,44}`;
  `shaders.random.comparison_ops.fragment.4`;
  `shaders.random.conditionals.{combined,fragment}.26`;
  `shaders.random.scalar_conversion.{combined,fragment}.{4,13,34,99}` (the
  two `.99` cases are one program); `shaders.random.swizzle.fragment.30`.
- **A3** (9): `shaders.random.basic_expression.{combined,fragment}.{12,34,78}`;
  `shaders.random.comparison_ops.fragment.40`;
  `shaders.random.scalar_conversion.{combined,fragment}.45`.
- **A4** (6): `shaders.random.basic_expression.{combined,fragment}.{74,97}`;
  `shaders.random.scalar_conversion.{combined,fragment}.63`.
- **A5** (2), **A6** (1), **B3** (2), **B4** (2), **D** (2), **E** (6),
  **F** (1): as in the table.
- **B1** (16): `shaders.matrix.add.uniform_{lowp,mediump}_mat4_{float,mat4}`,
  `sub.uniform_{lowp,mediump}_mat4_{float,mat4}`,
  `div.uniform_{lowp,mediump}_mat4_mat4`,
  `matrixcompmult.dynamic_{lowp,mediump}_mat4_mat4`,
  `mul.uniform_{lowp,mediump}_{mat4_mat4,vec4_mat4}` (each `_fragment`).
- **B2** (14): `shaders.matrix.add.uniform_{lowp,mediump}_mat2_float`,
  `sub.uniform_{lowp,mediump}_mat2_float`,
  `div.uniform_{lowp,mediump}_mat2_mat2`,
  `mul.{uniform,dynamic}_{lowp,mediump}_mat2_mat2`,
  `mul.uniform_{lowp,mediump}_vec2_mat2`,
  `mul_assign.dynamic_{lowp,mediump}_mat2` (each `_fragment`).
- **C1** (4): `shaders.matrix.mul.{uniform,dynamic}_highp_mat3_mat3`,
  `mul.uniform_highp_vec3_mat3`, `mul_assign.dynamic_highp_mat3` (each
  `_fragment`). **C2** (4): as in the table.

## 3. The references

Each pair is the program dEQP-GLES2 writes for the case, verbatim from the
measure's `.qpa` (`programs/<hash>.vert|.frag`). The `.license` beside each
shader names the case. Each was drawn with `tools/mali/deqp_ref.sh <vert>
<frag> tools/mali/testdata/deqp_fsunires_<name> --instrument shim` on the
shim that `tools/mali/drm_shim_ref.sh build` made from the pinned
`mesa-26.2.1.tar.xz` (sha256 of `third_party/mesa-26.2.1/UPSTREAM`) in
`$CONNECTED_DEPS_DIR/mesa-shim`. All use `--uniform-values` except
`struct_sampler_array`, which uses `--zero-uniforms` (a struct with a
sampler member, as `deqp_unifmp_struct_sampler`). The `.nir.sha` files come
from `tools/mali/nir_refs.sh 'deqp_fsunires_*'` (19 written, 0 errors). No
file was edited by hand.

| Reference | Case | Shape | fs words | Mesa's words for the shape |
|---|---|---|--:|---|
| `inter_75` | `fragment_ops.interaction.basic_shader.75` | A1 | 9 | `MKVEC.v2i16 r0, u2.w0.h0, u2.w1.h0`: the half of `r` (u2.w0), then the constant pair, **pushed as a FAU word** (u2.w1 = `0x42004200`) in the same slot. Then `FADD_IMM.v2f16` and `FMA.v2f16 r0, r0^, u3.w0, -0` |
| `rsg_tex65` | `shaders.random.texture.fragment.65` | A1 | 9 | the constant word is in another slot (u3.w0), so it is moved first: `MOV.i32 r0, u3.w0`, `MKVEC.v2i16 r0, u2.w0.h0, r0^.h0`. The colour's second word is `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0` |
| `inter_9` | `fragment_ops.interaction.basic_shader.9` | A2 | 8 | a zero constant is inline: `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`, then `FMA.v2f16 r0, r0^, u2.w1, -0`. ATEST reads `r0.h1` |
| `rsg_cmp4` | `shaders.random.comparison_ops.fragment.4` | A2 | 7 | `MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`, `FMA.v2f16 r0, u2.w1, r0^, -0` (the MKVEC word as the **second** source) |
| `rsg_expr12` | `shaders.random.basic_expression.fragment.12` | A3 | 9 | `V2F32_TO_V2F16 r0, r1^, r0^` (the varying swapped), `MKVEC.v2i16 r1, u2.w0.h0, r0.h0`, `FMA.v2f16 r0, r1^, r0^, -0` |
| `rsg_cmp40` | `shaders.random.comparison_ops.fragment.40` | A3 (+A4) | 17 | both orders in one program: `MKVEC.v2i16 r1, r1^.h0, u3.w0.h0` (a narrowed varying, then the half) and `MKVEC.v2i16 r2, u2.w0.h0, r2^.h0` (the half, then a narrowed `FROUND.f32.rtz`) |
| `inter_64` | `fragment_ops.interaction.basic_shader.64` | A6 | 7 | colour x,y = `(c, 0.0)`: `U16_TO_U32 r0, u2.w0.h0` (`MKVEC.v2i16 x, #0` lowered by `bi_lower_mkvec_swz`, as the varying form `Leaf::Mk` draws); colour z,w the constant `MOV.i32 r1, 0x0` |
| `mat4_add_mat4` | `shaders.matrix.add.uniform_mediump_mat4_mat4_fragment` | B1 | 23 | the two `mat4`s interleaved by slot (u2 = `u_in0[0].xy`, `u_in1[0].xy`). Whole pairs `FADD.v2f16 r1, u2.w0, u2.w1`. Single halves in place `FADD.v2f16 r0, u4.w0.h11, u4.w1.h11` and `u3.w0.h00, u3.w1.h00`. Results recombined by `.h00`/`.h11` and `MKVEC.v2i16` |
| `mat4_div_mat4` | `shaders.matrix.div.uniform_mediump_mat4_mat4_fragment` | B1 | 33 | `FRCP.f16 r, uN.wM.h00` / `.h11` per lane of `u_in1`, `MKVEC.v2i16` of the reciprocals, `FMA.v2f16 r, uN.wM, r, -0` |
| `mat4_compmult_dyn` | `shaders.matrix.matrixcompmult.dynamic_mediump_mat4_mat4_fragment` | B1 | 31 | a varying-built `mat4` times the uniform's column words, the swizzled sums reading result halves |
| `mat2_add_float` | `shaders.matrix.add.uniform_mediump_mat2_float_fragment` | B2 | 11 | `FADD.f32 r0.h0, r0^, -0` (the varying narrowed), `FADD.v2f16 r1, u2.w0, r0.h00`, `FADD.v2f16 r0, u2.w1, r0^.h00`, then `FADD.v2f16 r2, r1.h11, r0.h11` for `res[0][1] + res[1][1]` |
| `mat2_div_mat2` | `shaders.matrix.div.uniform_mediump_mat2_mat2_fragment` | B2 | 15 | `FRCP.f16 r0, u3.w0.h00`, `FRCP.f16 r1, u3.w0.h11`, `MKVEC.v2i16`, `FMA.v2f16 r0, u2.w0, r0^, -0` per column, then `.h11` sums |
| `vec3_mat3_mul` | `shaders.matrix.mul.uniform_mediump_vec3_mat3_fragment` | B3 | 20 | a column is two words, the last half 0 (FAU `4c404c00`, `00004c80`). Nine `FMA.v2f16 r, rV.hXX, uN.wM.hXX, acc.h00` read the halves **one at a time** (`u2.w1.h00`, `u2.w0.h11`, `u2.w0.h00`) |
| `rsg_cond61` | `shaders.random.conditionals.fragment.61` | B4 | 14 | `b - a.ywxz`: `FMA.v2f16 r3, u2.w0.h10, 0x3C000000.h11, r2.neg` (the **`.h10` swap** of a word) and `u2.w1.h10`; the lanes regrouped by `MKVEC.v2i16 r4, r3.h0, r2.h0` / `r3^.h1, r2^.h1` |
| `highp_mat3_dyn_mul` | `shaders.matrix.mul.dynamic_highp_mat3_mat3_fragment` | C1 | 39 | a `highp mat3` as 9 fp32 words, unpadded (u2.w0..u6.w0). 27 `FMA.f32` against varyings. Each colour lane narrowed alone (`FADD.f32 r.h0, r, -0`), `MKVEC.v2i16 r1, r1^.h0, u6.w1.h0` with the 1.0 constant |
| `struct_loop_array` | `shaders.struct.uniform.loop_struct_array_fragment` | C2 | 14 | the loop unrolled. The float members `s[i].a` narrowed one at a time (`FADD.f32 r0.h0, u3.w1, -0`, `FADD.f32 r1.h0, u4.w0, -0`) and paired by `MKVEC.v2i16`. The int sum `IADD.s32` twice, `S32_TO_F32`, `FADD.f32 .h0` |
| `struct_sampler_array` | `shaders.struct.uniform.sampler_array_fragment` | D | 19 | `V2F32_TO_V2F16 r1, u2.w1, u2.w0` (a member pair swapped), `FADD.f32 r2.h0, u3.w0, -0`, `MKVEC.v2i16 r2, r1.h0, r2^.h0`, `FMA.v2f16 r0, r0^, r2^, r3^.h00`, `F16_TO_F32` of the coordinate for `TEX_SINGLE` |
| `lk_struct_vec4_float` | `shaders.linkage.uniform_struct_vec4_float` | E | 14 | `FADD.f32 r0.h0, u2.w0, -0`, `FADD.f32 r1.h0, u2.w1, -0` (`val.a.x`, `val.b`, fp32 members), `FADD.v2f16 r0, r1^.h00, r0^.h00`, the `isOk` chain (`FCMP_OR.v2f16.ge.f1`), `IADD.v2u16 r0, r0^.h00, 0x0` |
| `lk_struct_fo_vec4_vec3` | `shaders.linkage.uniform_struct_fragment_only_vec4_vec3` | E | 14 | the same, the member words read in the other order (`u2.w1` first) |

"fs words" is the `fs.fragment` region's word count (`FS_WORDS` in the test).
At `9ff4131a` every one is refused with exactly "Valhall: a mediump fragment
shader uniform other than a float, vec2, vec3, vec4, vec4 array or int read in
its own fp16 lane pairs or as one lane, or one declared highp, is not lowered
yet".

## 4. What Mesa does (FAU and fp16 uniforms)

What `mali-unifmp-lowering.md` section 4 describes holds for all 19:

- **Storage.** `lower_precision` narrows a mediump or lowp float uniform
  that is not a struct member. The driver uploads it as fp16 halves, two
  components a word, each matrix column starting a word: a `mat3` column is
  two words, the last half 0. A highp uniform and a struct's float member
  stay fp32, one word a component, with `mat3` columns not padded. Ints and
  bools are one 32-bit word a component.
- **Push.** Only the words the program reads are pushed.
  `bi_opt_reorder_push` puts two words that one instruction reads into one
  64-bit slot, so the two matrices of `mat4_add_mat4` interleave. The
  **constants** of the program are pushed too (`inter_75`'s u2.w1,
  `rsg_tex65`'s u3.w0); only a zero is written inline (`0x0.h0`).
- **One half as an operand.** An instruction reads a FAU word's half in
  place with `.h0`/`.h1` (MKVEC, ATEST) or `.h00`/`.h11`/`.h10` (`v2f16`
  sources). A half and another 16-bit value become one word through
  `MKVEC.v2i16 x.h0, y.h0`, in the order the operand needs. This holds
  whether the other value is a constant (inline zero, or a FAU word, moved to
  a register with `MOV.i32` when it is in another slot than the half), a
  varying narrowed by `V2F32_TO_V2F16` or `FADD.f32 .h0`, or a computed
  value. `MKVEC.v2i16 x, #0` is lowered to `U16_TO_U32 x`.
- **fp32 values in an fp16 shader** are narrowed by `V2F32_TO_V2F16 r, a,
  b` when two lanes come together from one slot or a register pair, in
  either order. Otherwise each is narrowed alone by `FADD.f32 r.h0, x, -0`.

## 5. Lowering steps, in order

The steps are ordered by the cases they reach. "Forecast" is the HOST-ONLY
upper bound: the number of cases for which this text is no longer the first
refusal. A case passes only if nothing refuses after the step and the board
draws the right pixels.

| Step | Shapes | Site (`9ff4131a`) | Change | References that must become byte-equal | Forecast (first refusal) | dEQP groups |
|---|---|---|---|---|--:|---|
| **FR1** | A1, A2 | `nir_fs.rs:12414` (the catch-all of the fp16-block arm of `vectorise`, `nir_fs.rs:11782`) | One uniform half beside a **constant** as an operation's operand. The new leaf is a `MKVEC.v2i16` of the half (read in place) and the constant's half, in the operand's lane order. The constant is inline when zero (`0x0.h0`). Otherwise it is a pushed FAU word, moved to a register when it is not in the half's slot (`rsg_tex65`). This is fsunif4 section 4's S2/S3 arm. | **`inter_75`, `rsg_tex65`, `inter_9`, `rsg_cmp4`**; `deqp_unifmp_rsg_expr10`, `deqp_intval3_rsg_swizzle12_fs`, `deqp_texmiscres_fcm_rnd_cmp_ops`, `deqp_fsunif4_s3_*` | **53** | `shaders.random` 48, `fragment_ops.interaction` 5 |
| **FR4** | B1-B4 | `nir_fs.rs:12375` (the `v == w \|\| row_comps != 1` guard of the two-halves arm) | unifmp U3 (c)/(d), which did not land (`mali-unifmp-lowering.md` section 8). (c) Halves of a multi-word matrix or vector are read singly as `.h00`/`.h11` operands of `FADD/FMA.v2f16`, `FRCP.f16`, and `.h10` for a swapped pair (`rsg_cond61`). The result lanes are kept apart and recombined with `.h00`/`.h11` or `MKVEC`. (d) The slot interleave of two matrices that one instruction reads. This is the same pair-graph rebuild that opform O1/O2 need. | **`mat4_add_mat4`, `mat4_div_mat4`, `mat4_compmult_dyn`, `mat2_add_float`, `mat2_div_mat2`, `vec3_mat3_mul`, `rsg_cond61`**; `deqp_unifmp_{mat4_sub_mat4,vec4_mat4_mul}`, `deqp_fsunif_{mat4_add_float,mat2_mul_mat2}` | **34** | `shaders.matrix` 32, `shaders.random` 2 |
| **FR2** | A3, A4 | `nir_fs.rs:12414` | One uniform half beside **another lane** (a varying's, a computed one) as an operand. The colour-word arm above it (`Leaf::Pack` of the two lanes, either order) is extended to operands (fsunif4 S4/S5). | **`rsg_expr12`, `rsg_cmp40`**; `deqp_unif2_fs_other`, `deqp_fsunif4_s5_*` | **15** | `shaders.random` 15 |
| **FR5** | C1, C2 | `nir_fs.rs:11835` | unifmp U4 (= FM4): two fp32 uniform words that are not consecutive. Each lane is narrowed alone (`FADD.f32 r.h0, uN.wM, -0`) and the lanes are paired with `MKVEC.v2i16`. For the `highp mat3` shapes, also the fp32 FMA chain over unpadded columns. | **`highp_mat3_dyn_mul`, `struct_loop_array`**; `deqp_unifmp_{highp_mat3_mul,highp_vec3_mat3,struct_array,struct_nested}` | **8** | `shaders.matrix` 4, `shaders.struct` 4 |
| **FR7** | E | `mod.rs:1824` (`reads_member_words_apart` in the `bool_colour` route) | unifmp U5 (= FM5): the members are laid out as the walk reads them, using FR5's narrowing, instead of being refused | **`lk_struct_vec4_float`, `lk_struct_fo_vec4_vec3`**; `deqp_boolpix_lk_uniform_struct_{vec4,fragment_only_vec4}` | **6** | `shaders.linkage` 6 |
| **FR3** | A5, A6 | `nir_fs.rs:12414` | A colour word of a constant and a uniform half. The constant first at x,y mirrors the z,w arm (`Leaf::Lane { first: true }`). The half first and then a constant is `Leaf::Mk`'s form for a uniform half (`U16_TO_U32 u.h0` when the constant is 0). | **`inter_64`**; `deqp_fsunif4_s9_conv_{fs,combined}_94` | **3** | `shaders.random` 2, `fragment_ops.interaction` 1 |
| **FR6** | D | `nir_fs.rs:11852` | unifmp U6 (= FM6): an fp32 word beside a non-fp32 lane inside an fp16 operand. It is narrowed (as a pair, swapped where the operand needs it, or alone) and joined to the other lane with `MKVEC`. | **`struct_sampler_array`**; `deqp_unifmp_struct_sampler` | **2** | `shaders.struct` 2 |
| (none) | F | `mod.rs:1743` | unifmp U8: no Mesa reference can be drawn, so it stays refused | none | (1) | `uniform_api.random` 1 |
| | | | | | **121** (+1) | |

FR1, FR2 and FR3 change the same match (`vectorise`'s fp16-block arm, `nir_fs.rs:12353-12414`) and should be one commit series. FR1 comes first because it has the most cases. FR2 is the same leaf with a lane in place of the constant. FR4 is independent of them in code, but it needs opform O1/O2's regrouping of `v2f16` result lanes. FR7 and FR6 reuse FR5's narrowing, as in schedule 5.4 (FM4 before FM5/FM6).

## 6. Order relative to the pending and planned steps

Measured: the 121 programs and the 19 references were compiled on the result
commits of the three finished items that have not landed, each built on
its own:

- **`lower-train-3`** (plan #367, ae2fe717) moves **10 cases** off this
  text. A1: `comparison_ops.fragment.24` and `swizzle.fragment.8` compile.
  `basic_expression.{fragment,combined}.6` move to `FsVaryingLoad`, and
  `scalar_conversion.{fragment,combined}.26` and `comparison_ops.fragment.26`
  to `FragCoordMediump`. A3: `scalar_conversion.{fragment,combined}.45` move
  to `MixedPrecision`. A6: `basic_shader.64` (`inter_64`) moves to
  `MixedPrecision`.
- **`lower-vsuniarr`** (plan #402, d5c76221) moves 6 of the same 10
  (`.45` x2, `.26` x2, `comparison_ops.fragment.26`, `basic_shader.64`).
- **`lower-mixprec3`** (plan #402, 9ce264f3) moves none.

So after those land the residue is about **112 cases**: FR1 46, FR4 34, FR2
13, FR5 8, FR7 6, FR3 2, FR6 2, and 1 that is not lowered. Of the 19
references only `inter_64` changes its text there (to `MixedPrecision`).
`tests/mali_deqp_c/mali_deqp_fsunires.rs` accepts that text for it (`ALSO_REFUSED`),
so the test passes in either landing order. Re-probe the sites after
`lower-train-3` lands, because it moves lines of `nir_fs.rs`.

- **mixprec (mixprec2 M2-2, `mali-mixprec2-lowering.md`).** M2-2 widens a
  uniform half for an fp32 expression, and its two references then stop at
  this text as "a uniform half as an operation's operand". So **M2-2 lands
  with or after FR1/FR2 and FR4**, as that note says for FM2/FM3.
- **mixres (`mali-mixres-lowering.md`, MX3, MX5).** It is not built and
  does not touch the sites above. The cases that `lower-train-3` moves from
  A3/A6 to `MixedPrecision` (`scalar_conversion.*.45`, `basic_shader.64`)
  then belong to mixres. Order: no dependency either way.
- **Train 4** (`mali-train-4`, ready: loops, cf-dead/reordered lanes,
  K2/K4/K5/fix C, highp fragment, T1, audit F1/D1) does not touch
  `vectorise`'s uniform arms or `mod.rs:1743`/`:1824`. FR1-FR7 do not
  depend on it, but both edit `nir_fs.rs`. Put FR1-FR3 and FR4 in the
  **train after train 4**, together with mixprec2 M2-2, FR5-FR7 after them.
  FR4 goes with or after opform O1/O2 (still open, mali-train-3c handoff).
- **Criterion c2.** FR1 alone takes the text to 69 (66 after the pending
  items), under the 100 line. FR1 + FR4 leave 35 (32).

## 7. Caveats

- HOST-ONLY: the host library reads black pixels, so only compile and link
  outcomes are real. The forecast counts cases that leave this text, not
  passes. Cases may stop at the next refusal.
- The site is the last `FsUniform` raise printed before the refusal. A raise
  that a caller recovers from (a fallback route) could, in principle, print
  before the one that ends the compile. The 19 references were re-probed one
  by one and give the sites listed.
- `deqp_texmiscres_fcm_rnd_cmp_ops` (A1, `comparison_ops.fragment.26`)
  belongs to the running item `texmiscres-refs`, which owns
  that file. It is cited only.
- The Verdin iMX95 line count (472) was not re-measured. Section 1 counts
  first refusals over the NanoPC-T6 slices, the measure that criterion c2
  uses.

## 8. What landed (plan #387, item `mali-train-fsunires`)

HOST-ONLY. Each step is one commit. A reference a step lifts is byte-equal
with Mesa 26.2.1's words (`tests/mali_ref`), and one it does not make
byte-equal stays refused with the text it had: no reference moved to
"compiles with other words". The Mesa side of each finding below was read
from the shim's NIR pass by pass (`NIR_DEBUG=print` on the driver that
`tools/mali/drm_shim_ref.sh build` makes).

### FR1: one uniform half beside a constant, as an operand

`vectorise` (`nir_fs.rs`) makes the `vec2` of the half, read in place, and
the constant's half, in the operand's lane order (`Leaf::Lane`, or
`Leaf::Zext` for a zero after the half), and marks the node
(`Pairs::half_const`). `select` takes a marked node only where a
byte-equal reference draws it; every other reader keeps `FsUniform`:

| Reader | Order in the `vec2` | Other operand | Reference |
|---|---|---|---|
| a sum, the `vec2` second | half first, or constant first | a constant pair | `deqp_fsunires_inter_75`, `deqp_fsunif4_s3_expr_fs_20` |
| a sum, the `vec2` first | half first | a constant pair | `deqp_unifmp_rsg_expr10`, `deqp_intval3_rsg_swizzle12_fs` |
| a product, the `vec2` first or second | constant first | a constant pair | `deqp_fsunires_inter_9`, `deqp_fsunires_rsg_cmp4` |

Six references are byte-equal: `deqp_fsunires_{inter_75,inter_9,rsg_cmp4}`,
`deqp_unifmp_rsg_expr10`, `deqp_intval3_rsg_swizzle12_fs` and
`deqp_fsunif4_s3_expr_fs_20`. Three of them needed a rule of Mesa's that
the compiler did not have, and each rule also moved references of other
families:

- **`fmul(#a, fmul(b, #c))` is `fmul(fmul(a, c), b)`**
  (nir_opt_algebraic.py:2406) on a 16-bit pair once both lanes of each
  constant source are constants (`walk_nodes`). The vec4 operation's own
  sources are not all constant, so the rule fires after
  `nir_lower_alu_width`, per pair, and the two constants fold at fp16.
  `rsg_swizzle12_fs`'s other word needs it (`ffma (-6.5, 1.5), vec2(0.75,
  k), (5.0, 1.5)`). The product by ln 2 of `log`'s fp32 expansion is no
  16-bit product and is left alone (`deqp_highpfs_hp_log_vec3`). Also
  byte-equal by this rule: `deqp_idxloc_fs_tmp_vec2_dl_sl` (it compiled
  with its second `FMA`'s operands in the other order) and glmark2's
  non-separable blur `gm2_constfold_4` (it was the constant-product gap).
- **`flt a, a` is false** (nir_opt_algebraic.py:1710, true of a NaN too)
  in `cfdead.rs`, also for two reads of one local with no store between
  them. `inter_9`'s `if (b > float(b)) gl_FragColor = a;` is then dead, so
  the link drops the varying as Mesa's does (the reference has no varying
  program). Also byte-equal by this rule:
  `deqp_ctrlflow_vs_varying_select` (`if (n > n)`) and
  `deqp_mixres_rnd_block_store` (`if (c > c)`).
- **A constant-first `MKVEC` of a varying's lane second in a fused product
  of a constant pair** is admitted (`Pairs::note`): `rsg_swizzle12_fs`'s
  `MKVEC.v2i16 r0, u2.w1.h0, r0^.h0`, `FMA.v2f16 r0, u3.w0, r0^, u3.w1`.

Four references of this step's shapes stay refused, each with the
`FsUniform` text it had:

| Reference | Why it is not byte-equal yet | What it needs |
|---|---|---|
| `deqp_fsunires_rsg_tex65` | Its second word is `(7, 8.0) + (-6.75, j)`. GLSL packs the constructor's constants `(2.0, 7.0, 8.0)` into one `ir_constant`, so the pair reads `k.yz`, a swizzle across two 16-bit pairs. `nir_lower_alu_width` splits it (`alu_is_swizzled_in_bounds`), `7 - 6.75` folds, and the other lane is a sum of one lane (`FADD.v2f16 r1, 0x48000000.h11, u2.w1.h00`, then `MKVEC.v2i16 r1, u3.w1.h0, r1^.h0`). Whether the pair straddles depends on the `const int q` before it, and the IR does not say whether an int variable is `const`. | A `const` flag on the IR's locals (`ir::VarDecl`, set by the front end), read by `glsl_constant`. With it the split below applies as it is. |
| `deqp_fsunif4_s3_conv_fs_4` | `vec4(l, k, j, i) * h` has an `int k` among the constructor's arguments, so lower_precision leaves the product at fp32 (`FMA.f32 r0, r0^, u2.w1, 0x0.neg` of the varying, narrowed after). The fp16 walk takes it at fp16 (`Fs::hp_at_fp16`). | The fp32 product of a mediump varying's lane, narrowed after (mixres' family). |
| `deqp_fsunif4_s3_interaction_30` | Its `vec2(0.0, d)` is first in a sum beside a product. Mesa: `MKVEC.v2i16 r1, 0x0.h0, u2.w0.h0`, `FADD_IMM.v2f16 r1, r1^, #0xC7803800`, the other operand a constant pair once the varying's lane is `MKVEC`ed with its constant. | That place in `select`'s table, and the walk's sum of `(e - a, d - 7.5)` kept as Mesa's two constants. |
| `deqp_texmiscres_fcm_rnd_cmp_ops` | `vec4(0, b, ..) - vec4(a, int(-2), ..)`: Mesa negates the `vec2` of the half and the constant whole, a source modifier (`FADD.v2f16 r0, u3.w0, r0^.neg`). The walk folds the constant lane's negation and has a negation of one lane. | The vector negation of a `vec2` with a uniform's half, as `deqp_fclres_kneg_random` has it for a varying's lane. |

The split of `rsg_tex65` is in the walk for the cases the IR decides
(`glsl_constant`): a float variable's class says whether it is `const`
(precision.rs: a `const` that folds is stored at full width, a mediump
shader's variable at 16 bits). A pair with a lane that is an operation on
two constants is split when its constants are GLSL constant expressions
that straddle, kept when one of them is a variable (`deqp_kfold_c_expr58_fs`:
`vec4(o, n, m, l)` of a `float m` stays `fmul %6 (0.875, -0.875), %9`). Where
an int variable leaves it open, a pair with a uniform's half beside a
constant is refused and any other pair keeps the form it had.

**Forecast.** Section 5 gave FR1 an upper bound of 53 cases (46 after the
pending items). It was not measured again (`tools/mali/deqp-host-measure.sh`
needs the VK-GL-CTS host build). The bound now excludes the cases of the
four shapes above: of the 10 references section 5 names for FR1, 6 are
byte-equal and 4 stay refused.

### FR2: one uniform half beside another lane, as an operand

`vectorise` makes the `vec2` of the half and the other lane's tree
(`Leaf::Pack`, the colour-word arm's form) and marks it
(`Pairs::half_lane`). `select` takes it where the one byte-equal reference
draws it: first in a product with a varying's pair, the half first.
`deqp_fsunires_rsg_expr12` is byte-equal. It needed two more things, both
general:

- **The order of a pair's conversion in a slot of several variables.** Two
  float varyings the link packed as x, y are each their own `f2fmp` where
  the expression first reads them, and `nir_opt_vectorize` keeps the first
  one's lane low. `rsg_expr12` reads `c` (lane 1) before `b` (lane 0):
  `f2f16 %2.yx`, `V2F32_TO_V2F16 r0, r1^, r0^`. The first read is the first
  **live** one (`Fs::var_live_key`): the shader reads `b` earlier, in a
  colour store that a later one replaces. `conversion_order` marks the
  pair (`Conversions::swap`), and a reader of the pair or of one lane
  follows the conversion's halves (`half_swz`, `conv_lane`). The rule is
  applied to programs with a `half_lane` node only; elsewhere the walk
  keeps what it did.
- **A `vec2` of two lanes reads what its lanes read**, so a conversion a
  lane of it needs is made before the operation that reads the `vec2`
  (`select`'s `reads`).

Five references of FR2's shapes stay refused with the `FsUniform` text:

| Reference | Why | What it needs |
|---|---|---|
| `deqp_fsunif4_s5_conv_fs_63` | `MKVEC.v2i16 r1, r2^.h0, u2.w0.h0` (the lane first) times a constant pair. Our words differ only in where the other word's varying pair is converted: Mesa converts it before the `MKVEC` (`f2f16 %2.z`, `f2f16 %2.yx`, then `vec2`, `fmul`, `fmul`), ours before its own reader. Converting every lane an IR instruction reads ahead of its first operation fixes it but moves `deqp_mixcol_lz_rnd_other` and `deqp_varyres_rnd_cmp15` off their references, so the order is finer than that. | Where each variable's `f2fmp` stands among the operations of one instruction. |
| `deqp_fsunif4_s5_expr_fs_97`, `_74` | Refused before `vectorise`'s arm is reached with these lanes (another `FsUniform` site). | Their site probed again. |
| `deqp_fsunires_rsg_cmp40`, `deqp_unif2_fs_other` | The lane beside the half is a narrowed `FROUND.f32.rtz` result or a sum `lane_tree` has no form for (`ColourForm` inside the arm, kept as the uniform's text). | Those lanes as lanes alone. |

**Forecast.** Section 5 gave FR2 an upper bound of 15 cases (13 after the
pending items), not measured again. Of the 6 references it names, 1 is
byte-equal and 5 stay refused.

### FR3: a colour word of a constant and a uniform half

- **A constant, then the half** (shape A5) at the colour's first word as
  at its second (`Leaf::Lane { first: true }`, the arm unifmp U2 had for
  z,w): `deqp_fsunif4_s9_conv_fs_94` and `_combined_94` are byte-equal
  (`MKVEC.v2i16 r0, 0x0.h0, u2.w0.h0`, then `MKVEC.v2i16 r1, u2.w1.h0,
  u2.w0.h0`).
- **The half, then 0.0** (shape A6) as the colour's first word
  (`Leaf::Zext` of the half read in place): `deqp_fsunires_inter_64` is
  byte-equal (`U16_TO_U32 r0, u2.w0.h0`). The half before another
  constant, or as the colour's second word (whose high half ATEST reads),
  has no reference and keeps `FsUniform`.

All three references section 5 names for FR3 are byte-equal, so the
forecast stays 3 cases (2 after the pending items, section 6).
`tests/mali_deqp_c/mali_deqp_fsunires.rs`'s `ALSO_REFUSED` is empty now: `inter_64`,
the one reference with a second text (section 6), is byte-equal.

### Left out

- **FR4** (34 cases): it needs opform O1/O2's regrouping of the result
  lanes (section 5). O1 is not on main, and O2 only for a uniform matrix
  plus or minus a lane (`mali-opform-lowering.md`: "Not landed: O1, and
  O2's constant matrix"; `tests/mali_deqp_nir/mali_deqp_opform.rs`'s `LOWERED`).
- **FR5, FR6, FR7** (16 cases): not landed. A first arm for FR5 (two fp32
  uniform words that are not consecutive as the `vec2` of each narrowed
  alone, at the site section 5 names) was tried and lifted none of FR5's
  six references: five still refuse with `FsUniform` at another site and
  `deqp_unifmp_highp_vec3_mat3` at `select`'s operand table. FR6 and FR7
  reuse FR5's narrowing. Their references (`highp_mat3_dyn_mul`,
  `struct_loop_array`, `struct_sampler_array`, `lk_struct_*`) are refused
  as before.

### FR4, in part: uniform `mat2`/`mat3` columns (plan #402, item `lower-fsunif-old`)

HOST-ONLY, from proto-fsunif-old's diff (two arms in `nir_fs.rs`):

- `column_lanes`: the column path of a mediump `mat2` varying also takes a
  column of a uniform matrix (an operand `Fs::uniform_dword` reads). Mesa
  draws the same words for both: `FADD.v2f16 r1, u2.w0, r0.h00` per column,
  then `MKVEC` and a `.h11` sum.
- `scalar_pair`: a uniform half is a leaf of the scalar pair (like a
  constant, not a varying lane). That gives the per-lane `FMA` chains of
  `vec3 * mat3` and `vec2 * mat2`.

`mat2_add_float` and `vec3_mat3_mul` moved to `LOWERED` (byte-equal); the
same change makes `deqp_fsunif6_mat2_{add_float_lowp,sub_float}` and
`deqp_mpunif_{mul_mat2_float,mul_vec2_mat2,sub_lp_mat2_float}` byte-equal.
Still refused in B1-B4: `mat4_compmult_dyn`, `rsg_cond61` (the `.h10` swap),
and outside this file `deqp_unifmp_vec4_mat4_mul` (four-lane chains, z
appended to w), `deqp_fsunif6_mat4_mul_float` (Mesa's factored sum) and
`deqp_fsunif_mat2_mul_mat2` (FAU slot interleave of two matrices).
