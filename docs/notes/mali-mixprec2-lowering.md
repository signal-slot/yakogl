<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): what is left of the mixed-precision refusal, and how to lower it (HOST-ONLY design)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `224cc3f7`, `9ce264f3b`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387, item mixprec2-design. This is a design note. Nothing under
`src/` changes. It adds ten Mesa 26.2.1 references
(`tools/mali/testdata/deqp_mixprec2_*`), pinned refused by
`tests/mali_deqp_d/mali_deqp_mixprec2.rs`, and this note.

Read first: `mali-mixcol-lowering.md` (its step 3, "MX3", is the
declared-highp half of this family; its sections 7 and 8 hold the measured
sites at a7260420 and the `ir_live` change), `mali-mixed-precision.md`
("Where Mesa inserts the conversions"), `mali-precision.md` (Mesa's width
rule) and `mali-deqp-mixprec.md`, `mali-deqp-mixprec3.md`,
`mali-deqp-mixprec4.md` (the earlier pins).

## 1. The refusal and its sites at 8133663c

The text is `MaliError::MixedPrecision`
(`src/shaderc/online/mali/mod.rs:440`):

> Valhall: a fragment shader that mixes highp and mediump or lowp float
> values (Mesa's fp32 and fp16) is not lowered yet

The tip is `8133663ca5da6042860053ff2c68484fdcaf7c9a`. All line numbers
below are from it. The refusal has two kinds of site:

* **The flag.** `mod.rs:1748` (`if f.mixed { return Err(MixedPrecision) }`)
  runs after the whole fragment walk. Thirteen places set `Fs::mixed` (or
  `FsPrecision::mixed`, which is copied into it at `nir_fs.rs:4904`).
  The residue reaches these first:
  * `mod.rs:1207`: a `const` or local float declared at the other
    precision;
  * `mod.rs:1232`: a parameter declared at the other precision;
  * `nir_fs.rs:4576` and `:4581` (`fp16_operand`): a highp varying's lane,
    or a value of its fp32 island, read by an fp16 operation;
  * `nir_fs.rs:4981`: `highp_locals_copy` found a highp local that is not a
    `gl_FragCoord` copy;
  * the others, `:3283`, `:3690`, `:5014`, `:6590`, `:6748`, `:6757` and
    `glsl.rs:1622`, are reached first by no residue case. Nor is
    `mod.rs:1665` (a float uniform of a highp shader that is not highp).
* **Walk returns.** `nir_fs.rs:7074` is the "product or sum on an fp32
  value" arm (`ir::Op::Alu(Fmul | Fadd)` with an fp32 operand). It returns
  when an operand is in none of the forms `ok` accepts: an fp32 lane, a
  32-bit select, an fp16 value, a constant, or a raw mediump varying lane.
  The other walk returns are `mod.rs:1595`, `nir_fs.rs:4633`, `:6851`
  and `:13040`. No residue case reaches them.

### How the sites were measured

* **Case list.** The Verdin iMX95 console logs of the whole-tree run
  (`tools/cts/log/2026-11-2{4,5}-imx95-gles2-*-e63ab28e/console/*.log`,
  Mali-G310) hold the text on **175** lines. For **157** cases it is the
  first refusal, and all 157 are in `tools/cts/gles2-mustpass.txt`. This is
  the "175 G310 lines" of the plan. (The plan names the run "main
  a3d8d2de". The images of these logs say `e63ab28e`.)
* **Host measure.** `tools/mali/deqp-host-measure.sh --cases <the 157>` was
  run at 8133663c (HOST-ONLY). It used deqp-gles2 from
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host` (`tools/cts/deps-env.sh --build
  HOST_DEQP_CTS`). All 157 cases began. Of their first refusals:

| first refusal on the host at 8133663c | cases |
|---|--:|
| **MixedPrecision (this family)** | **65** |
| none (the pair compiles; HOST-ONLY, no pixels judged) | 33 |
| `gl_FragColor` lane (fclane) | 22 |
| arithmetic | 13 |
| texture look-up / texture coordinate | 9 |
| fragment operand form | 4 |
| fragment varying load | 3 |
| integer or boolean value | 3 |
| constant product | 2 |
| `Defect(LaneCycle)`, texture lanes, link offsets | 3 |

  The 92 that moved were lifted after e63ab28e (fclane-lower-1's
  MX1/MX4/A/B/D, the `ir_live` change of mixcol section 8, the vs16
  steps). They are not this family's.
* **Sites.** A scratch worktree of 8133663c in `$TMPDIR` (not this
  branch) printed a marker at every setter and return above. A scratch
  test compiled the 65 pairs through `tests/mali_ref::compile_pair`, the
  sources verbatim from the measure's `.qpa`. The markers were never in
  this branch.
* **The train.** The same 65 pairs compiled at intval-rest's result
  commit `224cc3f7`: all 65 still refuse with this text. The train does not
  reach this family, and the pins of `tests/mali_deqp_d/mali_deqp_mixprec2.rs` hold in
  either merge order.

### The 65 cases, by site

| first setter or return | cases | dEQP-GLES2 groups (`functional.shaders.`) |
|---|--:|---|
| return `nir_fs.rs:7074`; the operand is a **mediump float uniform** (`Kind::Uniform`, 16 bits) | 26 | `random.texture.fragment` (8), `random.scalar_conversion.{fragment,combined}` (5), `random.trigonometric.fragment` (4), `random.conditionals.{fragment,combined}` (4), `random.swizzle.fragment` (2), `random.comparison_ops.fragment` (1), `random.exponential.fragment` (1), `struct.local.nested_struct_array_fragment` (1) |
| return `:7074`; the operand is a 32-bit `Fneg` or `F2f32` | 3 | `random.texture.fragment.{140,145,5}` |
| return `:7074`; the operand is a highp varying lane (`Input`, 32 bits, other-precision bit set) | 1 | `operator.sequence.side_effects.highp_float_int_fragment` |
| flag; setter `nir_fs.rs:4576` (`fp16_operand`, highp varying lane) | 21 | `operator.binary_operator.{equal,greater,greater_or_equal,less,less_or_equal}.highp_*` (7), `operator.float_compare.*.highp_vec{2,4}` (10), `operator.exponential.sqrt.highp_{float,vec3,vec4}` (3), `operator.common_functions.fract.highp_float` (1) |
| flag; setter `mod.rs:1207` (a `const highp mat`) | 7 | `matrix.{add,sub}.const_highp_mat{2,3,4}_mat{2,3,4}`, `matrix.mul.const_highp_mat2_mat2` |
| flag; setter `mod.rs:1232` (a highp parameter) | 3 | `functions.qualifiers.{in,inout,out}_highp_float_fragment` |
| flag; setter `nir_fs.rs:4981` (`highp_locals_copy`) | 2 | `operator.sequence.no_side_effects.highp_{float_int,vec4_ivec4_bvec4}` |
| flag; setter `nir_fs.rs:4581` (`hp32_float`) | 2 | `operator.geometric.length.highp_{float,vec2}` |

The 30 `:7074` returns (rows 1 to 3) are 28 `random.*` cases, the
struct case and `seq_side`. Every case is must-pass. All are fragment
cases (the text is fragment-only).

## 2. The residue against the existing pins

These already pin some of the 65 shapes. They belong to other items and
are not edited here:

| pinned by | shape | covers here |
|---|---|---|
| `mali_deqp_mixprec4.rs` | `gt_vec2`, `eq_vec4`, `le_vec2`, `ge_vec4`, `bin_ge_float`, `bin_eq_vec4` | the `float_compare` / `binary_operator` highp compares (the setter-4576 row) |
| `mali_deqp_mixprec3.rs` | `hp_bvec4` (`lessThan` vec4) | same |
| `mali_deqp_mixcol.rs` | `hp_bool` (`equal` vec2), `hp_param` (`in highp float`), `hp_seq` (`no_side_effects.highp_float_int`), `int_uniform_struct` | the setter-1232, -4981 rows; the `F16_TO_F32` uniform widening |

The new references pin the shapes these do not draw:

| reference (`deqp_mixprec2_`) | dEQP case (verbatim from the `.qpa`) | site | Mesa `fs.fragment` words |
|---|---|---|--:|
| `struct_nested` | `struct.local.nested_struct_array_fragment` | `:7074`, mediump uniform | 22 |
| `rnd_sconv36` | `random.scalar_conversion.fragment.36` | `:7074`, mediump uniform, **in an overwritten store** | 9 |
| `rnd_swz4` | `random.swizzle.fragment.4` | `:7074`, mediump uniform, in an overwritten store | 12 |
| `rnd_tex140` | `random.texture.fragment.140` | `:7074`, 32-bit `Fneg`, in an overwritten store | 10 |
| `seq_side` | `operator.sequence.side_effects.highp_float_int_fragment` | `:7074`, highp varying lane | 15 |
| `hp_sqrt_vec3` | `operator.exponential.sqrt.highp_vec3_fragment` | flag, setter `:4576` | 18 |
| `hp_fract` | `operator.common_functions.fract.highp_float_fragment` | flag, setter `:4576` | 12 |
| `hp_length_vec2` | `operator.geometric.length.highp_vec2_fragment` | flag, setter `:4581` | 14 |
| `hp_mat2_add` | `matrix.add.const_highp_mat2_mat2_fragment` | flag, setter `mod.rs:1207` | 7 |
| `hp_out_param` | `functions.qualifiers.out_highp_float_fragment` | flag, setter `mod.rs:1232` | 13 |

All ten were drawn with `tools/mali/deqp_ref.sh --instrument shim` (G610
drm-shim, `--uniform-values`). `tools/mali/g310_check.sh
'deqp_mixprec2_*'` says **10 identical, 0 differ**: G310v2 and G610 give
the same words.

## 3. Where Mesa converts (read from the ten references)

* **A highp value is computed at fp32 and narrowed once, where a mediump
  value reads it.** The highp varying is loaded at fp32
  (`LD_VAR_BUF_IMM.f32 ... src_f32`), and so is every mediump varying.
  The highp operation stays fp32:
  * `hp_fract`: `FROUND.f32.rtn`, then `FADD.f32 r0, r0^, r1^.neg`;
  * `hp_sqrt_vec3`: per lane `FRSQ.f32` then `FRCP.f32`;
  * `hp_length_vec2`: `FMA.f32` for the sum of squares, then `FRSQ.f32`
    and `FRCP.f32`.

  The narrowing goes where the mediump `color` takes the value:
  `FADD.f32 rN.h0, rN^, 0x0.neg`, one per lane. Then `U16_TO_U32` builds a
  (lane, 0.0) word, or `MKVEC.v2i16` pairs two lanes. The colour
  arithmetic (`color * 0.1 + 0.5`) is `FMA.v2f16` on the pair word.
* **A mediump float uniform read by an fp32 operation is widened from its
  fp16 FAU half.** In `struct_nested`, `float(s[0].c) + uf_four - uf_three`
  is `S32_TO_F32 r4, u2.w0` (the int uniform, a 32-bit FAU word),
  `F16_TO_F32 r1, u3.w0.h0` and `F16_TO_F32 r3, u2.w1.h0`, then
  `FADD.f32 r1, r4^, r1^` and `FADD.f32 r1, r1^, r3^.neg`. The result is
  narrowed by `FADD.f32 r1.h0, r1^, 0x0.neg`. This is `lower_precision`'s
  `f162f` at the edge of the lowered tree: the int conversion is a
  32-bit `CANT_LOWER` operand, so the sum it feeds stays fp32.
* **An int to float to int chain stays 32-bit.** In `seq_side` it is
  `F32_TO_S32.rtz`, `IADD_IMM.i32 #0x1`, `S32_TO_F32`, `FADD.f32` with the
  raw highp lane, `F32_TO_S32.rtz`, `S32_TO_F32`, then the one narrowing.
* **A highp constant expression is folded at fp32.** `hp_mat2_add` is a
  constant colour: `MOV.i32 r0, u2.w0`, `MOV.i32 r1, u2.w1`, with no
  varying and no arithmetic. Each lane is folded at fp32 and rounded to
  fp16 once (FAU half `0x2e66` for `res[0][1] + res[1][1]`).
* **The highp parameter of `hp_out_param` folds away.** `a = -1.0` reaches
  `f` as a constant. Everything left is fp16 (`FADD.v2f16`, `FMA.v2f16`,
  `FCMP_OR.v2f16`), the same shape as mixcol's `hp_param`.
* **An overwritten output store leaves no words.** In `rnd_sconv36`,
  `rnd_swz4` and `rnd_tex140`, every `gl_FragColor = ...` that a later
  unconditional store replaces is gone. Mesa's NIR writes the output
  once (the variables are lowered to SSA before codegen), so only the
  last store's operands reach the back end.
  `rnd_tex140` is only `V2F32_TO_V2F16` twice plus two `MKVEC.v2i16`, the
  swizzle of `a.rbag`. `rnd_sconv36` is one `FMA.f32` of the two raw mediump
  varying lanes (`float(d) * a`, the last store's `w` lane) and one
  narrowing; its other lanes are constants. In `rnd_sconv36`'s colour pair (0.0, x), the zero half is
  the inline `0x0.h0` (`MKVEC.v2i16 r1, 0x0.h0, r0^.h0`), not a FAU half.

## 4. Lowering steps, with a host forecast

All counts are HOST-ONLY first-refusal moves among the 65 cases above
(all must-pass), measured with the scratch probes of section 1. They are
never board results. "Off the text" means the case no longer refuses with
`MixedPrecision` first. Whether it then passes needs the words to match
and a board run.

### M2-1: drop overwritten output stores before the walk (19 cases)

`ir_live` (`nir_fs.rs:4874`, mixcol section 8) is flow-insensitive: a
store that a later store overwrites stays live, so its operands are judged.
Mesa removes such a store. The step: in `main`'s top-level straight-line
code, a `gl_FragColor` store is dead when a later unconditional store
writes every lane it wrote, and no statement in between reads
`gl_FragColor`. A store inside an `if`, or one read by a later store (for
example `gl_FragColor = gl_FragColor * x`), is kept. Mark the dead store
not live, so the walk never sees its operands.

* Probe: the same rule applied to the 28 `random.*` sources by text.
  **19 of the 28** leave the text: 6 compile
  (`random.comparison_ops.fragment.36`, `exponential.fragment.91`,
  `scalar_conversion.fragment.36`, `texture.fragment.36`,
  `texture.fragment.47`, `trigonometric.fragment.91`), and 13 meet other
  texts. Those 13 are fclane 3, mediump fragment uniform 2, texture
  look-up 3, texture coordinate 1, arithmetic 2, operand form 1, constant
  product 1. The 9 left on the text (8 with a uniform operand, 1 `Fneg`) are in `if` arms or are live reads
  (M2-2, M2-3).
* Words: the stripped `rnd_sconv36` compiles to 9 words, 7 of them Mesa's.
  Ours has `MKVEC.v2i16 r1, u2.w0.h0, r0^.h0` and `MOV.i32 r0, u2.w1`.
  Mesa has the zero half inline, `MKVEC.v2i16 r1, 0x0.h0, r0^.h0`, and
  `MOV.i32 r0, u2.w0`. So the step also needs a zero constant half of a
  `MKVEC` to be the inline `0x0`, not a FAU half. That shifts the FAU
  layout by one word.
* References: `rnd_sconv36` (byte-equal target), `rnd_swz4` and
  `rnd_tex140`. These two then meet operand form and fclane: their
  `#[ignore]` stays, and the refusal text in `REFUSED` changes.
* Groups: `random.texture.fragment`, `random.scalar_conversion.*`,
  `random.trigonometric.fragment`, `random.swizzle.fragment`,
  `random.comparison_ops.fragment`, `random.exponential.fragment`.
* At risk: `tests/mali_deqp_d/mali_deqp_mixcol.rs` (`f2i_rnd`'s zero product is not
  this) and `tests/mali_fragment_random.rs`.
  `tests/mali_glmark2_corpus.rs` is safe: no glmark2 shader stores
  `gl_FragColor` twice.

### M2-2: a mediump float uniform as an operand of an fp32 sum or product (9 cases)

At `nir_fs.rs:7074`, `ok` should accept a `Kind::Uniform` of 16 bits
(the fp16 FAU block) and widen it: `F16_TO_F32 r, u.wN.hK`, with the half
chosen by the uniform's place in the word. Mesa emits it at each read,
not hoisted (`struct_nested` reads `u3.w0.h0` and `u2.w1.h0`). The
`widen` helper already makes `F16_TO_F32` from a register half for an fp16
result. This step adds the FAU-half source.

* Cases: the 9 that are still on the text after M2-1 with a uniform
  operand: `random.conditionals.{fragment.1,84,97, combined.1}`,
  `random.texture.fragment.{27,116,137}`, `random.trigonometric.fragment.43`
  and `struct.local.nested_struct_array_fragment`. mixcol's
  `int_uniform_struct` has the same widening.
* References: `struct_nested`, and mixcol's `int_uniform_struct`.
* Forecast: 9 leave the text. How many compile is not measured. The
  random ones carry `if` arms (ctrlflow) and texture look-ups.

### M2-3: the other fp32 operands at `:7074` (2 cases)

* `seq_side`: a highp varying lane (the other-precision bit set) read
  raw by an fp32 sum: `FADD.f32 r0, r0^, r1^` on the load's own word, as
  `raw` already does for a mediump lane. The step widens `raw` to a highp
  lane of a shader with no default precision. Reference: `seq_side`.
* `random.texture.fragment.145`: a 32-bit `Fneg` operand. Its own
  `fneg` folds into the consumer's source modifier (`.neg`). No reference
  is drawn. Draw it from this case's `.qpa` when the step starts.
* (`random.texture.fragment.5`'s `F2f32` operand leaves the text under
  M2-1.)

Forecast: 2 leave the text.

### M2-4: declared highp values in a mediump shader, at fp32 (35 cases), mixcol MX3

This is mixcol step 3 ("MX3", **no item** in
`mali-lowering-schedule.md`). The probe of mixcol section 7.1 was
repeated at 8133663c: a scratch environment switch skipped the
`mod.rs:1748` check. **All 35 flag cases compile.** Compared with the
references:

| reference | with the flag skipped |
|---|---|
| `hp_out_param` | **byte-equal** |
| `hp_mat2_add` | differs in one FAU half only: ours `0x2e68`, Mesa `0x2e66` (we fold the lanes at fp16, Mesa at fp32 and rounds once) |
| `hp_fract` | 12 against 12 words: ours narrows at the load (`FADD.f32 r0.h0`) and does `FROUND.v2f16`/`FADD.v2f16`; Mesa does `FROUND.f32`/`FADD.f32` and narrows after |
| `hp_sqrt_vec3` | 20 against 18: ours `V2F32_TO_V2F16` at the load and `FRSQ.f16`/`FRCP.f16`; Mesa `.f32` per lane |
| `hp_length_vec2` | 15 against 14: ours narrows first and computes in `FMA.v2f16`/`FRSQ.f16`; Mesa `FMA.f32`, `FRSQ.f32` |

So the flag is all that refuses. The work is the width of the walk, not a
new refusal. Sub-steps, one session each:

* **M2-4a, the setters that are only declarations (5 cases, 1 already
  byte-equal).** Stop setting the flag at `mod.rs:1232` (a highp
  parameter whose value folds or is fp16 in Mesa's program) and at
  `nir_fs.rs:4981` (`highp_locals_copy`), where the walk already gives
  Mesa's words. `hp_out_param` becomes byte-equal. mixcol's `hp_seq` is
  the check (section 7.1 found it byte-equal). mixcol's `hp_param` is not
  an M2-4a case: spike-mixprec2 found it needs M2-4c, and it stays
  refused after M2-4a. M2-4a landed as lower-mixprec2-4a (2026-12-02,
  mali-deqp-mixprec.md 8.3). Groups: `functions.qualifiers.*_highp_float_fragment`
  and `operator.sequence.no_side_effects.highp_*`. Forecast: 5 off the
  text, and at least `out_highp_float` byte-equal.
* **M2-4b, fold highp constants at fp32 (7 cases).** For `mod.rs:1207`,
  fold a `const highp` expression at fp32 and round it to fp16 once, at
  the mediump consumer (`hp_mat2_add`'s `0x2e66`). The helper is
  `mesa_fold.rs`. Then clear the flag. Groups: `matrix.{add,sub,mul}.const_highp_*`.
  Forecast: 7 off the text. `hp_mat2_add` is byte-equal if only the
  rounding differs.
* **M2-4c, the highp varying island at fp32 (23 cases).** Setters
  `nir_fs.rs:4576` and `:4581`. A highp varying's lane, and every
  operation on it until a mediump variable takes the value, stay fp32:
  `Fs::op32`, `fp32_lane`, and the fp32 transcendental kernels of arith
  step 1. The narrowing goes at the mediump consumer, `FADD.f32 rN.h0,
  r^, 0x0.neg`, folded into a single fp32 `FADD` producer where Mesa does
  that. The colour words are `U16_TO_U32` and `MKVEC.v2i16` as now.
  * References: `hp_fract`, `hp_sqrt_vec3`, `hp_length_vec2`, plus the
    compares of `mixprec4`, `mixprec3`'s `hp_bvec4` and mixcol's
    `hp_bool`, `hp_scale`, `hp_mat`.
  * Groups: `operator.binary_operator.*.highp_*_fragment`,
    `operator.float_compare.*.highp_vec{2,4}_fragment`,
    `operator.exponential.sqrt.highp_*`,
    `operator.common_functions.fract.highp_float`,
    `operator.geometric.length.highp_{float,vec2}`.
  * Forecast: 23 off the text (all compile in the probe; the words
    differ until the island is fp32).
  * At risk: `tests/mali_fragcoord16.rs` (`highp_locals_copy`),
    `mixprec_tests.rs` and `tests.rs:1218-1230`. Those pins are the
    *other* direction, a mediump value in a highp shader, and must still
    refuse.

### Order and totals

| step | mechanism | cases off the text | references |
|---|---|--:|---|
| M2-1 | overwritten output stores dead, zero half inline | 19 (6 compile) | `rnd_sconv36`, `rnd_swz4`, `rnd_tex140` |
| M2-4a | declaration-only setters cleared | 5 | `hp_out_param` (+ mixcol `hp_seq`; mixres `hp_inout_param`) |
| M2-4b | highp constants folded at fp32 | 7 | `hp_mat2_add` |
| M2-4c | highp varying island at fp32 | 23 | `hp_fract`, `hp_sqrt_vec3`, `hp_length_vec2` (+ mixprec3/4, mixcol `hp_*`) |
| M2-2 | fp16 uniform widened into an fp32 op | 9 | `struct_nested` (+ mixcol `int_uniform_struct`) |
| M2-3 | raw highp lane, fp32 `fneg` operand | 2 | `seq_side` |
| | **total** | **65** | |

M2-1 goes first: it is cheapest and lifts the most. It is a liveness
change, the same kind as mixcol section 8, and it is the only step with a
measured compile count. M2-4a can land at once as well. M2-4c is the
largest piece of work. It shares `op32` and the transcendental kernels
with arith step 1 (train intval-rest), so it should start after the
train lands. M2-2 and M2-3 are small arms at `:7074` and can be one
session. Every step edits `src/shaderc/online/mali/**`, which the train
holds now: none can start before it lands.

## 5. Reproducing

```text
# the test (every reference loads, every refusal pinned)
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d -- mali_deqp_mixprec2::
# a reference (MESA_SHIM_WORK defaults to $CONNECTED_DEPS_DIR/mesa-shim)
tools/mali/deqp_ref.sh <case>.vert <case>.frag tools/mali/testdata/deqp_mixprec2_<shape> --instrument shim
# G310 against G610
tools/mali/g310_check.sh --scratch "$TMPDIR/g310" 'deqp_mixprec2_*'
# the host measure of the 157 cases (case list from the iMX95 console logs:
# the first "refused this" line after each "Test case" line)
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --cases <list> --out "$TMPDIR/hm"
```

## 6. Landed (plan #387, item `mali-train-3c`)

HOST-ONLY: byte-compares against the references, no board run.

### M2-1 (landed)

`nir_fs.rs` `live_values` (the walk's `ir_live` and the link's
`mod.rs` `live_varying_loads`): a colour store among `main`'s own
statements that a later one replaces before anything reads the colour is
dead (`replaced_stores`). A colour store is a `StoreOutput`, or,
when the shader reads `gl_FragColor` back (the front end then holds it in a
local), a whole store of that local. A load only a replaced store reads is
no read, so the pass runs to a fixed point (`rnd_sconv36`'s
`gl_FragColor = gl_FragColor`). An `if`, a loop, a jump or a discard ends
every pending store.

The zero half of section 4 was not a FAU zero: ours was `0x8000`, the
`-0.0` of the constant product `-0.75 * float(0)`. Mesa's lane is `+0.0`
(`fmul(a, 0.0)` runs on the scalarised lane, since the operation has a lane
that is no constant and GLSL folds none of it), so the walk's fp32 arm now
gives a constant's product by a constant zero `+0.0`, and the half is the
inline `0x0`.

- Byte-equal: `rnd_sconv36`.
- `rnd_swz4` now refuses with the operand-form text and `rnd_tex140` with
  the `gl_FragColor` lane text, as forecast. Both stay ignored.
- Other tests the step moves (each updated in the same commit):
  byte-equal `deqp_constprod_constchain_fs`,
  `deqp_texmisc_tk_rnd_bias_proj`, `deqp_varyload_tex110`,
  `deqp_cfold2_random_mixed_rcp16` and eight `deqp_newtext_link_*`
  (`mali-newtext-lowering.md` 3.2, with the two fragment fixes they needed);
  to a later refusal `deqp_arith_random_{frcp,fsin}_fs_mediump`,
  `deqp_fsintres_rnd_sconv68`, `deqp_intrnd_{trunc_atan,dead_bool_cmp}_fs`,
  `deqp_kfold_c_expr58_fs`, `deqp_misc2_algebraic_random13`.
- No reference compiles with other words than Mesa's after the step (every
  `tests/mali_*.rs` target was run).

### M2-2 (left out)

Tried (an earlier session of this item, not repeated at this tip): the
`:7074` arm accepts a 16-bit `Kind::Uniform` lane and widens it with
`widen_any` (`F16_TO_F32` of the FAU half). `struct_nested` and mixcol's
`int_uniform_struct` then leave this text, and both stop at the next one,
"a mediump fragment shader uniform ..." (`FsUniform`), in `vectorise`: a
uniform half as an operation's operand (`FMA.v2f16 r0, r0^.h00,
u4.w1.h00, 0x0.neg` in Mesa's words), which is unifmp's FM2/FM3. No
reference can show the widening's words until those land, so the change
is not in the tree: land M2-2 with or after FM2/FM3. `struct_nested`
stays refused with the mixed-precision text.

(Landed later for `struct_nested` and `int_uniform_struct` as group G1,
section 8. The stop was the colour pair in `vectorise`, and a route of
its own lifts it.)

### M2-3 (landed for `seq_side`)

Three changes in `nir_fs.rs`, all needed for `seq_side`, and a fourth for
the `no_side_effects` sequence of two live highp varyings:

- `walk_nodes`' fp32 sum or product arm takes a highp varying's lane as
  the load's own fp32 word (`raw`), as it does a mediump one's: it has no
  `f2fmp` (`S32_TO_F32 r0, r0^` then `FADD.f32 r0, r0^, r1^`).
- `highp_locals_copy`: a highp local may hold an integer's fp32 conversion
  and the fp32 arithmetic on it (`Fs::fp32_lane`; `in0 = float(in1)`), and
  a store the walk did not see (not live) holds no value.
- `replaced_stores` (M2-1's `replaced_colour_stores`, renamed) takes a
  whole store of **any** local, not only the one that holds
  `gl_FragColor`: `highp float in0 = v_in0.z` before `in0 = float(in1)`
  reads nothing, so the walk loads no `v_in0` and the link gives it no
  slot, as Mesa's.
- `grafted_locals` (the order keys' model of GLSL's `opt_tree_grafting`)
  counts a local's read only when a store reads its value through some
  chain. ast_to_hir drops a sequence's operand that is not its last and
  has no side effect, so `res = (in0, in2 + in1, in1 + in0)` reads `in0`
  and `in1` once each and both are grafted: the loads of `v_in0` and
  `v_in1` stand where `in1 + in0` reads them, in the slots' order. Without
  it the second change above let `deqp_mixres_hp_seq_vec4` compile with
  the two loads swapped (22 words against Mesa's 21).

Results:

- Byte-equal: `seq_side`, mixcol's `hp_seq` (the `no_side_effects`
  sibling; M2-4a's check) and `deqp_newtext_link_seq_side_highp_vec4`.
- Byte-equal too: `deqp_mixres_hp_seq_vec4` and `deqp_mixres_hp_seq_bvec4`
  (`operator.sequence.no_side_effects.highp_vec4` and
  `highp_vec4_ivec4_bvec4`, mixres' M2-4a rows).
- To a later refusal: `deqp_texmisc_tk_rnd_bias_two` (the `gl_FragColor`
  lane text; its biased look-ups were stored to locals a later store
  replaces).
- No other reference moves (every `tests/mali_*.rs` target).
- `random.texture.fragment.145` (the 32-bit `Fneg` operand) still has no
  reference: the Mesa drm-shim build (`$CONNECTED_DEPS_DIR/mesa-shim`) is
  not on the machine this item ran on, and none was drawn. Not lowered.

### The varyload step (`varyload-lower-1`, left out)

`mali-varyres-lowering.md` section 2 takes plan #402's `lower-mixprec3` as
this step's implementation. Its current form is commit `9ce264f3b` (branch
`connected/01a22467-57da-77ac-ad49-26b504258fc7`, on the same tip
`7183f671`), another item's finished work that has not landed. It was not
copied into this train: it would land twice, and by its own commit message
it leaves `varyload_cond36`, `varyload_basic8`, eight `varyres_rnd_*` and
five more references compiled with other words than Mesa's (VR3), which
this train's rule does not allow (a shape that is not byte-equal stays
refused). Of its references, M2-1 above already makes
`deqp_varyload_tex110` byte-equal; its `overwritten_stores` (mod.rs) and
this train's `replaced_stores` (nir_fs.rs) are the same rule and will meet
in `ir_live` and `live_varying_loads` when both land: keep
`replaced_stores` (it also takes whole stores of any local, M2-3) and drop
the other.

## 7. M2-4c landed for `fract`, `sqrt` and `length` (plan #377, item `lower-mixprec2-4c`)

HOST-ONLY: byte-compares against the references, no board run.

`fract`, `sqrt` and `length` of a highp varying's value in a mediump
fragment shader took the fp16 arms, whose `fp16_operand` set the mixed
flag (the highp varying's own lane, or a value of its fp32 island,
`hp32_float`). The change in `nir_fs.rs`:

- `hp32_op` takes `Fsqrt` and `Ffract`, so `walk_nodes`' highp-varying
  arm (the island at fp32, every other operand a constant) takes them
  as it already took `Frsq`, `Ffloor` and the dot products. `length` is
  `fsqrt(fdot)` and needs no own case. The value is narrowed once, at the
  mediump colour (`FADD.f32 rN.h0, r^, 0x0.neg`), as before.
- `Fsqrt` in that arm is `lower_fsqrt` on the vector before its lanes are
  split: every lane's `FRSQ.f32`, then every lane's `FRCP.f32`
  (`hp_sqrt_vec3`: three `FRSQ.f32`, then three `FRCP.f32`). `Fs::alu32`
  would give each lane's pair in turn.

Results:

- Byte-equal: `deqp_mixprec2_hp_fract`, `hp_length_vec2`, `hp_sqrt_vec3`;
  `deqp_mixprec5_length_vec3`; `deqp_mixres_hp_sqrt_float` and
  `hp_sqrt_vec4`; `deqp_irindex_sqrt_op_value`.
- Compile with other words than Mesa's (pinned `Differs` in
  `tests/mali_deqp_d/mali_deqp_mixres.rs`):
  - (`deqp_mixres_hp_fract_vec3` (`fract(v_in0.zxy)`) was here: the same 18
    words in another order. Mesa's NIR has `ffloor` of all three lanes,
    then the three `fadd`s, then the three `f2f16`s, in lane order
    (`BIFROST_MESA_DEBUG=shaders`); that input has more pressure than one
    lane after another, so `bi_pressure_schedule` reorders it (r0, r2, r1,
    `MKVEC`, the second `MKVEC`, the two `FMA.v2f16` second word first).
    The `Ffract` arm of `walk_nodes`' highp island now emits the vector
    that way, as `lower_fsqrt`'s two phases, and our `sched::pressure_schedule`
    gives Mesa's order: byte-equal, test un-ignored, no pin.)
  - `deqp_mixres_hp_distance` (`distance` of two highp floats): Mesa folds
    `sqrt(d * d)` to `|d|` (`FADD.f32 r0.h0, r0^.abs, 0x0.neg`, 10 words,
    ours 13 with `FMA`, `FRSQ`, `FRCP`). Mesa's vertex shader also
    stores only the one difference lane (5 `vs.varying` words, ours 21).
- No glmark2 verdict moves (`mali_glmark2_corpus` with the corpus, and
  `MALI_GLMARK2_WRITE=1` leaves the fixture as it is).

## 8. G8, the constant fold (plan #377, item `lower-mixprec2-g8`)

`spike-mixprec2-pieces` named no G8 reference in the tree; the refused
`deqp_mixprec6_*` ones whose refusal lies in constant folding are
`mat3_mat3` (`const highp mat3 * const highp mat3`) and its width sibling.

- `highp_tree32` folds `Ffma` (`a * b + c`, two roundings, GLSL's `result +=
  a * b` of a matrix product) and `Fdot2/3/4` (`dot_f`, lane 0 first), beside
  the `Fmul`/`Fadd`/`Frcp`/`Fneg` it had; the `highp_const16` arm takes them.
- `tree_width`: the module's width table over-estimates a vec3 column's
  operation as 4 lanes; `highp_const16` and `highp_consts_fold` use the
  width the tree really has (a splat source counts 1, a load its comps), so
  the dead fourth lane no longer fails the fold.
- Byte-equal: `deqp_mixprec6_mat3_mat3` (moved to `MATCHED`) and `deqp_mixres_hp_mat2_mul` (pin moved to `Lowered`).
- Pinned, not G8: `mat4_vec4` multiplies by a highp varying (a runtime fp32
  product in a mediump shader, the MIX refusal proper). `mix_float`,
  `mix_vec2`, `reflect_float` read varyings too, so no constant fold is
  involved. `fold_fdot16`, `fold_rcp16` and `libm_call` are not touched:
  those fold at fp16 for mediump shaders, this one is the highp fp32 tree.

## 9. G1 landed: M2-2 for the int sum of a struct local (plan #377, item `lower-mixprec2-g1`)

HOST-ONLY: byte-compares against the references, no board run.

spike-mixprec2-pieces put `deqp_mixprec2_struct_nested` and
`deqp_mixcol_int_uniform_struct` (one shader pair,
`struct.local.nested_struct_array_fragment`) into group G1. Its two steps
had to land together: step 1 alone moves both references from the mixed
text to the `gl_FragColor` lane text (`ColourForm`, in `vectorise`), and
no reference shows step 1's words without step 2. That is the stop
section 6's "M2-2 (left out)" saw, there reported as `FsUniform`. Both
references are byte-equal now (22 `fs.fragment` words).

The shader's colour alpha is `float(s[0].c) + s[1].b[2].a - s[1].b[1].a`.
A struct member is not lowered (lower_precision.cpp:1029-1031), so Mesa
keeps the sum at fp32: `S32_TO_F32` of the int uniform, `F16_TO_F32` of
each mediump uniform's FAU half, two `FADD.f32` (the subtraction's
negation a source modifier), then `FADD.f32 r1.h0` at the mediump local's
store. The other three lanes are fp16 on the varying that Mesa loads at
fp32 and converts (`FADD.f32 r0.h0` for x, `V2F32_TO_V2F16` for z and w).

Step 1, the walk (`nir_fs.rs` `walk_nodes`, the fp32 `Fmul`/`Fadd` arm):

- The arm's `ok` takes a 16-bit `Kind::Uniform` lane, but only beside an
  integer's float or an fp32 sum over one (`Fs::int_sum32`). The lane is
  widened with `widen_any` (`F16_TO_F32` of the FAU half).
- The walk's `a - u` is `fadd(a, fneg(u))` with the `fneg` made at fp16 on
  the uniform. Beside such an integer sum, it is rebuilt as
  `fneg(f2f32(u))` at fp32, so the negation is the sum's `.neg` modifier.
  Without this, the code is `F16_TO_F32` of a negated half.
- The sum is narrowed where a mediump local takes it (`narrow_stored`,
  through `Fs::int_sum`). `Fs::narrowed` counts the narrowing too.

The guard is narrow on purpose. A plain `fp32_lane` there, and an
unconditional 16-bit uniform in `ok`, moved five pins in other files from
the mixed text to later refusals: fclres `f2f32_swizzle`, mixprec6
`rnd_cond84`, `rnd_tex116` and `rnd_tex137`, and mixres `rnd_cond1`.
Those are the M2-2 random cases this section leaves to their own groups.

Step 2, the route (`mod.rs`, `nir_fs.rs` `int_sum_colour16`): a mediump
shader with no look-up, branch, loop or discard. Each colour lane is a
constant or an fp16 operation's lane, and at least one is the narrowing
of such an integer sum. The live nodes are uniforms, fp32 varying loads,
the sum's fp32 nodes (`I2f`/`U2f`, `Fadd`, `Fneg`, `F2f32` of a 16-bit
uniform) and fp16 `F2f16`/`Fadd`/`Fmul`/`Ffma`/`Fneg`. The route sits
after `int_colour16`, and in order:

1. `fuse16_lanes`: the late `fadd(fmul(a, b), c)` to `ffma` on one-lane
   fp16 nodes. This is `fuse16`'s loop without its 2D-array gate, and
   `fuse16` now calls it. `w + w + w` is the walk's `w * 2.0 + w`, Mesa's
   `FMA.v2f16 r2, r2^.h11, 0x40000000.h11, r2^.h11`. Without the fusion
   our pairing makes `(2z, 2w)` one `FADD.v2f16`.
2. `int_sum_order`: the uniforms' widenings go first in `nir.order`, by
   uniform dword. Mesa widens a mediump uniform where it is stored to the
   (unlowered) struct member, ahead of the colour's arithmetic. The
   pressure scheduler (`sched.rs`) then gives Mesa's order (`F16_TO_F32 r1,
   u3.w0.h0` first). Dword order equals store order in this shader. A
   shader that stores the uniforms out of declaration order has no
   reference, and this is a guess for it.
3. `convert_inputs16`, the fp16 uniform block, then `select_highp`, as the
   `multi16` route does.

No other reference moves. Every `tests/mali_deqp_*.rs`, `mali_glmark2_corpus`
and the in-crate `the_corpus_verdicts_are_pinned` pass, and the glmark2
fixture and `tools/mali/corpus-verdicts.txt` are unchanged.

## 10. G2 landed: a mediump varying in a highp parameter (plan #377, item `lower-mixprec2-g2`)

HOST-ONLY: byte-compares against the references, no board run.

`deqp_mixcol_hp_param` is a mediump fragment shader that calls
`func(in highp float a)` with `f`, a copy of the mediump varying `in0`.
The function computes `2.0 * -a`. The front end inlines the call, so the
parameter is a local declared highp that receives the varying's lane as
loaded. GLSL's lower_precision narrows no bare dereference, so Mesa's
local holds the varying's fp32 word. The arithmetic on it stays fp32
(`FADD.f32 r1, r0, r0`). It is narrowed where the mediump `g` takes it,
with the negation folded into the narrowing (`FADD.f32 r1.h0, r1^.neg,
0x0.neg`). The rest of the colour is fp16 on the narrowed `f` and `g`, as
in the other `isOk` references.

The changes in `nir_fs.rs`:

- `Fs::hp_root` holds one bit per varying lane (`4 * loc + component`,
  `loc` below 32). `walk_nodes`'s local-store arm sets the bit when a
  mediump shader stores a varying's lane as loaded to a local that is
  named highp: its name hash is in `FsPrecision::highp_locals`, and
  `nir::local_class_of` gives `Prec::High`. The name check is required. A
  looser rule, the class alone, moved the pin of
  `deqp_arith_other_bcsel_fs_mediump`.
- `Fs::hp_lane` also returns true for an `hp_root` lane. The lane then
  reads as a highp varying's lane: `hp32`'s island, narrowed at a mediump
  local's store (`narrow_stored`).
- `bool_colour` also accepts 32-bit `float32_op` nodes of that island,
  but only when `hp_root` is set.

The island gets no general `Ffma`. With one, `smoothstep_fs_highp` and
`reflect_fs_highp` compile to words that differ from Mesa's.

Caveat, not covered: the bit is set in program order. A mediump store of
the same lane that the walk sees before the highp store is not narrowed.
Its value was taken before the lane joined the island. No reference has
this shape.

No other reference moves. Every `tests/mali_deqp_*.rs`, `mali_glmark2_corpus`
and the in-crate `shaderc::online::mali` tests pass, and the glmark2
fixture and `tools/mali/corpus-verdicts.txt` are unchanged.
