<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 mixed-precision and varying-load references, set 5 (`deqp_mixprec5_*`)

Plan #402 item `ref-mixprec5`. Test: `tests/mali_deqp_mixprec5.rs`.

The two refusals are "a fragment shader that mixes highp and mediump or lowp
float values" (MIX, 168 Fail on the board at 8ff01055) and "a fragment varying
load or conversion of a form no reference draws" (LOAD, 50 Fail).

## Method

* **Measure.** `tools/mali/deqp-host-measure.sh` HOST-ONLY at the tip
  7183f6713. The library has the features `osal-linux gpu-mali
  shaderc-online no-shader-table report-es2` (the C build's stand-in for
  `host-test`). It ran the slices
  `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` with VK-GL-CTS 93bca01,
  fetched shallow and sparse into `$CONNECTED_DEPS_DIR/VK-GL-CTS-host` by the
  script. Of the 5,838 cases that began, 4,401 had a host refusal. The tool
  names a family from the refusal text, with or without the `Valhall: `
  prefix. Family `mixprec` at the tip has 187 cases: 84 with the MIX text and
  103 with the LOAD text. By shape they are `fs_varying_other` 101,
  `fs_highp_declared` 52, `fs_mixed_other` 32 and `fs_varying_plain` 2.
* **On top of `lower-mixprec3`.** That item's branch is
  `connected/01a22467-57da-77ac-ad49-26b504258fc7`, at 9ce264f3. It is
  reachable, rebased onto 7183f6713, and not merged. The same 187 cases were
  measured on it (`--cases`):
  * 100 still refuse in `mixprec` (51 MIX, 49 LOAD).
  * 66 have no host refusal.
  * 21 move to other families: `367:FRAGCOLOR_LANE` 5, `367:ARITH` 4, `unitype` 3,
    `link` 3, `intval` 3, `367:TEX_VERTEX` 2 and `367:TEX_COORD` 1.

  The six new references were also byte-compared on that branch:
  * `lt_vec3` is byte-equal.
  * `length_vec3` refuses with MIX instead of LOAD.
  * The other four still refuse with LOAD.

  The case measure agrees with this for each of the six.
* **Coverage.** The fragment shader of every program of the 187 cases was
  compared byte for byte with every `tools/mali/testdata/*.frag`. A case whose
  shader text an existing reference already has is covered and dropped
  (101 cases, `deqp_varyres_*`, `deqp_varyload_*`, `deqp_mixprec{2,3,4}_*`,
  `deqp_mixcol_*`, `deqp_arith_op_*`, `deqp_highpfs_*`, `deqp_loops2_*` and
  others). The six new shaders have no identical text in any other reference.
* **References.** The sources are the verbatim programs of the measure
  (`programs/<id>.vert|.frag`, identical at 7183f6713). They were drawn with
  `tools/mali/deqp_ref.sh --instrument shim`, which uses the Mesa 26.2.1
  drm-shim in `$CONNECTED_DEPS_DIR/mesa-shim`. The compiler source under
  `src/` has changed since the references were drawn (at 14e7a7421). The six
  programs are the same, and so is Mesa's output: the reference is Mesa's, not
  ours.

## Shape table

| reference | stands for | board cases of its kind | refusal at 7183f6713 | on lower-mixprec3 9ce264f3 |
|---|---|---|---|---|
| `mulasg_vec3_float` | `binary_operator.mul_assign_result.highp_vec3_float_fragment`; the sibling `{add,sub,div,mul}_assign_{effect,result}.highp_{vec2,vec3}_float` | 16 | LOAD | LOAD |
| `div_vec2_float` | `binary_operator.div.highp_vec2_float_fragment`; also `div.highp_vec3_float`, `div.highp_float_{vec2,vec3}` | 4 | LOAD | LOAD |
| `refract_vec2` | `geometric.refract.highp_vec2_float_fragment`; also `highp_vec3_float` | 2 | LOAD | LOAD |
| `length_vec3` | `geometric.length.highp_vec3_fragment`; also `highp_vec4` | 2 | LOAD | MIX |
| `mod_vec2_float` | `common_functions.mod.highp_vec2_float_fragment` (`highp_vec3_float` is covered by `deqp_highpfs_hp_mod_vec3_float`) | 1 | LOAD | LOAD |
| `lt_vec3` | `float_compare.lessThan.highp_vec3_fragment`; the other float_compare operators on highp vec2/vec3/vec4 | 5 | MIX | byte-equal |

All six are refused at the tip, and `refusals_pinned` holds their texts.
Whichever of `lower-mixprec3` and this item lands second must update
`tests/mali_deqp_mixprec5.rs` in the same commit. It moves `lt_vec3` to
`MATCHED` and removes its `#[ignore]`, and it repins `length_vec3` to `MIX`.
Without that, `refusals_pinned` fails on that branch.

## Uncovered shapes left without a reference (the cap of six is reached)

Among the 187 cases, 75 non-random cases and 27 `shaders.random.*` cases
have no reference with an identical text. Grouped by shape:

* `binary_operator.{add,sub,mul,div}` with highp vec and float operands that
  the shapes above do not stand for: `mul`/`sub` `highp_{vec2,vec3}_float`
  and `highp_float_{vec2,vec3}`.
* highp compares into a lane: `binary_operator.{equal,greater,greater_or_equal,less,less_or_equal}.highp_float`
  and `binary_operator.equal.highp_{vec2,vec3,vec4}`.
* `common_functions.{max,min}.highp_{vec2,vec3}_float`, `mix.highp_float`,
  `step.highp_float{,_vec2,_vec3}` and `fract.highp_vec3`.
* `exponential.sqrt.highp_{float,vec4}`, `geometric.distance.highp_{float,vec2,vec3,vec4}`,
  `geometric.length.highp_{float,vec4}`, `geometric.reflect.highp_float` and
  `geometric.refract.highp_vec3_float`.
* `matrix.mul.const_highp_mat2_mat2` and `matrix.mul.const_highp_mat4_vec4`.
* `operator.sequence.no_side_effects.highp_vec4{,_ivec4_bvec4}` and
  `functions.qualifiers.inout_highp_float`.
* `indexing.varying_array.vec2_static_write_static_loop_read`.
* `loops.{for_dynamic,while_uniform}_iterations.basic_highp_float_fragment`
  (NotSupported on the board).
* `fragment_ops.interaction.basic_shader.{1,64}` and the 27 random cases.

Only identical-text coverage was checked. Some of these shapes may already be
drawn by a reference with a different spelling, and the shapes in the table
above stand for several siblings each. The unary
`post_{in,de}crement_result.{mediump,lowp}_vec3` cases refuse at the tip
although `deqp_mixprec3_{mp,lp}_vec3_scale` and
`deqp_varyres_mp_vec3_postinc` exist for their kind. `lower-mixprec3` is
their lowering.
