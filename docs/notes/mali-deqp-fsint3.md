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
by `tests/mali_deqp_c/mali_deqp_fsint3.rs`. Sources: VK-GL-CTS `93bca01`, verbatim from the
host run's `.qpa`.

| Ref (`deqp_fsint3_*`) | dEQP case (`dEQP-GLES2.functional.`) | Shape | fs words | Verdict at the tip |
|---|---|---|--:|---|
| `basic91` | `fragment_ops.interaction.basic_shader.91` | random-style: int/bool varyings compared as `vec4(..)==vec4(..)` and `ivec2(b,b)==ivec2(true,c)`, `if`/`else` on `gl_FragColor` | 33 | refused: an integer or boolean value |
| `seqcond` | `shaders.conditionals.if.sequence_condition_fragment` | `if (false, in0 >= 1.0)` comma condition, comma statement body, two `isOk` bools | 22 | byte-equal (lower-fsint3) |
| `seqstmt` | `shaders.conditionals.if.sequence_statements_fragment` | `if (in0 >= 1.0) out0 = 1.0, out1 = 0.0;` comma statement body, two `isOk` bools | 22 | byte-equal (lower-fsint3) |
| `vc_bfib_bvec4` | `shaders.conversions.vector_combine.bool_float_int_bool_to_bvec4_fragment` | `bvec4(bool, float, int(v*1.0025), bool)` compared with `uniform bvec4` | 24 | byte-equal (lower-fsint-next) |
| `vc_bfiv2_bvec4` | `shaders.conversions.vector_combine.bool_float_ivec2_to_bvec4_fragment` | `bvec4(bool, float, ivec2(v*1.0025))` compared with `uniform bvec4` | 26 | byte-equal (lower-fsint-next) |
| `fn_arr_local_bool` | `shaders.functions.array_arguments.local_in_bool_fragment` | local `bool arr[4]` of `!bvec4` lanes passed to a function, then `bvec4(arr[..])` compared with `uniform bvec4` | 24 | byte-equal (lower-fsint-next) |
| `rnd_cond24` | `shaders.random.conditionals.fragment.24` | random conditionals; the `combined.24` fragment source is byte-equal | 26 | refused: an integer or boolean value |
| `rnd_cond76` | `shaders.random.conditionals.fragment.76` | random conditionals; the `combined.76` fragment source is byte-equal | 7 | byte-equal (lower-fsint3) |

Already covered (byte-equal fragment source): `conditionals.if.complex_condition_fragment`
(`deqp_intval3_cond_complex_fs`), `conditionals.if.compound_statement_fragment`
(`deqp_intval3_cond_compound_fs`), `conversions.vector_combine.bool_float_int_to_bvec3_fragment`
(`deqp_fsint_conv_bool_float_int_to_bvec3`), `...int_bool_to_bvec2_fragment`
(`deqp_fsintres_vcomb_int_bool_bvec2`), `functions.array_arguments.global_in_bool_fragment`
(`deqp_fsintres_fn_arr_bool`), `random.scalar_conversion.{fragment,combined}.58`
(`deqp_intrnd_int_uniform_lanes_fs`); `random.conditionals.combined.{24,76}`
share the fragment source of `fragment.{24,76}`.

Matched: six of eight, in two lowerings of plan #402.

- **lower-fsint3** (`e482e21d2`, proto-fsint-next's `393c812f`): `seqcond`,
  `seqstmt` and `rnd_cond76`. A store after every load of its local is no
  store (`nir_fs.rs` `late_stores`), a value read only past its last use is
  dead (`live_values`), and a one-armed `if` of fp16 masks selects its
  outputs (`walk_if16`'s select arm). The same commit made
  `deqp_intval3_cond_compound_fs` and `deqp_newtext_{lanecycle_tex83,
  link_cmp17,link_conv17,link_swz17}` byte-equal, and moved
  `deqp_intval3_cond_complex_fs` from the refusal to "differs".
- **lower-fsint-next** (proto-fsint3b): `vc_bfib_bvec4`, `vc_bfiv2_bvec4` and
  `fn_arr_local_bool`. Two scalar varyings that the link packs into one slot
  are converted as one `V2F32_TO_V2F16` pair (`convert_inputs16`). Their fp16
  compares are paired after the link's `nir_opt_move` run, lanes swapped
  (`.h10`) where their users come in that order (`beside16`). An `fneu` that
  Mesa keeps with its `inot` is a 16-bit `inot` node, placed at its reader
  (`sink_kept_inots`) and drawn as `LSHIFT_OR.v2i16 #0, a.not, #0`, a
  swapped pair moved first with `IADD.v2u16 .h10` (`emit.rs`). `mask_op`
  takes a 16-bit mask with a 32-bit bool compare as a 16-bit `iand`. The
  compile's late compare move (`nir::move_compares_late`) leaves in place a
  32-bit compare that a 16-bit mask operation reads second. The same commit
  made `deqp_fsint_conv_bool_float_int_to_bvec3`,
  `deqp_fsintres_{fn_arr_bool,vcomb_int_bool_bvec2}`,
  `deqp_audit_d1_conv_bool_bool_to_ivec2_fs` and
  `deqp_boolpix_bw_conv_bool_bool_to_bvec2_fs` byte-equal.

Still refused: `basic91` and `rnd_cond24`, with "an integer or boolean value".
They need an fp32-select colour route for 32-bit masks in a mediump shader,
plus, for `basic91`, the constant-false-lane fold of `all(a == b)`. Each is
`#[ignore]`d, and `refusals_pinned` holds its refusal text. A lowering that
takes a reference moves it to `MATCHED` with a plain test in the same commit.

```sh
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c -- mali_deqp_fsint3::
```
