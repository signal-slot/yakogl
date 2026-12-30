<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 mixed-precision references, `deqp_precmix_*`

Plan #402 item `ref-precmix`. Test: `tests/mali_deqp_d/mali_deqp_precmix.rs`.

## Method (HOST-ONLY)

`tools/mali/deqp-host-measure.sh --cases <list>` at 7a91313bb over the slices
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` (VK-GL-CTS 93bca01). The
list is the 218 cases whose board refusal text in `refusals.tsv` is the
mixed-precision text or the "fragment varying load or conversion" text.
Result: 218 began, 84 still refuse on the host, 207 do not reproduce the
board's first refusal. Nothing ran on the board.

| host first refusal | cases | owner |
|---|---:|---|
| MIX (mixed highp/mediump) | 13 | this item |
| gl_FragColor lane (FRAGCOLOR_LANE) | 33 | #367 / `lower-fraglane` |
| operand form (ARITH) | 20 | #367 |
| texture vertex / coordinate | 10 + 4 | #367 |
| int uniform in FS (unitype) | 2 | `deqp_unitype*`, `deqp_fsint*` |
| constant fold, link | 1 + 1 | other |

No case is first-refused by the varying-load text on the host any more.

## Coverage of the 13 MIX cases (fragment shader byte-equal, `cmp`)

| case (`shaders.*`) | reference |
|---|---|
| `functions.qualifiers.in_highp_float_fragment` | `deqp_mixcol_hp_param` |
| `matrix.mul.const_highp_mat2_mat2_fragment` | `deqp_mixres_hp_mat2_mul` |
| `matrix.mul.const_highp_mat4_vec4_fragment` | `deqp_mixprec6_mat4_vec4` |
| `operator.common_functions.mix.highp_float_fragment` | `deqp_mixprec6_mix_float` |
| `operator.geometric.reflect.highp_float_fragment` | `deqp_mixprec6_reflect_float` |
| `random.conditionals.combined.1`, `.fragment.1` | `deqp_mixres_rnd_cond1` |
| `random.conditionals.fragment.84` | `deqp_mixprec6_rnd_cond84` |
| `random.texture.fragment.116` | `deqp_mixprec6_rnd_tex116` |
| `random.texture.fragment.137` | `deqp_mixprec6_rnd_tex137` |
| `random.texture.fragment.145` | `deqp_t3gap_mixprec2_rnd_tex145` |
| `struct.local.nested_struct_array_fragment` | `deqp_mixcol_int_uniform_struct`, `deqp_mixprec2_struct_nested` |
| `random.conditionals.fragment.97` | **none: `deqp_precmix_rnd_cond97` (new)** |

## Shape table (the new references)

| reference | case | shape | tip refusal |
|---|---|---|---|
| `rnd_cond97` | `random.conditionals.fragment.97` | no highp text; mediump varyings and int uniforms under if/else, swizzled constructors | MIX |

One shape only: `mixprec6` left this case out at its cap of eight. The
reference is drawn with `tools/mali/deqp_ref.sh --instrument shim`; its
`.nir.sha` is from `tools/mali/nir_refs.sh`. The test is `#[ignore]`d with the
refusal pinned in `refusals_pinned`.
