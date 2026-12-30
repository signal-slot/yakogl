<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): mediump fragment-shader uniform shapes not covered by deqp_fsunif5 or deqp_fsunif6

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `40d05e7d`, `93bca01`, `3c2db3eb`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: G4 and G8 lowered, the rest study** (plan #402, items
`ref-fsunif7`, `proto-fsunif7`, `lower-fsunif7`; issue #20). See section 6. The references are `tools/mali/testdata/deqp_fsunif7_*`,
pinned by `tests/mali_deqp_c/mali_deqp_fsunif7.rs`. Everything here was measured
HOST-ONLY at the tip **`6bcdc354`** (2026-12-04). Nothing ran on the
NanoPC-T6. Earlier work on this refusal: `mali-deqp-fsunif.md`,
`mali-deqp-fsunif2.md`, `mali-deqp-fsunif4.md`, `mali-deqp-fsunif5.md`,
`mali-fsunires-lowering.md`, and the pending `ref-fsunif6`
(`deqp_fsunif6_*`, branch head `40d05e7d`, not on this tip).

## 1. Measure

- **The run.** `tools/mali/deqp-host-measure.sh --jobs 4 --chunk 100` over
  the slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`, every
  case of their `refusals.tsv` (5,838). The CTS was VK-GL-CTS `93bca01`
  with the yakogl target, prepared by the script in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`. 2,600 cases refused on the host.
- **The count.** **151** cases refuse first with "a mediump fragment
  shader uniform other than a float, vec2, vec3, vec4, vec4 array or int
  read in its own fp16 lane pairs or as one lane, or one declared highp",
  all in the fragment shader (measure family `unitype`). ref-fsunif5
  counted 162 at `37c92674`, ref-fsunif6 146 at `45cc999e7`.
- **Coverage by program.** A case is covered when its refusing fragment
  source (the measure's `src/`, trailing blanks trimmed) equals the `.frag`
  of a `tools/mali/testdata/deqp_*` reference, the eight `deqp_fsunif6_*`
  of `40d05e7d` included. **89** are covered (`deqp_fsunif5_*` 32,
  `deqp_fsunif6_*` 13, `deqp_unif2_fs_struct_uniform` 7,
  `deqp_fsunif4_*` 9, `deqp_fsunires_*` 11, ...). **62** are not; all 62
  still refuse with this text.
- **The site and the shape.** The 62 programs and every refusing `deqp_*`
  reference went through `mali_ref::compile_pair` in a scratch copy of the
  tree (in `$TMPDIR`, not committed) where every raise of
  `MaliError::FsUniform` in `{nir_fs,mod,select,vec16}.rs` printed
  `file!():line!()` on its own line, so no line moved; the two operand
  rules of the select pass (`nir_fs.rs:17374`, the uniform half beside a
  constant, and `:17392`, the half-and-lane `vec2`) also printed each
  offending pair node: the operation, which operand is the half, and the
  other operand's kind. A case's site is the last raise printed. A shape is
  the site plus that node description; a shape is covered when a
  refusing reference has the same one.

## 2. Shapes (HOST-ONLY, 6bcdc354)

Lines are at `6bcdc354`. A `_fragment` case and its `_combined` twin share
the fragment shader, so most programs stand for two cases.

| Shape | Site | Cases | Example case | Reference |
|---|---|--:|---|---|
| **G1**: half times a constant pair, the constant not first (`FMUL`, and the `FFMA` it folds into) | `nir_fs.rs:17374` | 7 | `shaders.random.basic_expression.fragment.26` | **`mul_const_bexpr26`** |
| **G2**: half plus a constant pair, the constant first | `nir_fs.rs:17374` | 6 | `shaders.random.scalar_conversion.fragment.34` | **`add_const_sconv34`** |
| **G3**: `initial` bool/bvec4 `multiple_nested_structs_arrays`, member words read apart | `mod.rs:1856` | 4 | `uniform_api.value.initial.render.multiple_nested_structs_arrays.fragment` | **`initial_multi_nested_fs`** |
| **G4**: half times a converted lane (`Mk`) | `nir_fs.rs:17374` | 4 | `shaders.random.basic_expression.fragment.80` | **`mul_mk_bexpr80`** |
| **G5**: half plus a lane (`Mk`, a varying's half) | `nir_fs.rs:17374` | 4 | `shaders.random.conditionals.fragment.78` | **`add_lane_cond78`** |
| **G6**: a half-and-lane `vec2` (`Pairs::half_lane`) in a sum | `nir_fs.rs:17392` | 4 | `shaders.random.basic_expression.fragment.34` | **`add_pack_bexpr34`** |
| **G7**: half times an `FFMA` tree | `nir_fs.rs:17374` | 3 | `shaders.random.basic_expression.fragment.24` | **`mul_tree_bexpr24`** |
| **G8**: a lane or a varying pair times the half, the half second | `nir_fs.rs:17374` | 3 | `shaders.random.scalar_conversion.fragment.76` | **`mul_lane_sconv76`** |
| left: matrix halves of two words: `mul.uniform_{lowp,mediump}_mat2_float`, `mul.uniform_{lowp,mediump}_mat4_mat4`, `mul.uniform_{lowp,mediump}_vec2_mat2`, `mul.dynamic_{lowp,mediump}_mat2_mat2`, `mul_assign.dynamic_{lowp,mediump}_mat2` | `nir_fs.rs:14856` | 10 | `shaders.matrix.mul.uniform_mediump_mat2_float_fragment` | none |
| left: lowp twins of referenced mediump matrix programs (`sub` mat2-float, `div` mat4/float, `mul` mat2*mat2, vec3*mat3, vec4*mat4, `matrixcompmult` dynamic mat4) | `nir_fs.rs:14856` | 6 | `shaders.matrix.mul.uniform_lowp_vec3_mat3_fragment` | the mediump twin's (`deqp_fsunif6_mat2_sub_float`, `deqp_fsunif5_mat4_div_float`, `deqp_fsunif_mat2_mul_mat2`, `deqp_fsunires_vec3_mat3_mul`, `deqp_unifmp_vec4_mat4_mul`, `deqp_fsunires_mat4_compmult_dyn`) |
| left: fp32 words not consecutive | `nir_fs.rs:13991` | 2 | `shaders.matrix.mul_assign.dynamic_highp_mat3_fragment`, `shaders.struct.uniform.dynamic_loop_struct_array_fragment` | same site: `deqp_fsunires_{highp_mat3_dyn_mul,struct_loop_array}` |
| left: a uniform's half negated beside a constant | `nir_fs.rs:14344` | 4 | `shaders.random.conditionals.fragment.26`, `scalar_conversion.fragment.26` | same site: `deqp_texmiscres_fcm_rnd_cmp_ops` |
| left: half plus an `FNEG` | `nir_fs.rs:17374` | 2 | `shaders.random.scalar_conversion.fragment.62` | none |
| left: a uniform half and another lane as the colour's word | `nir_fs.rs:14954` | 1 | `shaders.random.basic_expression.combined.46` | none (`deqp_fsunires_inter_64`, its old reference, compiles now) |
| left: a half-and-lane `vec2` times a constant | `nir_fs.rs:17392` | 1 | `shaders.random.texture.fragment.141` | `deqp_fsunif4_s5_conv_fs_63` (same node) |
| left: a float uniform past the 64th row | `mod.rs:1775` | 1 | `uniform_api.random.23` | none (Mesa's shim cannot draw it) |
| | | **62** | | |

The eight largest uncovered shapes got a reference; G1-G8 hold 35 of the
62 cases. The rest is in section 4.

## 3. The references

| Reference | dEQP case | Stands for (cases) |
|---|---|---|
| `mul_const_bexpr26` | `shaders.random.basic_expression.fragment.26` | `basic_expression.*.{26,29}`, `scalar_conversion.*.48`, `swizzle.fragment.48` (7) |
| `add_const_sconv34` | `shaders.random.scalar_conversion.fragment.34` | `scalar_conversion.*.{34,99}`, `basic_expression.*.44` (6) |
| `initial_multi_nested_fs` | `uniform_api.value.initial.render.multiple_nested_structs_arrays.fragment` | `value.initial.{get_uniform,render}.multiple_nested_structs_arrays.{fragment,both}` (4); its `assigned` twin is `deqp_fsunif2_multi_nested` |
| `mul_mk_bexpr80` | `shaders.random.basic_expression.fragment.80` | `basic_expression.*.80`, `conditionals.*.55` (4) |
| `add_lane_cond78` | `shaders.random.conditionals.fragment.78` | `conditionals.*.78`, `scalar_conversion.*.13` (4) |
| `add_pack_bexpr34` | `shaders.random.basic_expression.fragment.34` | `basic_expression.*.34`, `scalar_conversion.*.45` (4) |
| `mul_tree_bexpr24` | `shaders.random.basic_expression.fragment.24` | `basic_expression.*.24`, `fragment_ops.interaction.basic_shader.99` (3) |
| `mul_lane_sconv76` | `shaders.random.scalar_conversion.fragment.76` | `scalar_conversion.*.76`, `swizzle.fragment.30` (3) |

Each was drawn with `tools/mali/deqp_ref.sh <vert> <frag>
tools/mali/testdata/deqp_fsunif7_<name> --instrument shim`
(`--uniform-values`) on the shim that `tools/mali/drm_shim_ref.sh build`
made in `$CONNECTED_DEPS_DIR/mesa-shim` from `mesa-26.2.1.tar.xz` (sha256
as in `third_party/mesa-26.2.1/UPSTREAM`). That shim redraws
`deqp_fsunif5_mat4_div_float` byte-equal. The `.nir.sha` files come from
`tools/mali/nir_refs.sh 'deqp_fsunif7_*'` (8 written, 0 errors). Each
source is the program verbatim from the measure's `.qpa`; each `.license`
names its case. At `6bcdc354` all eight refuse with exactly the text
above.

## 4. Left for a later item

- The ten matrix cases at `nir_fs.rs:14856` (five programs of two
  precisions each: `mat2 * float`, `mat4 * mat4`, `vec2 * mat2`, dynamic
  `mat2 * mat2`, `mul_assign` dynamic `mat2`) have no reference of their
  operation. They are the next references to make (`deqp_fsunif8`), unless
  the B-shape lowering (FR4 of `mali-fsunires-lowering.md`) takes them as
  it takes the referenced ones.
- `scalar_conversion.*.62` (half plus an `FNEG`) and
  `basic_expression.combined.46` (colour word, `nir_fs.rs:14954`) have no
  reference.
- The lowp twins, `nir_fs.rs:13991` and `:14344` cases were counted as
  covered by a reference of the same site and form; a lowering should
  re-measure them.
- `uniform_api.random.23` has no Mesa draw (`mali-deqp-fsunif5.md`, F).

## 5. Caveats

- HOST-ONLY: the host library reads black pixels, so only compile and link
  outcomes are real. The counts are first refusals, not passes.
- The measure covered the cases the board refused (the slices'
  `refusals.tsv`), not the whole must-pass list.
- The site is the last raise printed. A raise a caller recovers from prints
  too.
- `deqp_fsunif6_*` is not on `6bcdc354`; its cases were counted as covered.
  The pending `lower-fsunif5` (`3c2db3eb`) was not on this tip either and
  may change sites and counts.

## 6. Lowering (`proto-fsunif7`, `lower-fsunif7`)

`proto-fsunif7` wrote three rules in `nir_fs.rs`:

- `op()` makes the second factor's `vec2` first in an `FMUL` of two
  same-lane `Lane`/`Lane` or `Mk`/`Mk` leaves.
- `select` admits `Mk` second in a product.
- `select` draws a uniform's half beside a constant in such a product.

These rules are on main as plan #377's `lower-res3-select` (`a3fee1841`;
see `mali-deqp-misc.md`, "The `FsUniform` guards in `select` and
`vectorise`"). They make G4 (`mul_mk_bexpr80`) and G8 (`mul_lane_sconv76`)
byte-equal, and `tests/mali_deqp_c/mali_deqp_fsunif7.rs` lists both in `MATCHED`. On
that tip, `lower-fsunif7` found nothing more to land. The prototype covers
no other reference.

What stays refused, and why (all six are still `#[ignore]`d, each with its
`FsUniform` pin):

- G1 (`mul_const_bexpr26`) and G6 (`add_pack_bexpr34`): with this guard
  opened, the next refusal they meet is the `gl_FragColor` lane refusal
  (according to `proto-fsunif7`).
- G2 (`add_const_sconv34`), G5 (`add_lane_cond78`) and G7
  (`mul_tree_bexpr24`): opening the guard compiles them, but the output
  differs from Mesa. They need Mesa's vectorising and scheduling order.
  Mesa's NIR follows definition order, and the scalar walk does not record
  it.
- G3 (`initial_multi_nested_fs`): the boolean colour path (`mod.rs`). Per
  `proto-fsunif7-g3`, it needs a De Morgan chain, a four-word cap that is
  lifted, and 64-bit pairing.

None of these has a written prototype diff. Plan #402 does not plan
designing one (the owner's rule of 2026-12-06, issue #11251).
