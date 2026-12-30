<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): mediump fragment-shader uniform shapes no existing reference covers (deqp_mpunif)

**Status: partly lowered** (plan #402, items `ref-mpunif`, then
`lower-fsunif-old`, section 3; issue #20). The references are `tools/mali/testdata/deqp_mpunif_*`,
pinned by `tests/mali_deqp_d/mali_deqp_mpunif.rs`. Measured HOST-ONLY at the tip
`7a91313bb`; nothing ran on the NanoPC-T6. Related: `mali-deqp-fsunif7.md`
(whose "left" matrix rows these references take), `mali-deqp-fsunif5.md`.

## 1. Measure

`tools/mali/deqp-host-measure.sh` over the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (5,838 cases, VK-GL-CTS
`93bca01`): 2,567 refuse on the host; **118** refuse first, in the fragment
shader, with "a mediump fragment shader uniform other than a float, vec2,
vec3, vec4, vec4 array or int read in its own fp16 lane pairs or as one lane,
or one declared highp". A case is covered when its refusing fragment source
(trailing blanks trimmed) equals the `.frag` of a `tools/mali/testdata/deqp_*`
reference: **74** are, **44** are not. The count is lower than fsunif7's 151
because that note counted every case whose text starts so, from the tip
before later lowerings. I did not re-instrument the raise sites; the site of
the matrix halves is the one `mali-deqp-fsunif7.md` names (`nir_fs.rs:14856`
at `6bcdc354`, the `ubo.half(d)` arm, now near `:14879`).

## 2. Shapes

| Shape | Cases | Example case | Reference |
|---|--:|---|---|
| mediump `mat2` uniform times a varying `float` | 2 | `shaders.matrix.mul.uniform_mediump_mat2_float_fragment` | **`mul_mat2_float`** |
| varying `vec2` times a `mat2` uniform | 2 | `shaders.matrix.mul.uniform_mediump_vec2_mat2_fragment` | **`mul_vec2_mat2`** |
| varying `mat4` times a `mat4` uniform | 2 | `shaders.matrix.mul.uniform_mediump_mat4_mat4_fragment` | **`mul_mat4_mat4`** |
| varying `mat2` times a `mat2` uniform | 2 | `shaders.matrix.mul.dynamic_mediump_mat2_mat2_fragment` | **`mul_dyn_mat2`** |
| `res *= u_in1` with a `mat2` uniform | 2 | `shaders.matrix.mul_assign.dynamic_mediump_mat2_fragment` | **`muas_dyn_mat2`** |
| lowp `mat4` uniform divided by a `float` uniform | 1 | `shaders.matrix.div.uniform_lowp_mat4_float_fragment` | **`div_lp_mat4_float`** |
| `matrixCompMult` of a varying and a `mat4` uniform, lowp | 1 | `shaders.matrix.matrixcompmult.dynamic_lowp_mat4_mat4_fragment` | **`cmult_dyn_lp_mat4`** |
| lowp `mat2` uniform minus a varying `float` | 1 | `shaders.matrix.sub.uniform_lowp_mat2_float_fragment` | **`sub_lp_mat2_float`** |
| left: lowp twins of the mediump matrix programs above (`mul.*_lowp_{mat2_mat2,vec3_mat3,vec4_mat4}`) | 3 | `shaders.matrix.mul.uniform_lowp_vec3_mat3_fragment` | the mediump twin's |
| left: random programs of the fsunif7 shapes G1-G8 (other seeds, `combined` twins) | 22 | `shaders.random.basic_expression.combined.29` | `deqp_fsunif7_*` |
| left: `fragment_ops.interaction.basic_shader.99`, `random.swizzle.fragment.30` | 2 | `shaders.random.swizzle.fragment.30` | none (operand forms) |
| left: `random.texture.fragment.141`, `matrix.mul_assign.dynamic_highp_mat3`, `struct.uniform.dynamic_loop_struct_array`, `uniform_api.random.23` | 4 | `uniform_api.random.23` | `deqp_fsunif4_s5_conv_fs_63`, `deqp_fsunires_*`, none (no Mesa draw) |

Every reference was refused at `7a91313bb` with the FsUniform text above
(the test pins the ones still refused; section 3 lists the ones lowered
since). Each was drawn once with `deqp_ref.sh --instrument shim`;
`.nir.sha` by `tools/mali/nir_refs.sh 'deqp_mpunif_*'`.

The random programs (the `random.*` programs) are other seeds of the
fsunif7 shapes G1-G8 and are taken by the same lowering; I made no
reference for them.

## 3. Lowered (plan #402, item `lower-fsunif-old`)

HOST-ONLY. `mul_mat2_float`, `mul_vec2_mat2` and `sub_lp_mat2_float` are
byte-equal: `nir_fs.rs` `column_lanes` takes a uniform `mat2` column as a
varying one (whole-column `FADD`/`FMA.v2f16` on the FAU word), and
`scalar_pair` takes a uniform half as a leaf of a lane's scalar chain (the
per-lane `FMA` chains of `vec2 * mat2`). Their pins and `#[ignore]`s are
gone. `mul_mat4_mat4`, `mul_dyn_mat2`, `muas_dyn_mat2`, `div_lp_mat4_float`
and `cmult_dyn_lp_mat4` stay refused with the FsUniform text.
