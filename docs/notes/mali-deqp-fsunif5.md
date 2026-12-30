<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): the mediump fragment-shader uniform shapes still refused at 37c92674

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: study** (plan #402, item `ref-fsunif5`; issue #20). Nothing under
`src/` changed. The references are `tools/mali/testdata/deqp_fsunif5_*`,
pinned by `tests/mali_deqp_c/mali_deqp_fsunif5.rs`. Everything here was measured
HOST-ONLY at the tip **`37c92674`** (2026-12-02). Nothing ran on the
NanoPC-T6. Earlier work on this refusal is in `mali-deqp-fsunif.md`,
`mali-deqp-fsunif2.md`, `mali-deqp-fsunif4.md` and
`mali-fsunires-lowering.md`. The last one gives the shapes A1-F and the
steps FR1-FR7; this note keeps its names.

## 1. Measure

- **The run.** `tools/mali/deqp-host-measure.sh --jobs 4 --chunk 100` ran
  over the slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`,
  that is every case in their `refusals.tsv` (5,838). The CTS was VK-GL-CTS
  `93bca01` with the yakogl target, prepared by the script in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`.
- **The count.** **162** cases refuse first with "a mediump fragment shader
  uniform other than a float, vec2, vec3, vec4, vec4 array or int read in
  its own fp16 lane pairs or as one lane, or one declared highp". All 162
  refuse in the fragment shader. 96 of them are among the 272 cases with
  this board text. A run of those 272 alone (`--cases`) gave the same 96.
  The other 66 had a different text on the board. measure-402-mid5 counted
  146 at `758a4bb0`, an older tip.
- **The site.** The 162 cases have 127 distinct programs (`programs.tsv`).
  Each went through `mali_ref::compile_pair` (`tests/mali_corpus_diff.rs`)
  in a scratch copy of the tree in `$TMPDIR`. In that copy every
  `MaliError::FsUniform)` in `{nir_fs,mod,select,vec16}.rs` printed
  `file!():line!()` on the same line, so no line moved. The catch-all of
  the operand arm (`nir_fs.rs:13289`) also printed the pair's place and the
  kind of each lane. A case's site is the last one printed before its
  refusal. The copy was not committed.
- **Coverage.** A case is covered when the fragment source of its refusing
  program equals that of an existing `deqp_*` reference, after
  trailing-space trimming. It is also covered when its (site, place, lanes)
  shape has such a reference. The second test settles every case except
  the two new shapes N1 and N2.

## 2. Shapes (HOST-ONLY, 37c92674)

| Shape | Site | Cases | Example case | References | Refusal |
|---|---|--:|---|---|---|
| A1: operand, uniform half then a constant | `nir_fs.rs:13289` | 27 | `shaders.random.scalar_conversion.fragment.48` | `deqp_fsunires_{inter_75,rsg_tex65}`, `deqp_unifmp_rsg_expr10`, `deqp_intval3_rsg_swizzle12_fs`, `deqp_texmiscres_fcm_rnd_cmp_ops` | FsUniform |
| A2: operand, a constant then uniform half | `nir_fs.rs:13289` | 24 | `shaders.random.basic_expression.fragment.14` | `deqp_fsunires_{inter_9,rsg_cmp4}`, `deqp_fsunif4_s3_*` | FsUniform |
| A3: operand, uniform half then another lane | `nir_fs.rs:13289` | 9 | `shaders.random.scalar_conversion.fragment.45` | `deqp_fsunires_{rsg_expr12,rsg_cmp40}`, `deqp_unif2_fs_other` | FsUniform |
| A4: operand, another lane then uniform half | `nir_fs.rs:13289` | 7 | `shaders.random.texture.fragment.141` | `deqp_fsunif4_s5_*` | FsUniform |
| A5: colour x,y, a constant then uniform half | `nir_fs.rs:13289` | 2 | `shaders.random.scalar_conversion.fragment.94` | `deqp_fsunif4_s9_*` | FsUniform |
| A6: colour x,y, uniform half then a constant | `nir_fs.rs:13289` | 2 | `shaders.random.basic_expression.combined.46` | `deqp_fsunires_inter_64` | FsUniform |
| **N1**: bool/bvec4 struct members in the `bool_colour` route, words read apart (`reads_member_words_apart`) | `mod.rs:1838` (`:1861` at plan #377 `lower-fsunif5-n1`) | **46** | `uniform_api.value.assigned.by_value.render.struct_in_array.bool_bvec4_fragment` | **`deqp_fsunif5_{struct_in_array_fs,struct_in_array_both,nested_fs,nested_both,array_in_struct_both,array_in_struct_initial}`**; `deqp_unif2_fs_struct_uniform` (7 cases, program-equal) | FsUniform |
| B1-B4: halves of two words of one matrix or vector | `nir_fs.rs:13250` | 30 | `shaders.matrix.mul.uniform_lowp_mat4_mat4_fragment` | `deqp_fsunires_{mat4_add_mat4,mat4_div_mat4,mat4_compmult_dyn,mat2_add_float,mat2_div_mat2,vec3_mat3_mul,rsg_cond61}`, `deqp_fsunif_{mat4_add_float,mat2_mul_mat2}`, `deqp_unifmp_*`, `deqp_constres_sf_mul_uniform_lowp_mat4` | FsUniform |
| **N2**: a `mat2`/`mat4` uniform divided by a `float` uniform | `nir_fs.rs:13250` | **4** | `shaders.matrix.div.uniform_mediump_mat2_float_fragment` | **`deqp_fsunif5_{mat2_div_float,mat4_div_float}`** | FsUniform |
| C1/C2: fp32 words not consecutive | `nir_fs.rs:12518` | 8 | `shaders.matrix.mul_assign.dynamic_highp_mat3_fragment` | `deqp_fsunires_{highp_mat3_dyn_mul,struct_loop_array}`, `deqp_unifmp_*` | FsUniform |
| D: an fp32 member beside a sampler struct's lane | `nir_fs.rs:12535` | 2 | `shaders.struct.uniform.sampler_fragment` | `deqp_fsunires_struct_sampler_array`, `deqp_unifmp_struct_sampler` | FsUniform |
| F: a float uniform past the 64th row | `mod.rs:1757` (`:1780` at `lower-fsunif5-n1`) | 1 | `uniform_api.random.23` | none (Mesa's shim cannot draw it) | FsUniform |
| | | **162** | | | |

The operand-arm cases outside `mali-fsunires-lowering.md`'s lists
(`fragment_ops.interaction.basic_shader.31`, `random.texture.fragment.109`
in A1, `.141` in A4, `basic_expression.combined.46` in A6) have the same
place and lanes as the referenced ones, so they get no new reference.

## 3. The new references

### N1 (46 cases, 12 programs)

These are dEQP's `uniform_api` struct cases of `bool_bvec4`, in the
`_fragment` and `_both` forms, for each of `array_in_struct`,
`nested_structs_arrays` and `struct_in_array`:

- `info_query`
- `value.assigned.{basic_array_assign_full,basic_array_assign_partial}`
  (only `array_in_struct`)
- `value.assigned.by_{pointer,value}.{get_uniform,render}`
- `value.initial.{get_uniform,render}`

The struct's bool members are fp32 words, and the walk reads more than
four of them, or reads them not consecutive. `reads_member_words_apart`
refuses that in the `bool_colour` route (`mod.rs:1838`, `:1861` at
`lower-fsunif5-n1`; the FR7 site of
`mali-fsunires-lowering.md`, whose E shapes were `shaders.linkage` float
members).

| Reference | dEQP case | Program stands for (cases) | fs words | Mesa |
|---|---|---|--:|---|
| `struct_in_array_fs` | `uniform_api.value.assigned.by_value.render.struct_in_array.bool_bvec4_fragment` | 5 | 29 | each member word into `LSHIFT_AND.i32` / `LSHIFT_OR.i32 .. .not` chains (a compare with `false` is the word negated), `MUX.v2i16 r0, 0x0, 0x3C000000.h11, r0^.h00`: the varying is the vertex shader's 1.0, folded |
| `struct_in_array_both` | `...struct_in_array.bool_bvec4_both` | 5 | 30 | the same chains; the varying `LD_VAR_BUF_IMM.f32`, `FADD.f32 r1.h0`, then `MUX.v2i16 r0, 0x0, r1^.h00, r0^.h00` |
| `nested_fs` | `...nested_structs_arrays.bool_bvec4_fragment` | 5 | 38 | 21 member words (`u2.w0`..`u12.w0`) in one AND tree |
| `nested_both` | `...nested_structs_arrays.bool_bvec4_both` | 5 | 37 | the same, the varying as in `struct_in_array_both` |
| `array_in_struct_both` | `...array_in_struct.bool_bvec4_both` | 7 | 36 | as `deqp_unif2_fs_struct_uniform` (its fragment-only twin) with the loaded varying |
| `array_in_struct_initial` | `uniform_api.value.initial.render.array_in_struct.bool_bvec4_fragment` | 2 (the 6 `initial` programs: 12) | 29 | every compare against `false`: one `LSHIFT_OR.i32` tree of all words, `MUX.v2i16 r0, 0x3C000000.h11, 0x0, r0^.h00` (the select reversed) |

The six `initial` programs (`_fragment` and `_both` of the three layouts)
differ from the `assigned` ones only in the constants: all `false`. Mesa
then ORs the words instead of ANDing negations, so one of them gets its own
reference. The `assigned` `_fragment` program of `array_in_struct` is
`deqp_unif2_fs_struct_uniform` (7 cases).

### N2 (4 cases)

These are `shaders.matrix.div.uniform_{lowp,mediump}_{mat2,mat4}_float_fragment`
(`res = u_in0 / u_in1`, both uniforms). The `mul` of a matrix by a float has
the B shape and is covered by `deqp_constres_sf_mul_uniform_lowp_mat4`.
The `div` of two matrices is covered by `deqp_fsunires_mat{2,4}_div_mat{2,4}`.

| Reference | fs words | Mesa |
|---|--:|---|
| `mat2_div_float` | 13 | `FRCP.f16 r1, u3.w0.h00` once, then `FMA.v2f16 r, u2.w1.h00, r1.h00, -0` per single half of the matrix, `FADD.v2f16 r0, u2.w0.h11, u2.w1.h11` for `res[0][1] + res[1][1]` (before the multiply), `MKVEC.v2i16` of the lanes, `MKVEC.v2i16 r2, r0^.h0, u3.w1.h0` with the pushed 1.0 |
| `mat4_div_float` | 22 | `FRCP.f16 r0, u6.w0.h00`, the column sums `FADD.v2f16` of `.h00`/`.h11` halves first, then `FMA.v2f16` by the reciprocal, one whole-word `FMA.v2f16 r1, u4.w1, r0.h00, r1^` |

All eight were drawn with `tools/mali/deqp_ref.sh <vert> <frag>
tools/mali/testdata/deqp_fsunif5_<name> --instrument shim`. They use the
shim that `tools/mali/drm_shim_ref.sh build` made in
`$CONNECTED_DEPS_DIR/mesa-shim` from `mesa-26.2.1.tar.xz`, whose sha256 is
the one in `third_party/mesa-26.2.1/UPSTREAM`. Each was drawn with
`--uniform-values`. The `.nir.sha` files come from
`tools/mali/nir_refs.sh 'deqp_fsunif5_*'` (8 written, 0 errors). Each
source is the program, verbatim from the measure's `.qpa`, and each
`.license` names its case. At `37c92674` all eight refuse with exactly the
text above.

## 4. Where the lowering goes

- **N1** is the `bool_colour` route at `mod.rs:1838` (`:1861` at
  `lower-fsunif5-n1`). Mesa reads each bool
  member as a whole FAU word (`uN.wM`) in integer `LSHIFT_AND/OR.i32`
  chains, so the walk does not have to keep the words consecutive. The
  route would lay out the struct's bool and bvec4 member words as Mesa's
  push does, and feed the `iand`/`ior` tree. `deqp_unif2_fs_struct_uniform`
  is the same lowering. Plan #387's `mali-train-fsunires` (FR7, not landed
  at this tip) changes this route for float members. The lowering item
  should re-run `tests/mali_deqp_c/mali_deqp_fsunif5.rs` after it lands.
- **N2** is the two-halves arm at `nir_fs.rs:13250` (FR4 of
  `mali-fsunires-lowering.md`): single halves `.h00`/`.h11` as `FMA.v2f16`
  operands against one `FRCP.f16` of the float uniform's half. It lands
  with FR4's `mat2_div_mat2` / `mat4_div_mat4`.

A lowering that takes a reference removes its `#[ignore]`, moves its entry
from `REFUSED` to `MATCHED` in `tests/mali_deqp_c/mali_deqp_fsunif5.rs`, and moves the
pin.

### 4.1 N1 as lowered (plan #402 `lower-fsunif5`)

Five of the six N1 references are byte-equal; Plan #387's FR7 had not
landed, so the lowering stands on this tip's route:

- `reads_member_words_apart` (`mod.rs`) skips bool and bvec members: Mesa
  reads their words whole, with no narrowing to pair. (`is_float_uniform`'s
  range ends at `bvec3`, so a `bvec4` member counted as a float before.)
- `Fs::bool_product` (`nir_fs.rs`, the folded-varying `_fs` form) pairs the
  leaves in `mix_product`'s rounds instead of a balanced split: the same
  tree for 3 and 8 leaves, Mesa's for 6 (`iand(iand(P54, P32), P10)`) and
  9. A bool word's `inot` is the second operand of its pair.
- `word_not_order` (`nir_fs.rs`, after the DCE on the `bool_colour` route)
  puts a bool word's `inot` right before the one `iand` that reads it,
  with that `iand`'s origin: Mesa's rules make it there, and the pressure
  scheduler then keeps the order.
- With a varying the link keeps (`_both`, the vertex shader's product),
  `mix_product` takes a chain of 32-bit masks alone too: the same rounds,
  then the 16-bit select of the narrowed lane.

`array_in_struct_initial` (every member compared with `false`) stays
refused with the same text, now raised by `word_not_order`: Mesa folds each
`iand` of two `inot`s into `inot(ior(..))` (De Morgan) and ends in one
`ior` chain of all the words and a select with its sides swapped. That
lowering is left open (built since 4.2).

### 4.2 The rest of N1 (plan #377 `lower-fsunif5-n1`)

HOST-ONLY, on main at `6dd73c16f`. Plan #377's spikes
`spike-unitype-fsstruct` and `spike-boolcolour-order` were made before 4.1
landed: 4.1 already lays the bool member words as Mesa reads them and pairs
the leaves in Mesa's order, so their two steps came down to:

- **N1 step 1** (`mod.rs` `is_float_uniform`): `GL_BOOL_VEC4` (0x8B59)
  joins the int and bool types, so a `bvec4` uniform no longer makes a highp
  fragment shader `mixed`. `reads_member_words_apart` keeps its `bools`
  count (`Fs::bool_words_apart`, the guard of `word_not_order`) as it was:
  a `bvec4` member's words still count there.
- **The tree** (`nir_fs.rs` `Fs::bool_product`): plan #402's
  `lower-fsunif6` change (`c9ea70bbd`, on its branch, not on main), taken
  as it was. Two 32-bit `inot`s paired are the `inot` of their `ior` (De
  Morgan, nir_opt_algebraic.py:1783), the operand of more words first
  (`Fs::mask_words`), the later leaf on a tie; an `iand`'s later leaf that
  is an `inot(ior)` goes second when the earlier leaf reads more words; the
  `b2f` of an `inot` is `bcsel(m, 0.0, 1.0)`. These order rules are fitted
  to the references, not traced in Mesa.

Byte-equal now: `deqp_fsunif5_array_in_struct_initial` (so all six N1
references), `deqp_unif2_fs_struct_uniform` (compared with its member
values), and `deqp_fsunif6_initial_struct_in_array_fs` and
`initial_nested_fs`. `mat4_div_float` (N2) stays refused. No other
reference moved (every `tests/mali_*.rs` target: 1509 passed, 0 failed),
and no glmark2 verdict moved (`mali_glmark2_corpus`: 27 of 33 scenes
compile-clean, as before).

## 5. Caveats

- HOST-ONLY: the host library reads black pixels, so only compile and link
  outcomes are real. The counts are first refusals, not passes.
- The measure covered the cases the board refused (the slices'
  `refusals.tsv`), not the whole must-pass list. A case the board passed
  could reach this text only through a host-board difference
  (`hostboard-diff`), and none was measured here.
- The site is the last raise printed. A raise that a caller recovers from
  prints too, so a program with several raises was read at its last one.
