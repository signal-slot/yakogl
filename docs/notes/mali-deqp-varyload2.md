<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->

# dEQP-GLES2 fragment varying-load references, set 2 (`deqp_varyload2_*`)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `d819732ed`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-varyload2` (stage 5, issue #20, NanoPC-T6 Mali-G610).
Test: `tests/mali_deqp_e/mali_deqp_varyload2.rs`. It adds two references and changes no
code. Everything here is HOST-ONLY: nothing ran on the board.

## Method

* **Measure.** `tools/mali/deqp-host-measure.sh` at the tip 37c926741
  (library features `osal-linux gpu-mali shaderc-online no-shader-table
  report-es2`), slices `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055`,
  VK-GL-CTS 93bca01 prepared by the script in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`. 5,838 cases began; 3,154 have a host
  refusal; **53** are first-refused with "a fragment varying load or
  conversion of a form no reference draws" (LOAD). measure-402-mid5 counted
  47 at 758a4bb0a; the six more are operator cases whose earlier refusal was
  lowered since then and that now meet LOAD.
* **Coverage.** Each case's fragment shader (`programs/<id>.frag`) was
  compared byte for byte with every `tools/mali/testdata/*.frag`.
* **lower-mixprec5.** The same 53 cases were measured again on
  `lower-mixprec5` (d819732ed, in review, not merged) in a scratch worktree:
  38 compile there, 8 meet other texts, and 7 still meet LOAD (the random
  cases below). Six more references were drawn for the uncovered operator
  shapes (`{mul,sub}.highp_{vec2_float,float_vec2}`,
  `{max,min}.highp_vec2_float`). All six are refused with LOAD at the tip and
  byte-equal on d819732ed. They were dropped: lowering them is
  `lower-mixprec5`'s work (the non-goal "shapes deqp_mixprec5 covers"), and a
  refused pin here would go stale the moment it lands.
* **References.** The verbatim shader pairs of the measure, drawn with
  `tools/mali/deqp_ref.sh --instrument shim` (Mesa 26.2.1 drm-shim in
  `$CONNECTED_DEPS_DIR/mesa-shim`, GPU g610, `--uniform-values`).

## Shape table (HOST-ONLY, 53 LOAD cases at 37c926741)

| shape | cases | `dEQP-GLES2.functional.shaders.*` | covered by |
|---|---:|---|---|
| `rnd46` | 4 | `random.{conditionals,scalar_conversion,swizzle,texture}.fragment.46` | **`deqp_varyload2_rnd46`** (new) |
| `rnd46_comb` | 1 | `random.scalar_conversion.combined.46` | **`deqp_varyload2_rnd46_comb`** (new) |
| rnd_other | 2 | `random.comparison_ops.fragment.46`, `random.swizzle.fragment.41` | identical text: `deqp_misc2_algebraic_random46`, `deqp_varyload_swz41` |
| op_vec_scalar | 38 | `operator.binary_operator.{add,sub,mul,div}{,_assign_effect,_assign_result}.highp_{float_vec2,float_vec3,vec2_float,vec3_float}` (32), `operator.common_functions.{clamp,max,min}.highp_{vec2,vec3}_float` (6) | identical text for 8 (`deqp_varyres_st_{float_vec2,vec2_float,vec3_float,clamp_vec2,clamp_vec3}`, `deqp_mixprec3_hp_vec3_sum`, `deqp_mixprec5_{div_vec2_float,mulasg_vec3_float}`); siblings of `deqp_mixprec5_*`; all 38 compile on lower-mixprec5 |
| mix_vec_float | 2 | `operator.common_functions.mix.highp_{vec2,vec3}_float` | identical text: `deqp_varyres_st_mix_vec{2,3}` |
| fn_lane | 6 | `operator.common_functions.{mod,smoothstep}.highp_*`, `operator.geometric.refract.highp_{vec2,vec3}_float` | `deqp_mixprec5_{mod_vec2_float,refract_vec2}`, `deqp_highpfs_hp_{mod_vec3_float,smoothstep_float_float_vec3}`, `deqp_varyres_st_smooth_vec2` |

4 + 1 + 2 + 38 + 2 + 6 = 53.

The five `random.*.46` cases are different random programs whose last
statement is the same `gl_FragColor = vec4(0, c * b, a, 0);`, with `a` and `b`
mediump float varyings. Mesa folds the rest away. The drm-shim fragment bytes
of `random.scalar_conversion.fragment.46`, `random.swizzle.fragment.46` and
`random.texture.fragment.46` (the last two have the same program text) equal
`deqp_varyload2_rnd46`'s, which is drawn from `random.conditionals.fragment.46`.
They were compared in a scratch directory and are not kept.

* **`rnd46`.** Mesa loads `a` and `b` as one `LD_VAR_BUF_IMM.f32.v2` pair and
  converts the pair with one `V2F32_TO_V2F16`. `FMA.v2f16` scales `b` by `c`
  (-0.25), and `MKVEC.v2i16` plus `U16_TO_U32` place the halves into lanes
  y and z.
* **`rnd46_comb`.** The vertex shader writes `a = 1.0 + float(false)`, a
  constant. Mesa's link folds it into a FAU word (`00003c00`, fp16 1.0, read
  as `u2.w0`) and loads `b` alone: `LD_VAR_BUF_IMM.f32`, converted to a half
  by `FADD.f32 r0.h0, r0, -0`.

Both are refused at the tip with LOAD, and so is everything on d819732ed:
`refusals_pinned` holds the text.

## Reproducing

```sh
tools/mali/deqp-host-measure.sh --slice tools/cts/log/2026-11-24-t6-gles2-S1-8ff01055 ... --slice ...-S4-8ff01055
tools/mali/deqp_ref.sh <program>.vert <program>.frag tools/mali/testdata/deqp_varyload2_<shape> --instrument shim
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e -- mali_deqp_varyload2::
```

The lowering that makes one byte-equal removes its `ignore` and moves it from
`REFUSED` to `MATCHED` in the same commit.
