<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the eight `deqp_fsint3_*` references (fragment-shader integer/boolean values)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

**HOST-ONLY.** Plan #402 item `ref-fsint-next`. References and a test, no
compiler change. Measured with `tools/mali/deqp-host-measure.sh` at `8ebe4fc8e`
over the slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`: 17 cases
first refuse in the fragment shader with "an integer or boolean value" (board
verdict at `8ff01055`: Fail). Nine have a fragment source byte-equal to an
earlier reference; the other eight are drawn with `tools/mali/deqp_ref.sh
--instrument shim` (Mesa 26.2.1 G610 drm-shim, `--uniform-values`) and pinned
by `tests/mali_deqp_fsint3.rs`. Sources: VK-GL-CTS `93bca01`, verbatim from the
host run's `.qpa`.

| Ref (`deqp_fsint3_*`) | dEQP case (`dEQP-GLES2.functional.`) | Shape | fs words | Verdict at the tip |
|---|---|---|--:|---|
| `basic91` | `fragment_ops.interaction.basic_shader.91` | random-style: int/bool varyings compared as `vec4(..)==vec4(..)` and `ivec2(b,b)==ivec2(true,c)`, `if`/`else` on `gl_FragColor` | 33 | refused: an integer or boolean value |
| `seqcond` | `shaders.conditionals.if.sequence_condition_fragment` | `if (false, in0 >= 1.0)` comma condition, comma statement body, two `isOk` bools | 22 | refused: an integer or boolean value |
| `seqstmt` | `shaders.conditionals.if.sequence_statements_fragment` | `if (in0 >= 1.0) out0 = 1.0, out1 = 0.0;` comma statement body, two `isOk` bools | 22 | refused: an integer or boolean value |
| `vc_bfib_bvec4` | `shaders.conversions.vector_combine.bool_float_int_bool_to_bvec4_fragment` | `bvec4(bool, float, int(v*1.0025), bool)` compared with `uniform bvec4` | 24 | refused: an integer or boolean value |
| `vc_bfiv2_bvec4` | `shaders.conversions.vector_combine.bool_float_ivec2_to_bvec4_fragment` | `bvec4(bool, float, ivec2(v*1.0025))` compared with `uniform bvec4` | 26 | refused: an integer or boolean value |
| `fn_arr_local_bool` | `shaders.functions.array_arguments.local_in_bool_fragment` | local `bool arr[4]` of `!bvec4` lanes passed to a function, then `bvec4(arr[..])` compared with `uniform bvec4` | 24 | refused: an integer or boolean value |
| `rnd_cond24` | `shaders.random.conditionals.fragment.24` | random conditionals; the `combined.24` fragment source is byte-equal | 26 | refused: an integer or boolean value |
| `rnd_cond76` | `shaders.random.conditionals.fragment.76` | random conditionals; the `combined.76` fragment source is byte-equal | 7 | refused: an integer or boolean value |

Already covered (byte-equal fragment source): `conditionals.if.complex_condition_fragment`
(`deqp_intval3_cond_complex_fs`), `conditionals.if.compound_statement_fragment`
(`deqp_intval3_cond_compound_fs`), `conversions.vector_combine.bool_float_int_to_bvec3_fragment`
(`deqp_fsint_conv_bool_float_int_to_bvec3`), `...int_bool_to_bvec2_fragment`
(`deqp_fsintres_vcomb_int_bool_bvec2`), `functions.array_arguments.global_in_bool_fragment`
(`deqp_fsintres_fn_arr_bool`), `random.scalar_conversion.{fragment,combined}.58`
(`deqp_intrnd_int_uniform_lanes_fs`); `random.conditionals.combined.{24,76}`
share the fragment source of `fragment.{24,76}`.

Matched: none. All eight byte-compares are `#[ignore]`d; `refusals_pinned`
holds the refusal text and passes. A lowering that takes a reference moves it
to a plain test and drops its `#[ignore]` and pin in the same commit.

```sh
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsint3
```
