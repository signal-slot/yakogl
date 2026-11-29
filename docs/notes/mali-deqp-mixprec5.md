<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 mixed-precision and varying-load references, set 5 (`deqp_mixprec5_*`)

Plan #402 item `ref-mixprec5`. Test: `tests/mali_deqp_mixprec5.rs`.

The two refusals are "a fragment shader that mixes highp and mediump or lowp
float values" (MIX, 168 Fail on the board at 8ff01055) and "a fragment varying
load or conversion of a form no reference draws" (LOAD, 50 Fail).

## Method

* **Measure.** `tools/mali/deqp-host-measure.sh` HOST-ONLY at the tip
  6e99eef1e. The library has the features `osal-linux gpu-mali
  shaderc-online no-shader-table report-es2` (the C build's stand-in for
  `host-test`). It ran the slices
  `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` with VK-GL-CTS 93bca01,
  fetched shallow and sparse by the script into the dependency cache
  (`VK-GL-CTS-host`). Of the 5,838 cases that began, 4,363 had a host
  refusal. The tool names a family from the refusal text, with or without
  the `Valhall: ` prefix. Family `mixprec` at the tip has 187 cases: 84 with
  the MIX text and 103 with the LOAD text. By shape they are
  `fs_varying_other` 101, `fs_highp_declared` 52, `fs_mixed_other` 32 and
  `fs_varying_plain` 2. 100 of them had a mixprec text on the board too. The
  other 87 had another text there (81 Fail, 6 NotSupported). The counts are
  the same as at 7183f6713, where the first draft of this item measured.
* **On `lower-mixprec3`.** That item's branch is
  `connected/01a22467-57da-77ac-ad49-26b504258fc7`, at 9ce264f3. It is
  reachable, based on 7183f6713 (not on the tip), and not merged. The six
  references below were byte-compared on it:
  * `length_vec3` and `distance_vec3` refuse with MIX instead of LOAD.
  * The other four still refuse with LOAD.

  A case measure of the 187-case family on that same commit (first draft of
  this item) found 100 still refusing in `mixprec`, 66 with no host refusal
  and 21 moved to other families. It was not repeated: the branch has not
  moved.
* **Coverage.** The fragment shader of every program of the 187 cases was
  compared byte for byte with every `tools/mali/testdata/*.frag`. A case whose
  shader text an existing reference already has is covered and dropped.
  This drops 94 cases (`deqp_varyres_*`, `deqp_varyload_*`, `deqp_mixres_*`,
  `deqp_mixprec{2,3,4}_*`, `deqp_mixcol_*`, `deqp_highpfs_*` and others). The
  first draft's `lt_vec3` (`float_compare.lessThan.highp_vec3`) is
  byte-identical to `deqp_mixres_hp_lt_vec3` (both stages and the
  expect.json apart from `trace`), which f15d5369c added since. It is not in
  this set.
* **References.** The sources are the verbatim programs of the measure
  (`programs/<id>.vert|.frag`). They were drawn with
  `tools/mali/deqp_ref.sh --instrument shim`, which uses the Mesa 26.2.1
  drm-shim in the dependency cache (`mesa-shim`). As a check, the shim redrew
  `mulasg_vec3_float` and gave the committed bytes of all three files.

## Shape table

| reference | stands for | refusal at 6e99eef1e | on lower-mixprec3 9ce264f3 |
|---|---|---|---|
| `mulasg_vec3_float` | `binary_operator.mul_assign_result.highp_vec3_float_fragment`; the sibling `{add,sub,div,mul}_assign_{effect,result}.highp_{vec2,vec3}_float` | LOAD | LOAD |
| `div_vec2_float` | `binary_operator.div.highp_vec2_float_fragment`; also `div.highp_vec3_float`, `div.highp_float_{vec2,vec3}` | LOAD | LOAD |
| `refract_vec2` | `geometric.refract.highp_vec2_float_fragment`; also `highp_vec3_float` | LOAD | LOAD |
| `length_vec3` | `geometric.length.highp_vec3_fragment`; also `highp_vec4` | LOAD | MIX |
| `distance_vec3` | `geometric.distance.highp_vec3_fragment`; also `highp_{vec2,vec4}` | LOAD | MIX |
| `mod_vec2_float` | `common_functions.mod.highp_vec2_float_fragment` (`highp_vec3_float` is covered by `deqp_highpfs_hp_mod_vec3_float`) | LOAD | LOAD |

All six are refused at the tip, and `refusals_pinned` holds their texts.
Whichever of `lower-mixprec3` and this item lands second must update
`tests/mali_deqp_mixprec5.rs` in the same commit: it repins `length_vec3` and
`distance_vec3` to MIX, or moves them to `MATCHED`.

## Uncovered shapes left without a reference (the cap of six is reached)

Of the 187 cases, 62 non-random cases and 25 `shaders.random.*` cases have
no reference with an identical text. Most are siblings of the six shapes
above, or of the highp compares that `deqp_mixres_*` and `deqp_mixprec4_*`
draw:

* `binary_operator.{add,sub,mul,div}` and their `_assign_` forms with highp
  vec and float operands that are not drawn above.
* highp compares: `float_compare.{lessThan,lessThanEqual,greaterThan,greaterThanEqual}.highp_*`
  and `binary_operator.{equal,less,less_or_equal,greater,greater_or_equal}.highp_*`.
* `common_functions.{max,min,step}.highp_*`, `geometric.distance.highp_{vec2,vec4}`
  and `geometric.length.highp_*`.
* `loops.while_uniform_iterations.basic_highp_float_fragment`,
  `fragment_ops.interaction.basic_shader.64` and the 25 random cases.

Only identical-text coverage was checked. Some of these shapes may already be
drawn by a reference with a different spelling.
