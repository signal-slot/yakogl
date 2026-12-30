<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 mixed-precision references, set 6 (`deqp_mixprec6_*`)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-mixprec6`. Test: `tests/mali_deqp_d/mali_deqp_mixprec6.rs`.

## Method

* **Measure.** `tools/mali/deqp-host-measure.sh` HOST-ONLY at 6bcdc3544
  (the Mali pair with `osal-linux gpu-mali shaderc-online no-shader-table
  report-es2`), the slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`,
  VK-GL-CTS 93bca01 prepared by the script in `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`:
  5,838 cases began, 2,600 with a host refusal, 59 process exits (exit=1).
  **44 cases** are first-refused by "a fragment shader that mixes highp and
  mediump or lowp float values (Mesa's fp32 and fp16) is not lowered yet"
  (MIX). The item's estimate of about 54 came from an
  earlier interim measure at another tip. The difference was not analysed.
* **Coverage.** Each case's fragment shader (`programs/<id>.frag` of the
  run) was compared byte for byte with every `tools/mali/testdata/*.frag`.
  A case with no identical shader was diffed against the nearest
  reference of the same operation. A width sibling (the same per-lane
  operation on another vector width) or a loop-form sibling (the same
  highp-counter loop body) counts as covered. A shape whose NIR differs
  (a scalar where the reference has a vector dot, a per-lane weight, a
  larger constant matrix product) counts as new.
