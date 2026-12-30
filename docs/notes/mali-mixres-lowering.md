<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the MixedPrecision residue at 0179615c, case by case, and its steps (HOST-ONLY design)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01861b0e3ef3c387027a9791e6d065f900c`, `81b3ce1937caaeb46633326367e34bb4a469de73`, `2c0c659632fea5cffe35f036fe964a897c3b8065`, `81b3ce19`, `2c0c6596`, `3f9a40cc`, `3c0037fe`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item mixres-refs. This is a design note: nothing under `src/`
changes. It adds 26 Mesa 26.2.1 references
(`tools/mali/testdata/deqp_mixres_*`), pinned by `tests/mali_deqp_d/mali_deqp_mixres.rs`,
and this note. It does not edit the earlier notes. Read
`mali-mixprec2-lowering.md` first: its steps M2-1 to M2-4c are the
skeleton here. `mali-mixcol-lowering.md` steps 3 and 5 are MX3 and MX5.

## 1. The measure

* **Tip.** `0179615ce8a2` (main, 2026-11-29), measured as it is (no
  local change; `commit` in the output says `tip=0179615ce`). This note
  landed with the measure at `7183f6713b44` (2026-11-28, `f15d5369c`); the
  measure was run again at this tip and gives the same 84 cases. An
  earlier run of this item at `41be7d36e613` (2026-11-28, closed pull
  request #17446) gave 93; the last bullet gives the difference.
* **CTS.** VK-GL-CTS `93bca01861b0e3ef3c387027a9791e6d065f900c` (the
  commit of `tools/cts/deps.toml`), prepared by the script itself in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host` (the script's `<deps>`; shallow fetch, `fetch_sources.py`,
  `tools/cts/cts-yakogl-target.patch`).
* **Command** (4 cores):

```sh
tools/mali/deqp-host-measure.sh --out "$PWD/build/measure" --jobs 3 --chunk 100
```

