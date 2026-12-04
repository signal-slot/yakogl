<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): mediump fragment-shader uniform shapes not covered by deqp_fsunif5

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**Status: study** (plan #402, item `ref-fsunif6`; issue #20). Nothing under
`src/` changed. References: `tools/mali/testdata/deqp_fsunif6_*`, pinned by
`tests/mali_deqp_fsunif6.rs`. Everything is HOST-ONLY, measured at the tip
`45cc999e7`; nothing ran on the NanoPC-T6.

## 1. Measure

`tools/mali/deqp-host-measure.sh --jobs 4 --chunk 100` over the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (5,838 cases; VK-GL-CTS
`93bca01`): 2,792 refuse on the host. **146** refuse first with "a mediump
fragment shader uniform other than a float, vec2, vec3, vec4, vec4 array or
int read in its own fp16 lane pairs or as one lane, or one declared highp"
(measure families: fs_struct_uniform 53, fs_mat_uniform 36, fs_other 34,
fs_int_uniform 23).

Coverage rule: a case is covered when its refusing fragment source (from the
measure's `src/`, trailing blanks trimmed) equals the `.frag` of an existing
`tools/mali/testdata/deqp_*` reference. 74 cases are covered
(`deqp_fsunif5_*` 31, `deqp_unif2_fs_struct_uniform` 7, `deqp_fsunif4_*`,
`deqp_fsunires_*`, `deqp_fsunif_*`, `deqp_unif2_fs_other`). **72** cases
(about 50 programs) are not. The site inside the compiler (file:line) was not
instrumented here, so shapes below are by program class, not by site.

## 2. Shapes and references (HOST-ONLY)

| Reference | Class | Example case | Cases with this program |
|---|---|---|--:|
| `initial_struct_in_array_fs` | `initial` bool/bvec4 struct_in_array, every compare `false` | `uniform_api.value.initial.render.struct_in_array.bool_bvec4_fragment` | 4 (also `_both`, `get_uniform`) |
| `initial_nested_fs` | same, `nested_structs_arrays` | `uniform_api.value.initial.render.nested_structs_arrays.bool_bvec4_fragment` | 4 |
| `mat2_add_float_lowp` | lowp mat2 + float | `shaders.matrix.add.uniform_lowp_mat2_float_fragment` | 1 |
| `mat2_sub_float` | mediump mat2 - float | `shaders.matrix.sub.uniform_mediump_mat2_float_fragment` | 1 |
| `mat4_mul_float` | mediump mat4 * float | `shaders.matrix.mul.uniform_mediump_mat4_float_fragment` | 1 |
| `mat2_div_float_lowp` | lowp mat2 / float | `shaders.matrix.div.uniform_lowp_mat2_float_fragment` | 1 (byte-equal at the tip, the test is not ignored) |
| `mat4_div_mat4_lowp` | lowp mat4 / mat4 | `shaders.matrix.div.uniform_lowp_mat4_mat4_fragment` | 1 (tip refusal: a fragment operand no reference draws, not the FS uniform one) |
| `rsg_basic_expr14` | random expression, uniform half beside a constant | `shaders.random.basic_expression.fragment.14` | 2 (`combined.14`) |

Each reference is the dEQP program verbatim (`.license` names the case),
drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim`
(Mesa 26.2.1 drm-shim in `$CONNECTED_DEPS_DIR/mesa-shim`); `.nir.sha` from
`tools/mali/nir_refs.sh 'deqp_fsunif6_*'` (8 written, 0 errors). All eight
refuse at the tip with the exact text pinned in `refusals_pinned`.

## 3. Left uncovered (for a later item)

Up to eight shapes were taken. Still without a reference (same classes, other
operands): matrix `mul` of `vec2/vec3/vec4` by matrix (lowp/mediump), `mat2`
`mul`/`mul_assign` dynamic and uniform forms, `matrixcompmult` dynamic lowp,
`mul_assign.dynamic_highp_mat3`, `shaders.struct.uniform.dynamic_loop_struct_array`,
`uniform_api.random.23`, and about 25 `shaders.random.{basic_expression,
scalar_conversion,conditionals,swizzle,texture}` programs.