* **References.** The eight new shapes are the verbatim programs of the run,
  drawn with `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1 drm-shim
  in `$CONNECTED_DEPS_DIR/mesa-shim`, rebuilt here; it reproduced
  `deqp_mixprec5_lt_vec3.expect.json` byte for byte apart from the trace
  name). Their `.nir.sha` files come from `tools/mali/nir_refs.sh`.

## Shape table (the new references)

| reference | case (`dEQP-GLES2.functional.shaders.*`) | also stands for | tip refusal |
|---|---|---|---|
| `mat3_mat3` | `matrix.mul.const_highp_mat3_mat3_fragment`: two `const highp mat3` multiplied, column sum into `gl_FragColor` | `matrix.mul.const_highp_mat4_mat4_fragment` | byte-equal |
| `mat4_vec4` | `matrix.mul.const_highp_mat4_vec4_fragment`: `const highp mat4 * v_coords` | | byte-equal |
| `mix_float` | `operator.common_functions.mix.highp_float_fragment`: `mix` of three highp lanes into `color.x` | | byte-equal |
| `mix_vec2` | `operator.common_functions.mix.highp_vec2_fragment`: `mix(vec2, vec2, vec2)` (per-lane weight) into `color.yz` | | MIX |
| `reflect_float` | `operator.geometric.reflect.highp_float_fragment`: scalar `reflect` into `color.x` | `reflect.highp_vec2_fragment` (width sibling) | byte-equal |
| `rnd_cond84` | `random.conditionals.fragment.84` | | MIX |
| `rnd_tex116` | `random.texture.fragment.116` (`texture2DProj`) | | MIX |
| `rnd_tex137` | `random.texture.fragment.137` | | MIX |

All eight refused MIX at 6bcdc3544. Four are now byte-equal (see
[Lowering](#lowering)); `refusals_pinned` holds the text of the other four.
`reflect_float` is not covered by `deqp_arith_op_geometric_reflect_fs_highp`
(vec3): that reference now stops at "a fragment shader operand of a form or
in a place no reference draws", and the scalar reflect has no dot product.
The three random shaders hold no `highp` text. MIX comes from the
mediump/int mix the front end builds for them, as with `deqp_mixres_rnd_cond1`.

## Lowering

`mat3_mat3` was lowered before this item, by `highp_tree32`'s `ffma` and
`fdot` arms with `tree_width`. Item `lower-mixprec6` lands
proto-mixprec6's other rules in `src/shaderc/online/mali/nir_fs.rs`. Its
own `ffma` arm and its `ir_lane_exists` were dropped because main's
`tree_width` already covers them.

* **`mat4_vec4`.** `const_col_chain` and `Fs::const_col_product` handle a
  `const highp` matrix times a vector that is not constant. Each lane is
  the sum of the column's constant lane times the vector's lane, reduced
  by `MatSum`'s rules (a term times 0.0 is dropped; a term times 1.0 is the
  lane itself). The terms are built in Mesa's order, with the late
  `FMA.f32` fusion. The chain must visit the columns in the order 1, 0, 2,
  3, which is the only order the reference shows.
* **`mix_float`.** `mix_ffma` lets the front end's `ffma(t, b + -a, a)`
  into the highp-varying arm of `walk_nodes`, as an fp32 `ffma`. This
  holds for one lane only. A vector `mix` reads two lanes of each varying,
  and Mesa packs those into fewer slots: `mix_vec2` and
  `deqp_varyres_st_mix_vec2` stay refused.
* **`reflect_float`.** `float_reflect` and `reflect_inner` handle the front
  end's scalar `ffma(N * I * -2.0, N, I)`. `Fs::alu32` builds it in the
  order Mesa's `do_rebalance_tree` leaves: `t = N + N`, `p = I * N`, then
  `ffma(-t, p, I)`. The two inner products emit nothing of their own.

Still refused (MIX): `mix_vec2` (the vertex shader's varying packing),
`rnd_cond84`, `rnd_tex116` and `rnd_tex137`. proto-mixprec6 also had a rule
for `rnd_tex116`, which widens a lone fp16 uniform lane in an fp32 product
or sum. It was left out because it matches no reference byte for byte.
`rnd_tex116` then stops at the `texture2DProj` refusal instead, and the
same rule moves the refusals of `deqp_mixres_rnd_cond1` and
`deqp_precmix_rnd_cond97`, which belong to other prefixes.

## Every measured case and its reference

Identical fragment shader (24):

| case (`shaders.*`) | covering reference |
|---|---|
| `functions.qualifiers.in_highp_float_fragment` | `deqp_mixcol_hp_param` |
| `loops.do_while_dynamic_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_do_dyn_basic_highp_float` |
| `loops.do_while_uniform_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_do_uni_basic_highp_float`, `deqp_mixres_hp_loop_do_while_uniform` |
| `loops.for_uniform_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_for_uni_basic_highp_float`, `deqp_mixres_hp_loop_for_uniform` |
| `loops.while_dynamic_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_wh_dyn_basic_highp_float`, `deqp_mixres_hp_loop_while_dynamic` |
| `matrix.mul.const_highp_mat2_mat2_fragment` | `deqp_mixres_hp_mat2_mul` |
| `operator.angle_and_trigonometry.cos.highp_float_fragment` | `deqp_arith_op_angle_cos_fs_highp`, `deqp_mixres_hp_cos` |
| `operator.angle_and_trigonometry.cos.highp_vec3_fragment` | `deqp_highpfs_hp_cos_vec3` |
| `operator.angle_and_trigonometry.sin.highp_float_fragment` | `deqp_arith_op_angle_sin_fs_highp`, `deqp_mixres_hp_sin` |
| `operator.angle_and_trigonometry.sin.highp_vec2_fragment` | `deqp_highpfs_hp_sin_vec2` |
| `operator.angle_and_trigonometry.sin.highp_vec3_fragment` | `deqp_highpfs_hp_sin_vec3` |
| `operator.angle_and_trigonometry.sin.highp_vec4_fragment` | `deqp_highpfs_hp_sin_vec4` |
| `operator.angle_and_trigonometry.tan.highp_float_fragment` | `deqp_arith_op_angle_tan_fs_highp`, `deqp_mixres_hp_tan` |
| `operator.common_functions.mix.highp_vec2_float_fragment` | `deqp_varyres_st_mix_vec2` |
| `operator.common_functions.mod.highp_float_fragment` | `deqp_arith_op_common_mod_fs_highp` (`lower-fraglane` lowers it) |
| `operator.exponential.log.highp_float_fragment` | `deqp_arith_op_exponential_log_fs_highp`, `deqp_mixres_hp_log` |
| `operator.exponential.log.highp_vec3_fragment` | `deqp_highpfs_hp_log_vec3` |
| `operator.exponential.log2.highp_float_fragment` | `deqp_arith_op_exponential_log2_fs_highp`, `deqp_mixres_hp_log2` |
| `operator.exponential.log2.highp_vec3_fragment` | `deqp_highpfs_hp_log2_vec3` |
| `operator.exponential.pow.highp_float_fragment` | `deqp_arith_op_exponential_pow_fs_highp`, `deqp_mixres_hp_pow` |
| `random.conditionals.combined.1` | `deqp_mixres_rnd_cond1` |
| `random.conditionals.fragment.1` | `deqp_mixres_rnd_cond1` |
| `random.texture.fragment.145` | `deqp_t3gap_mixprec2_rnd_tex145` |
| `struct.local.nested_struct_array_fragment` | `deqp_mixcol_int_uniform_struct`, `deqp_mixprec2_struct_nested` |

Width or loop-form sibling (11):

| case (`shaders.*`) | covering reference |
|---|---|
| `loops.for_dynamic_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_do_dyn_basic_highp_float` (the same body as a `do`), `deqp_loops2_fs_for_uni_basic_highp_float` |
| `loops.while_uniform_iterations.basic_highp_float_fragment` | `deqp_loops2_fs_wh_dyn_basic_highp_float` (without `* v_one`) |
| `operator.angle_and_trigonometry.cos.highp_vec2_fragment` | `deqp_highpfs_hp_cos_vec3` |
| `operator.angle_and_trigonometry.cos.highp_vec4_fragment` | `deqp_highpfs_hp_cos_vec3` |
| `operator.exponential.log.highp_vec2_fragment` | `deqp_highpfs_hp_log_vec3` |
| `operator.exponential.log.highp_vec4_fragment` | `deqp_highpfs_hp_log_vec3` |
| `operator.exponential.log2.highp_vec2_fragment` | `deqp_highpfs_hp_log2_vec3` |
| `operator.exponential.log2.highp_vec4_fragment` | `deqp_highpfs_hp_log2_vec3` |
| `operator.exponential.pow.highp_vec2_fragment` | `deqp_arith_op_exponential_pow_fs_highp` |
| `matrix.mul.const_highp_mat4_mat4_fragment` | `deqp_mixprec6_mat3_mat3` (new) |
| `operator.geometric.reflect.highp_vec2_fragment` | `deqp_mixprec6_reflect_float` (new) |

New reference (8): the shape table above.

Left without a reference (cap of eight reached): `random.conditionals.fragment.97`.

Every covering reference above refuses MIX at 6bcdc3544, except
`deqp_arith_op_geometric_reflect_fs_highp` (operand-form text, see above).
Nothing ran on the board.