* **Result.** All 10,597 cases of the slices `2026-11-15-t6-gles2-S{1..4}-37305608`
  began. 106 chunk processes exited 1 (dEQP's "not every case passed"),
  and none crashed. 4,452 cases meet a refusal (4,490 at `7183f671`). **84 have `MixedPrecision`
  as their first refusal** (`measure.tsv`'s `host_refusal`). All 84 are
  fragment refusals and all are must-pass: 78 Fail and 6 NotSupported by the
  board's status at `37305608`. By group: `shaders.operator` 42,
  `shaders.random` 29, `shaders.loops` 6, `shaders.functions` 3,
  `fragment_ops.interaction` 2, `shaders.matrix` 1, `shaders.struct` 1.
  The text is rank 13 of the first refusals by case count at this tip.
* **Against the earlier counts.** `mali-deqp-families.md` 19.1 at
  `e9033663` gives 89 (operator 41, random 29, matrix 7), and a measure at
  `349f989f` gave the same 89 cases. At `41be7d36` there were 93: those 89
  plus four that reached this text then,
  `matrix.div.const_highp_mat{2,3,4}_mat{2,3,4}` (board family `367:ARITH`)
  and `operator.common_functions.step.highp_float` (board family `intval`).
  At the tip there are 84: the 93 less the nine
  `matrix.{add,sub,div}.const_highp_mat{2,3,4}_mat{2,3,4}`, which compile
  now (no refusal on the host). `acd108f9d` ("fold a mediump shader's
  highp constant trees at fp32 (vsconst step D)") landed `lower-vsconst`
  on main between the two. Every one of the 84 is one of the 93 and keeps
  its step of section 2; no case is new. At `0179615c` the 84 are the same
  84 cases as at `7183f671`, checked name by name against section 2.2: the
  Mali compiler changes between the two tips (the fragment `||`, the kept
  loop that reads a local array, the link-time wait of a control-flow
  fragment shader, the vertex cube read) move none of them.

### 1.1 How each case's site was found

The sites were found at `41be7d36` (the earlier run) by the method of
`mali-mixprec2-lowering.md` section 1. The probe was not run again at
`0179615c`: the 84 cases and their first refusal are the same there, and
the line numbers below are those of the tip `0179615c`, found by the text
of each line (the same line as at `41be7d36` and `7183f671`):

1. A scratch worktree of the tip in `$TMPDIR` (never this branch) got a
   marker after each setter that can turn the flag `Fs::mixed` /
   `FsPrecision::mixed` on, and before each `return Err(MixedPrecision)`.
   The setters are `mod.rs:1243` (a declaration), `:1280` (a parameter),
   `nir_fs.rs:3861`, `:4268`, `:5154` (`fp16_operand`, a highp varying
   lane), `:5159` (`hp32_float`), `:5582` (`highp_locals_copy`), `:5584`
   (`highp_consts_fold`, new with `acd108f9d`), `:5618`, `:7311`, `:7469`
   and `:7478`. The returns are `mod.rs:1654`, `:1816`
   (the flag check), `nir_fs.rs:5216` and `:7811` (the "product or sum on
   an fp32 value" arm).
2. A scratch test compiled the 93 pairs of `41be7d36` (`build/measure/src/<case>.vert|.frag`,
   verbatim from the `.qpa`) through `tests/mali_ref::compile_pair`. A
   walk return names the site. Otherwise the site is the first setter.
3. **The flag alone.** The same copy, with the flag check (`mod.rs:1816` at the tip)
   skipped by an environment switch. **All 60 flag cases compile.**
4. **The unlanded results.** Plan #402's `lower-mixprec3`
   (`81b3ce1937caaeb46633326367e34bb4a469de73`) carries the highp-island
   compares and `overwritten_stores`, the M2-1 mechanism. `lower-vsconst`
   (`2c0c659632fea5cffe35f036fe964a897c3b8065`) folds a mediump shader's
   highp constant trees at fp32. At `41be7d36` neither was on main; at the
   tip `lower-vsconst` is (`acd108f9d`), and the four references it made
   byte-equal are byte-equal at the tip. `lower-mixprec3` is still not. Each
   tree, unmodified (81b3ce19 with its duplicate `vivante-st` line of
   `capi/Cargo.toml` removed locally so cargo loads it), compiled the 26
   references and the 4 new cases, each in its own cargo target directory.
   Their outcomes on the 89 earlier cases come from the `349f989f` measure:
   the commits and the pairs are the same, so the outcome is.

Sites of the 84 (the 93 at `41be7d36` less the nine matrix cases):

| site | what | cases |
|---|---|--:|
| `nir_fs.rs:7811` return | an operand the fp32 sum or product arm rejects: a mediump float uniform (29), a 32-bit `Fneg` (2), a 32-bit `F2f32` (1), a highp varying lane (1); the split by operand was measured at `349f989f` on the same 33 cases | 33 |
| flag, setter `nir_fs.rs:5154` | a highp varying lane read by an fp16 operation (`fp16_operand`) | 35 |
| flag, setter `nir_fs.rs:5584` | a global `const highp mat` whose highp operations `highp_consts_fold` does not fold: the `mat2` product (a sum of products, not the lone product or sum `fold_const32` takes). At `41be7d36` the setter was the declaration (`mod.rs:1209`) and held 10 cases | 1 |
| flag, setter `nir_fs.rs:5582` | `highp_locals_copy`: a highp local that is not a `gl_FragCoord` copy | 9 |
| flag, setter `mod.rs:1280` | a highp parameter | 3 |
| flag, setter `nir_fs.rs:5159` | a value of a highp varying's fp32 island (`hp32_float`) | 3 |
| | **total** | **84** |

## 2. Every case in a step

The step names are those of `mali-mixprec2-lowering.md` section 4
(M2-*), `mali-mixcol-lowering.md` step 3 (MX3) and step 5 (MX5), and new
ones (MR*). "81b3ce19" is the first refusal at `lower-mixprec3`'s result
(measured at `41be7d36`; that result is still not on main). The flag
setters and returns are named by their line at the tip.
HOST-ONLY: "compiles" judges no pixels.

### 2.1 Per-step table

| step | mechanism (one line) | cases | dEQP groups | first refusal at 81b3ce19 | references |
|---|---|--:|---|---|---|
| M2-1 | an output store a later unconditional store overwrites is dead, including one inside a bare `{ }` block | 18 | `random.{texture,trigonometric,scalar_conversion,swizzle,exponential}.*` 16, `fragment_ops.interaction.basic_shader` 2 | off the text for all 18: compiles 4, fclane 4, `FsUniform` 3, `TexKind` 2, `Arithmetic` 2, `FsOperandForm` 2, `TexCoord` 1 | mixprec2 `rnd_sconv36`, `rnd_swz4`, `rnd_tex140`; **`rnd_block_store`** |
| MR1 | **new**: a store is also dead when only dead stores read it, as in the chain `gl_FragColor = x * gl_FragColor; gl_FragColor = gl_FragColor; gl_FragColor = y;` (M2-1's rule keeps it, because a later statement reads `gl_FragColor`) | 4 | `random.comparison_ops.fragment.36`, `random.scalar_conversion.{fragment,combined}.36`, `random.texture.fragment.45` | `MixedPrecision` for all 4. With the chain removed by text (at `349f989f`): compiles 2, `ArithConstant` 1, `TexKind` 1 | mixprec2 `rnd_sconv36` (it is this chain) |
| M2-2 | a live mediump float uniform as an operand of an fp32 sum or product, widened `F16_TO_F32 r, u.wN.hK` at each read | 9 | `random.conditionals.{fragment.1,84,97,combined.1}`, `random.texture.fragment.{27,116,137}`, `random.trigonometric.fragment.43`, `struct.local.nested_struct_array_fragment` | `MixedPrecision` for all 9 | mixprec2 `struct_nested`, mixcol `int_uniform_struct`; **`rnd_cond1`** |
| M2-3 | a raw highp varying lane, or a 32-bit `fneg` folded into the consumer's `.neg`, as an fp32 operand | 2 | `operator.sequence.side_effects.highp_float_int`, `random.texture.fragment.145` | `MixedPrecision` for both | mixprec2 `seq_side`, t3gap `mixprec2_rnd_tex145` |
| M2-4a | clear the flag of a highp parameter (`mod.rs:1280`) and of `highp_locals_copy` (`nir_fs.rs:5582`) for the sequence locals | 6 | `functions.qualifiers.{in,inout,out}_highp_float`, `operator.sequence.no_side_effects.highp_{float_int,vec4,vec4_ivec4_bvec4}` | `MixedPrecision` for all 6 | mixprec2 `hp_out_param`, mixcol `hp_param`, `hp_seq`; **`hp_inout_param`**, **`hp_seq_vec4`**, **`hp_seq_bvec4`** |
| M2-4b | fold the `const highp` matrix product at fp32 and round it to fp16 once, so that `highp_consts_fold` (`nir_fs.rs:5584`) takes it. The `add`/`sub`/`div` folds landed with `acd108f9d`: those 9 cases compile at the tip and left the 93 | 1 | `matrix.mul.const_highp_mat2_mat2` | `MixedPrecision` | mixprec2 `hp_mat2_add`; **`hp_mat2_mul`**; byte-equal at the tip (the landed part): **`hp_mat3_add`**, **`hp_mat4_sub`**, **`hp_mat2_div`**, **`hp_mat4_div`** | mixprec2 `hp_mat2_add`; **`hp_mat3_add`**, **`hp_mat4_sub`**, **`hp_mat2_mul`**, **`hp_mat2_div`**, **`hp_mat4_div`** |
| M2-4c (compares) | the highp varying island at fp32 through a compare: `FCMP_OR.f32` and the `MUX.v2i16` b2f | 23 | `operator.binary_operator.{equal,greater,greater_or_equal,less,less_or_equal}.highp_*` 8, `operator.float_compare.*.highp_vec{2,3,4}` 15 | **compiles, all 23** | mixprec4 (6), mixprec3 `hp_bvec4`, mixcol `hp_bool`; **`hp_lt_vec3`**, **`hp_bin_eq_vec3`** (both byte-equal at 81b3ce19) |
| M2-4c (rest) | the island at fp32 through `fract`, `sqrt`, `length` and `distance`, narrowed once at the mediump consumer | 8 | `operator.common_functions.fract.highp_{float,vec3}`, `operator.exponential.sqrt.highp_{float,vec3,vec4}`, `operator.geometric.length.highp_{float,vec2}`, `operator.geometric.distance.highp_float` | `MixedPrecision` for all 8 | mixprec2 `hp_fract`, `hp_sqrt_vec3`, `hp_length_vec2`; **`hp_fract_vec3`**, **`hp_sqrt_float`**, **`hp_sqrt_vec4`**, **`hp_distance`** |
| MR2 | **new**: the island at fp32 through the fp32 transcendental kernels (`sin`, `cos`, `tan`, `log`, `log2`, `pow`). None of them is among mixprec2's 65 G310 cases. Four are byte-equal once the flag is clear | 6 | `operator.angle_and_trigonometry.{sin,cos,tan}.highp_float`, `operator.exponential.{log,log2,pow}.highp_float` | `MixedPrecision` for all 6 | **`hp_sin`**, **`hp_cos`**, **`hp_tan`**, **`hp_log`**, **`hp_log2`**, **`hp_pow`** |
| MR3 | **new**: `step(edge, x)` of two highp varying lanes. Mesa compares at fp32 (`FCMP_OR.f32.ge`) and selects 1.0 or 0.0 at fp16 (`MUX.v2i16`, `U16_TO_U32`), then the mediump colour `FMA.v2f16`. Byte-equal once `fp16_operand` (`nir_fs.rs:5154`) stops setting the flag for it | 1 | `operator.common_functions.step.highp_float` (new at `41be7d36`) | `IntValue` ("an integer or boolean value"; the text of 81b3ce19's base, which predates the FS int lowering on main) | **`hp_step`** |
| MX3 | a highp float loop accumulator in a mediump shader (`highp_locals_copy`, `nir_fs.rs:5582`) with a uniform or a dynamic trip count. The constant-count shape, mixcol `hp_loop`, compiles at `41be7d36` and at the tip | 6 | `loops.{for,while,do_while}_{uniform,dynamic}_iterations.basic_highp_float` (all 6 NotSupported on the board) | `MixedPrecision` for all 6 | mixcol `hp_loop`; **`hp_loop_for_uniform`**, **`hp_loop_while_dynamic`**, **`hp_loop_do_while_uniform`** |
| MX5 | width judged on live nodes only (the zero product `* vec4(0, 0, 1, a)`) | **0** | its references' cases (`random.scalar_conversion.fragment.97` and `.27`) are not among the 84; no case of the 84 has the shape | - | mixcol `f2i_rnd`, `f2i_dead` |
| | **total** | **84** | | 42 still `MixedPrecision`, 27 compile, 15 at other texts | |

### 2.2 The cases of each step

* **M2-1 (18).** `fragment_ops.interaction.basic_shader.{1,64}`,
  `random.exponential.fragment.91`, `random.scalar_conversion.{fragment,combined}.{45,86}`,
  `random.swizzle.fragment.{4,43}`, `random.texture.fragment.{5,18,36,47,61,140}`,
  `random.trigonometric.fragment.{6,42,91}`. The rejected operand at the
  return is a mediump uniform in 16 of them, `Fneg` in `texture.140` and
  `F2f32` in `texture.5`. With the dead stores removed by text (at
  `349f989f`), 17 of them met the same first refusal as at 81b3ce19. The
  18th, `basic_shader.1`, has its overwriting store inside a bare block,
  which the text rewrite does not reach; 81b3ce19 does reach it. So
  81b3ce19's `overwritten_stores` is the whole of M2-1 for these cases.
* **MR1 (4).** Listed in the table. Each has `gl_FragColor = gl_FragColor;`
  between two dead stores.
* **M2-2 (9).** The same 9 as `mali-mixprec2-lowering.md` M2-2. With the
  dead stores removed they still refuse at the return with a mediump
  uniform operand. `texture.137` has two dead stores and one live uniform
  operand.
* **M2-3 (2), M2-4a (6), MR2 (6), MR3 (1), MX3 (6).** Listed in the table.
* **M2-4b (1).** `matrix.mul.const_highp_mat2_mat2`. The nine
  `matrix.{add,sub,div}.const_highp_mat{2,3,4}_mat{2,3,4}` that were here
  at `41be7d36` compile at the tip.
* **M2-4c compares (23).** `binary_operator.equal.highp_{float,vec2,vec3,vec4}`,
  `binary_operator.{greater,greater_or_equal,less,less_or_equal}.highp_float`,
  and `float_compare.{equal,greaterThan,greaterThanEqual,lessThan,lessThanEqual}.highp_vec{2,3,4}`.
* **M2-4c rest (8).** Listed in the table.

## 3. The 26 references (Mesa 26.2.1)

Each was drawn with `tools/mali/deqp_ref.sh <pair> tools/mali/testdata/deqp_mixres_<name>
--instrument shim`: the G610 drm-shim built by
`LLVM_DIR=/usr/lib/llvm-21 tools/mali/drm_shim_ref.sh build mesa-26.2.1.tar.xz "$CONNECTED_DEPS_DIR/mesa-shim"`
from the tarball of `third_party/mesa-26.2.1/UPSTREAM` (its sha256
checked). 23 were drawn at `349f989f`; at `41be7d36` this shim redrew all 23 from
that tip's `.qpa` pairs byte for byte (every pair is also byte-equal to the
committed one). The three new ones (`hp_mat2_div`, `hp_mat4_div`,
`hp_step`) were drawn at `41be7d36`. At `7183f671` every reference's
`.vert` and `.frag` is byte-equal to its case's pair in the tip's
`.qpa`, so no reference was redrawn; no case at the tip needs a new one. At
`0179615c` the same holds for the 22 references whose case is among the
84 (the four `add`/`sub`/`div` cases compile, so the measure writes no
source for them), and `f8f103bab` has since added `deqp_mixprec5_lt_vec3`,
the same case and pair as `hp_lt_vec3`. Then
`tools/mali/g310_check.sh 'deqp_mixres_*'` reported **26 identical, 0
differ**: G310v2 and G610 give the same words. Each `.vert` and `.frag` has
its `.license` naming the case. `hp_mat3_div` is not drawn: it is
`hp_mat2_div`'s and `hp_mat4_div`'s shape at another size, as
`hp_mat3_add` is for `add`.

"Flag skipped" is the scratch copy of `41be7d36` with the flag check
off (section 1.1, item 3). It shows how far each step is from Mesa's words
once the refusal goes. "81b3ce19" and "2c0c6596" are the unlanded results
of section 1.1, item 4 (MIX = the `MixedPrecision` text).

| reference (`deqp_mixres_`) | dEQP case (`functional.`) | step | Mesa `fs.fragment` words | at the tip (0179615c) | at 81b3ce19 | at 2c0c6596 | flag skipped (41be7d36) |
|---|---|---|--:|---|---|---|---|
| `rnd_block_store` | `fragment_ops.interaction.basic_shader.1` | M2-1 | 8 | MIX | `FsOperandForm` | MIX | MIX (the fp32 sum-or-product return, `:7811` at the tip) |
| `rnd_cond1` | `shaders.random.conditionals.fragment.1` | M2-2 | 14 | MIX | MIX | MIX | MIX (the fp32 sum-or-product return, `:7811` at the tip) |
| `hp_inout_param` | `shaders.functions.qualifiers.inout_highp_float_fragment` | M2-4a | 13 | MIX | MIX | MIX | **byte-equal** |
| `hp_seq_vec4` | `shaders.operator.sequence.no_side_effects.highp_vec4_fragment` | M2-4a | 21 | MIX | MIX | MIX | 22 words against 21 |
| `hp_seq_bvec4` | `shaders.operator.sequence.no_side_effects.highp_vec4_ivec4_bvec4_fragment` | M2-4a | 25 | MIX | MIX | MIX | **byte-equal** |
| `hp_mat3_add` | `shaders.matrix.add.const_highp_mat3_mat3_fragment` | M2-4b | 7 | **byte-equal** | MIX | **byte-equal** | one FAU word: ours `3f9a40cc`, Mesa `3f9a40cd` (folded at fp16, not at fp32) |
| `hp_mat4_sub` | `shaders.matrix.sub.const_highp_mat4_mat4_fragment` | M2-4b | 7 | **byte-equal** | MIX | **byte-equal** | **byte-equal** |
| `hp_mat2_mul` | `shaders.matrix.mul.const_highp_mat2_mat2_fragment` | M2-4b | 7 | MIX | MIX | MIX | 15 words against 7: the product is not folded (Mesa: two `MOV.i32` of FAU words) |
| `hp_mat2_div` | `shaders.matrix.div.const_highp_mat2_mat2_fragment` | M2-4b | 7 | **byte-equal** | `ArithConstant` | **byte-equal** | one FAU word: ours `3c0037fe`, Mesa `3c003800` (folded at fp16, not at fp32) |
| `hp_mat4_div` | `shaders.matrix.div.const_highp_mat4_mat4_fragment` | M2-4b | 7 | **byte-equal** | `ArithConstant` | **byte-equal** | **byte-equal** |
| `hp_lt_vec3` | `shaders.operator.float_compare.lessThan.highp_vec3_fragment` | M2-4c | 16 | MIX | **byte-equal** | MIX | **byte-equal** (17 words against 16 at `349f989f`) |
| `hp_bin_eq_vec3` | `shaders.operator.binary_operator.equal.highp_vec3_fragment` | M2-4c | 13 | MIX | **byte-equal** | MIX | 18 words against 13 |
| `hp_fract_vec3` | `shaders.operator.common_functions.fract.highp_vec3_fragment` | M2-4c | 18 | MIX | MIX | MIX | 20 words against 18 |
| `hp_sqrt_float` | `shaders.operator.exponential.sqrt.highp_float_fragment` | M2-4c | 12 | MIX | MIX | MIX | 12 words against 12, other words |
| `hp_sqrt_vec4` | `shaders.operator.exponential.sqrt.highp_vec4_fragment` | M2-4c | 24 | MIX | MIX | MIX | 23 words against 24 |
| `hp_distance` | `shaders.operator.geometric.distance.highp_float_fragment` | M2-4c | 10 | MIX | MIX | MIX | the vertex program differs: `vs.varying` 21 words ours, 5 Mesa's; one `vs.position` FAU word (`00000010` against `00000000`) |
| `hp_sin` | `shaders.operator.angle_and_trigonometry.sin.highp_float_fragment` | MR2 | 18 | MIX | MIX | MIX | **byte-equal** |
| `hp_cos` | `shaders.operator.angle_and_trigonometry.cos.highp_float_fragment` | MR2 | 18 | MIX | MIX | MIX | **byte-equal** |
| `hp_tan` | `shaders.operator.angle_and_trigonometry.tan.highp_float_fragment` | MR2 | 23 | MIX | MIX | MIX | 24 words against 23 |
| `hp_log` | `shaders.operator.exponential.log.highp_float_fragment` | MR2 | 16 | MIX | MIX | MIX | 16 words against 16, other words |
| `hp_log2` | `shaders.operator.exponential.log2.highp_float_fragment` | MR2 | 13 | MIX | MIX | MIX | **byte-equal** |
| `hp_pow` | `shaders.operator.exponential.pow.highp_float_fragment` | MR2 | 16 | MIX | MIX | MIX | **byte-equal** |
| `hp_step` | `shaders.operator.common_functions.step.highp_float_fragment` | MR3 | 11 | MIX | `IntValue` | `IntValue` | **byte-equal** |
| `hp_loop_for_uniform` | `shaders.loops.for_uniform_iterations.basic_highp_float_fragment` | MX3 | 17 | MIX | MIX | MIX | 23 words against 17 |
| `hp_loop_while_dynamic` | `shaders.loops.while_dynamic_iterations.basic_highp_float_fragment` | MX3 | 20 | MIX | MIX | MIX | 27 words against 20 |
| `hp_loop_do_while_uniform` | `shaders.loops.do_while_uniform_iterations.basic_highp_float_fragment` | MX3 | 18 | MIX | MIX | MIX | 24 words against 18 |

The `ArithConstant` and `IntValue` refusals at 81b3ce19 and 2c0c6596 are
most likely the texts of those results' older bases (main has since lifted
the arithmetic and FS integer refusals these cases met); rebased on the tip,
the outcome may be MIX or the words. The test accepts them because they
were measured.

What Mesa does in the new shapes:

* **MR2.** The highp varying is loaded at fp32. The kernel is fp32:
  `FSIN_TABLE.u6`/`FCOS_TABLE.u6` and `FMA_RSCALE.f32` for sin, cos and
  tan (tan adds `FRCP.f32` and a product), `FREXPE.f32.log`,
  `FLOGD.f32` and `FMA.f32` for log. One narrowing, `FADD.f32 r0.h0, r0^,
  0x0.neg`, comes before the mediump colour `FMA.v2f16`. The walk already
  builds this for sin, cos, log2 and pow (byte-equal with the flag
  skipped). So for those the step is only to stop `fp16_operand`
  (`nir_fs.rs:5154`) setting the flag when the reader is an fp32 kernel.
  tan and log need their kernel's word order.
* **MR3.** `LD_VAR_BUF_IMM.f32 ... v2` loads both lanes at fp32,
  `FCMP_OR.f32.ge.m1` compares them, `MUX.v2i16 r0, 0x0, 0x3C000000.h11`
  selects fp16 1.0 or 0.0, `U16_TO_U32` and the colour `FMA.v2f16 ...
  0x3800 (0.5), 0x3400 (0.25)`. The walk gives exactly that with the flag
  skipped, as for MR2's four.
* **MX3.** The counter is an fp32 value (`IADD_IMM.i32 r2, 0x0,
  #0x3D4CCCCD` for 0.05, `FADD.f32 r2, r2^, u2.w0`), and the compare is
  `FCMP_OR.f32.ge` against the uniform count. The colour's varying lanes
  are narrowed once before the loop (`V2F32_TO_V2F16`), and the loop body
  only swaps halves (`MKVEC.v2i16`). Ours is 6 or 7 words longer.
* **M2-4b.** All five are constant colours of two FAU words. Mesa folds
  `const highp` at fp32 and rounds to fp16 once: `hp_mat3_add`'s
  `3f9a40cd`, `hp_mat2_div`'s `3c003800` (at `41be7d36`, folded at fp16,
  ours were `3f9a40cc` and `3c0037fe`). The tip folds `add`, `sub` and
  `div` that way (`acd108f9d`) and the four are byte-equal.
  `hp_mat2_mul` needs the matrix product folded: each result lane is a
  sum of two products of constants, which `highp_consts_fold` does not
  take.
* **M2-1, bare block.** `rnd_block_store`'s first store is overwritten by
  a store inside `{ ... }`, which is unconditional. Mesa keeps only the
  last value, so the fp32 `vec4(l, k, j, i) * vec4(-2, g, -2, -0.25)` of
  the mediump uniform `l` and the int uniform `k` leaves no words.

## 4. Order

Counts are the HOST-ONLY cases that leave `MixedPrecision` first. None of
them is a board result.

1. **M2-4c compares (23) and M2-1 (18)**: `lower-mixprec3` (plan #402,
   81b3ce19, not on main at the tip) already does both. 41 cases leave the text, 27 of them
   compile. If train 3c lands its own M2-1 and M2-4c instead, it should
   take 81b3ce19's `overwritten_stores` (bare blocks included) and
   check `hp_lt_vec3` and `hp_bin_eq_vec3` byte-equal; `hp_lt_vec3` is
   byte-equal at `41be7d36` with the flag skipped.
2. **MR2 (6), MR3 (1) and M2-4a (6)**: all three stop a flag where the
   walk already gives Mesa's words. With the flag skipped, 7 references
   are byte-equal (`hp_sin`, `hp_cos`, `hp_log2`, `hp_pow`, `hp_step`,
   `hp_inout_param`, `hp_seq_bvec4`). So was mixprec2's `hp_out_param`
   at 8133663c (its note, M2-4). This is the cheapest step. tan, log and
   `hp_seq_vec4` follow in the same session if their words come.
   Train 3c's M2-3 (plan #387 item mali-train-3c) made `hp_seq_vec4` and
   `hp_seq_bvec4` byte-equal (`mali-mixprec2-lowering.md`, "M2-3 (landed
   for `seq_side`)"): their tests are no longer ignored.
   Plan #402 `lower-mixprec-old` landed MR2: the six transcendentals
   (`hp_sin`, `hp_cos`, `hp_tan`, `hp_log`, `hp_log2`, `hp_pow`) are
   operations of the highp island (nir_fs/fold.rs `hp32_op`,
   `Fs::hp_pow32_of`) and byte-equal; their tests are no longer ignored.
3. **M2-4b (1)**: `lower-vsconst` landed (`acd108f9d`): the
   `add`/`sub`/`div` trees fold at fp32, their 9 cases compile at the tip,
   and `hp_mat3_add`, `hp_mat4_sub`, `hp_mat2_div` and `hp_mat4_div` are
   byte-equal (now plain tests). What is left is the matrix product fold
   for `hp_mat2_mul` (`matrix.mul.const_highp_mat2_mat2`, 1 case); it is
   small and can ride with step 2.
4. **MR1 (4)**: iterate M2-1's deadness, so that a store read only by dead
   stores is dead. This is a small change after M2-1, and 2 of its 4 cases
   then compile.
5. **M2-2 (9) and M2-3 (2)**: the fp32 sum-or-product arm's (`nir_fs.rs:7811`) operand forms, in one session.
6. **M2-4c rest (8)**: the fp32 island through `fract`, `sqrt`, `length`
   and `distance`. `hp_distance` also needs the vertex side: Mesa's vertex
   program is 5 `vs.varying` words and ours is 21.
7. **MX3 (6)**: the fp32 loop accumulator and counter. It shares the loop
   lowering of `mali-loops-lowering.md`. All 6 are board NotSupported
   (`shaders.loops`), so it goes last.
8. **MX5**: no case at the tip. Keep `f2i_rnd`/`f2i_dead` pinned, and
   plan no session.

Totals: 18 + 4 + 9 + 2 + 6 + 1 + 23 + 8 + 6 + 1 + 6 + 0 = **84**.

## 5. The test

`tests/mali_deqp_d/mali_deqp_mixres.rs` (features `--no-default-features --features
host-test,gpu-mali,shaderc-online,no-shader-table`). Each reference has
an `assert_matches` test: the four byte-equal at the tip (`hp_mat3_add`,
`hp_mat4_sub`, `hp_mat2_div`, `hp_mat4_div`) run as plain tests, the 22
others are `#[ignore]`d. `references_parse` checks the files and
`FS_WORDS`. `refusals_pinned` accepts a reference's outcome at 7183f671 (the same at 0179615c),
or the one measured at 81b3ce19 (`lower-mixprec3`, the M2-1 and M2-4c
mechanism train 3c also lands) (`PINS`):

* `hp_lt_vec3` and `hp_bin_eq_vec3`: byte-equal at 81b3ce19;
* `rnd_block_store`: refused with `FsOperandForm` at 81b3ce19, the next
  refusal once its dead store is gone;
* `hp_step`: `IntValue` at 81b3ce19 (the text of its older base).

So the pins stay green whether train 3c's M2-1 and M2-4c, or this item,
land first. The test passes at 7183f671 and at 0179615c with the same pins. A step that moves a reference to
another outcome updates its pin in the same commit, and drops the
`#[ignore]` of a reference it makes byte-equal.

## 6. Reproducing

```text
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d -- mali_deqp_mixres::
# one reference (MESA_SHIM_WORK defaults to $CONNECTED_DEPS_DIR/mesa-shim)
tools/mali/deqp_ref.sh build/measure/src/<case>.vert build/measure/src/<case>.frag \
    tools/mali/testdata/deqp_mixres_<name> --instrument shim
tools/mali/g310_check.sh --scratch "$TMPDIR/g310" 'deqp_mixres_*'
# the 84 cases: measure.tsv rows whose host_refusal starts "a fragment shader that mixes highp"
awk -F'\t' '$8 ~ /mixes highp/' build/measure/measure.tsv
```
