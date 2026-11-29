<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the mixed-precision refusal at 7b982f20, case by case (HOST-ONLY design)

Plan #387, item mixres-refs. This is a design note. Nothing under `src/`
changes. It adds 57 Mesa 26.2.1 references
(`tools/mali/testdata/deqp_mixres_*`), their pin
`tests/mali_deqp_mixres.rs`, and this note.

Read first: `mali-mixprec2-lowering.md` (the steps M2-1 to M2-4c used
below; its counts are of 65 cases of a G310 case list at 8133663c) and
`mali-mixcol-lowering.md` (steps "MX3" and "MX5", its sections 4, 7 and 8).
Everything here is HOST-ONLY: compile and link outcomes of the host
library. No pixel was judged and no board ran.

## 1. The measure

- Tip: `7b982f206e92397d41f19dd6bbdb1b82705991b8`. It has trains 3a and 3b.
  It does not have train 3c (M2-1 to M2-3), plan #402's `lower-mixprec3`
  and `lower-vsconst`, or train 4. The measure's `commit` file says
  `7b982f206-dirty`: the tree held this item's three deliverables and no
  other change (nothing under `src/`).
- This item was measured first at `7183f671` (pull request #17795, closed
  when its CI did not finish) and again here. The 84 cases are the same
  84. `nir_fs.rs` is byte-identical at the two tips; the one compiler
  change between them is `3e1f6fad` (`mod.rs`: a control-flow fragment
  shader alone waits for the link), and it moves no case and no probe
  result below.
- Command (4 cores; VK-GL-CTS 93bca01 prepared by the script itself):

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" \
    --out "$PWD/build/measure" --jobs 3 --chunk 100
```

- Cases: the 10,597 of the slices `2026-11-15-t6-gles2-S{1..4}-37305608`
  (the list of `mali-deqp-families.md` sections 18 and 19). All began; no
  process crashed. 4,489 meet a compile or link refusal on the host
  (4,490 at 7183f671, 4,716 at e9033663).
- `tools/mali/host-rank.py build/measure` puts the text
  `MaliError::MixedPrecision` at rank 13: it is the **first refusal of 84
  must-pass cases** (89 at e9033663, section 19.1). All 84 are fragment
  shaders. By the board's status at 37305608, 78 are Fail and 6 are
  NotSupported (the six loop cases of MR1).
- By dEQP group: `shaders.operator` 42, `shaders.random` 29,
  `shaders.loops` 6, `shaders.functions` 3, `fragment_ops.interaction` 2,
  `shaders.matrix` 1, `shaders.struct` 1.

### How each case's site and next refusal were measured

The 84 shader pairs were cut verbatim from the measure's `.qpa` and
compiled through `tests/mali_ref::compile_pair` in a scratch copy of
the tip in `$TMPDIR` (never this branch). The scratch tree printed a
marker at every `MixedPrecision` return and every setter of `Fs::mixed` /
`FsPrecision::mixed`, and had three switches. A fourth probe rewrites the test source. Each is a
probe and not a lowering:

| probe | what the scratch tree did | stands for |
|---|---|---|
| strip | the test source without every top-level `gl_FragColor` store that a later unconditional whole store overwrites with no read of `gl_FragColor` between them, applied until nothing changes (a store read only by a dead store is dead too) | M2-1 |
| uniform | `ok` of the fp32 sum/product arm also accepts a 16-bit `Kind::Uniform` operand | M2-2 |
| any32 | `ok` also accepts any 32-bit node | M2-3 |
| flag | the `if f.mixed` check after the walk (`mod.rs:1795`) is skipped | M2-4, MX3 |
| hand | five sources edited by hand: the statements a full backward liveness drops are taken out (section 3), then compiled by the unchanged tip | MX5, MR4 |

Sites at the tip (line numbers of 7b982f20):

| first setter or return | cases |
|---|--:|
| return `nir_fs.rs:7559` (the "product or sum on an fp32 value" arm; `:7074` at 8133663c); the operand is a mediump float uniform (`Kind::Uniform`, 16 bits) | 29 |
| return `:7559`; the operand is a 32-bit `Fneg` | 2 |
| return `:7559`; the operand is a 32-bit `F2f32` | 1 |
| return `:7559`; the operand is a highp varying lane | 1 |
| flag; setter `nir_fs.rs:5007` (`fp16_operand`, a highp varying lane) | 35 |
| flag; setter `nir_fs.rs:5012` (`hp32_float`) | 3 |
| flag; setter `nir_fs.rs:5427` (`highp_locals_copy` found a highp local that is not a `gl_FragCoord` copy) | 10 |
| flag; setter `mod.rs:1273` (a highp parameter) | 3 |

What was run at which tip:

- At `7b982f20`: the measure; the uniform, any32 and flag switches over
  all 84 pairs (the 57 new references and the 27 earlier ones); the strip
  probe of the six M2-1 and MX5 references that compile (`mixres_rnd_exp91`,
  `_rnd_trig91`, `_rnd_tex36`, `_rnd_tex47`, `_rnd_cmp36`, `_rnd_tex27`).
  Every result is the one in sections 2 to 4.
- At `7183f671` only: the markers (the site of each case, the table
  above; the `nir_fs.rs` lines are unchanged and the `mod.rs` lines were
  moved to this tip's by reading the same statements), the strip probe of
  the other 16 M2-1 cases, and the hand probe of the four MR4 cases.

No case reaches another setter or return first. `mod.rs:1236` (a
`const highp` declaration, `:1207` in the mixprec2 note) is the first
setter of none: `matrix.{add,sub}.const_highp_*` no longer refuse with
this text, and `matrix.mul.const_highp_mat2_mat2` now stops at `:5427`.

## 2. The steps

`first` is the count of first refusals among the 84. `probe result` is
what the step's probe gives for those cases. A case that leaves the text
may stop at the next refusal, and one that compiles is not a pass.

| step | mechanism (one line) | first | dEQP groups | probe result | references |
|---|---|--:|---|---|---|
| M2-1 | an output store that a later unconditional store overwrites is dead; a zero half of a `MKVEC` is the inline `0x0` | 21 | `random.texture.fragment` 7, `random.scalar_conversion.{fragment,combined}` 6, `random.trigonometric.fragment` 3, `random.swizzle.fragment` 2, `random.comparison_ops.fragment` 1, `random.exponential.fragment` 1, `fragment_ops.interaction.basic_shader` 1 | strip: 6 compile (4 byte-equal, 2 differ in the zero half), 15 meet another text (`ColourForm` 4, `FsUniform` 3, `TexKind` 3, `Arithmetic` 2, `ArithConstant` 1, `FsOperandForm` 1, `TexCoord` 1) | `mixprec2_rnd_sconv36`, `_rnd_swz4`, `_rnd_tex140` + 17 `mixres_rnd_*` and `mixres_interact64` |
| M2-2 | a mediump float uniform read by an fp32 sum or product is widened from its FAU half (`F16_TO_F32 r, u.wN.hK`) | 5 | `random.texture.fragment` 2, `random.conditionals.{fragment,combined}` 2, `struct.local` 1 | uniform: 5 meet another text (`FsOperandForm` 2, `TexKind` 1, `ColourForm` 1, `FsUniform` 1) | `mixprec2_struct_nested` + `mixres_rnd_cond1`, `_rnd_condc1`, `_rnd_tex116`, `_rnd_tex137` |
| M2-3 | a raw highp varying lane, or a 32-bit `fneg`, as an operand of the fp32 arm | 2 | `operator.sequence.side_effects` 1, `random.texture.fragment` 1 | any32: `texture.fragment.145` meets `ArithConstant`; `seq_side` then sets the flag (M2-4c) | `mixprec2_seq_side`, `t3gap_mixprec2_rnd_tex145` |
| M2-4a | the setters that are only declarations (a highp parameter, a highp local the walk already builds as Mesa does) | 6 | `functions.qualifiers` 3, `operator.sequence.no_side_effects` 3 | flag: 6 compile, 4 byte-equal (`inout`, `out`, `highp_float_int`, `highp_vec4_ivec4_bvec4`), 2 differ (`in_highp_float`, `highp_vec4`) | `mixcol_hp_param`, `mixcol_hp_seq`, `mixprec2_hp_out_param` + `mixres_hp_inout_param`, `_seq_vec4`, `_seq_vec4_ivec4_bvec4` |
| M2-4b | a highp constant expression folded at fp32 and rounded to fp16 once | 1 | `matrix.mul` 1 | flag: compiles, 15 words where Mesa has 7 (Mesa folds the whole product: two `MOV.i32` of FAU words) | `mixres_hp_mat2_mul` (and `mixprec2_hp_mat2_add` for the shape) |
| M2-4c | the highp varying island stays fp32 until a mediump value takes it; one narrowing there | 35 | `operator.float_compare` 15, `operator.binary_operator` 8, `operator.exponential` 5 (`sqrt` 3, `log2`, `pow`), `operator.common_functions` 3 (`fract` 2, `step`), `operator.angle_and_trigonometry` 2 (`sin`, `cos`), `operator.geometric.length` 2 | flag: 35 compile, 19 byte-equal, 16 differ (section 3) | section 4 |
| MX5 | a store to a global that nothing reads afterwards is dead (what is left of mixcol step 5) | 1 | `random.texture.fragment` 1 | hand: `texture.fragment.27` **compiles byte-equal** once its trailing `a = ...` is gone | `mixres_rnd_tex27` |
| MR1 | a highp accumulator of a loop with a uniform or run-time bound stays fp32 through the loop (the MX3 `hp_loop` shape, for the loops that are not unrolled) | 6 | `loops.{for,while,do_while}_{uniform,dynamic}_iterations.basic_highp_float_fragment` | flag: 6 compile, all differ (23 to 27 words where Mesa has 17 to 21) | `loops2_fs_{do_dyn,do_uni,for_uni,wh_dyn}_basic_highp_float` + `mixres_loop_for_dyn`, `_loop_wh_uni` |
| MR2 | the closing product or reciprocal of an fp32 transcendental kernel is fp32 too (`log`'s `* ln 2`, `tan`'s `FRCP` and product); the narrowing comes after it | 2 | `operator.exponential.log`, `operator.angle_and_trigonometry.tan` | flag: 2 compile, both differ by that one operation | `arith_op_exponential_log_fs_highp`, `arith_op_angle_tan_fs_highp` |
| MR3 | the difference of two highp varying lanes is computed in the vertex shader (Mesa's link moves it; the fragment shader loads one float) | 1 | `operator.geometric.distance` | flag: compiles, differs in all three programs | `mixres_hp_distance` |
| MR4 | M2-1's liveness carried through a bare block, the arms of an `if`, a constant condition and a dead global store | 4 | `random.conditionals.fragment` 2, `random.trigonometric.fragment` 1, `fragment_ops.interaction.basic_shader` 1 | hand: 3 meet another text (`FsOperandForm`, `FsUniform`, `Arithmetic`); `conditionals.fragment.84` stays on the text until the constant `if (j)` is folded too | `mixres_interact1`, `_rnd_cond84`, `_rnd_cond97`, `_rnd_trig43` |
| | **total** | **84** | | | |

**MX3** (mixcol step 3, a declared highp value in a mediump shader) is
the flag half as a whole: M2-4a, M2-4b, M2-4c, MR1, MR2 and MR3, 51
cases. With the flag skipped all 51 compile; 23 are byte-equal to Mesa
and 28 are not. So MX3 is not one flag relief. It needs the sub-steps.

**MX5** (mixcol step 5, width judged on live nodes) has **one case
left**, `random.texture.fragment.27`. Its dead-value half landed as
`ir_live` (mixcol section 8) and its reference `deqp_mixcol_f2i_rnd` is
byte-equal at the tip (`MATCHED` in `tests/mali_deqp_mixcol.rs`). What
`ir_live` does not drop is a store to a *global* that no later statement
reads but an earlier one does. (`ir_live` is flow-insensitive by its own
description; that this is why the store stays live was not traced in
the code.)

**MR1 to MR4** are new: no step of the two notes names them.

## 3. What the probes show beyond the mixprec2 note

- **M2-1 is a backward liveness, not one pass.** In
  `random.scalar_conversion.fragment.36` the first store is read by the
  second (`... * gl_FragColor`), the third is `gl_FragColor =
  gl_FragColor`, and the fourth overwrites all. One application of
  "overwritten with no read between" drops only the third. The 21 cases
  (and the mixprec2 note's "19 of 28") need the rule run to a fixed point,
  from the last store backwards.
- **M2-2 without M2-1 compiles programs that are not Mesa's.** With only
  the uniform probe, `comparison_ops.fragment.36`,
  `scalar_conversion.fragment.36`, `exponential.fragment.91`,
  `texture.fragment.36` and `trigonometric.fragment.91` compile with the
  dead stores' words and varyings in them (`rnd_cmp36`: 18 `vs.varying`
  words where Mesa has 8). M2-1 must land
  before or with M2-2, or M2-2 must keep refusing an operand of a store
  that M2-1 would drop.
- **MX5, `texture.fragment.27`.** Its one output store is
  `vec4(0, j, i, 0.25) * a` with the global `a = (1, 0, -1, 1)`; the
  refused operation is in the last statement, `a = vec4(h, g, int(f),
  float(e)) * vec4(-1, d, c, b)`, which nothing reads. Mesa's program is a
  constant colour (7 words, no varying program). With that statement
  taken out by hand the unchanged tip compiles the pair **byte-equal** to
  `mixres_rnd_tex27`. Under the uniform probe alone it compiles with a
  varying program Mesa does not have: M2-2 must not reach it first.
- **MR4, liveness beyond M2-1's top-level rule (4).** M2-1 as designed
  looks at `main`'s top-level statements only. Mesa's words show these
  four have no fp32 operation left either:
  - `interaction.basic_shader.1`: the first store is overwritten by the
    unconditional store inside a bare `{ }` block; Mesa's colour is one
    `S32_TO_F32` of an int uniform (8 words).
  - `conditionals.fragment.97`: the last statement stores the whole
    output, so every earlier store is dead, the ones in `if` arms too;
    Mesa's 10 words are the last store alone, at fp16.
  - `trigonometric.fragment.43`: the store `vec4(6.875, p, e, o) * n` is
    read only by `g = gl_FragColor`, a global nothing reads afterwards
    (MX5's rule), then overwritten; Mesa's 54 words are fp16 throughout.
  - `conditionals.fragment.84`: `if (j)` has a constant condition; the
    `else` arm is its only reader of the local that holds the fp32 sum.
    Mesa's program is 8 words. This one needs the constant-condition fold
    (ctrlflow's cf-dead) as well: with the dead stores taken out by hand
    it still refuses with this text.

  With the dead statements taken out by hand, the first three leave the
  text for `FsOperandForm`, `FsUniform` and `Arithmetic`.
- **M2-4c, byte-equal with the flag relief alone (19):**
  `binary_operator.{equal,greater,greater_or_equal,less,less_or_equal}.highp_float`,
  `float_compare.{equal,greaterThanEqual,lessThan}.highp_vec{2,3,4}`,
  `sin`, `cos`, `log2`, `pow`, `step` (`highp_float`).
  **Differing (16):** `binary_operator.equal.highp_vec{2,3,4}` (ours
  narrows each lane and compares at fp16: 15, 18, 20 words where Mesa has
  11, 13, 15, `FCMP_OR.f32` / `FCMP_AND.f32` on the loaded words),
  `float_compare.{greaterThan,lessThanEqual}.highp_vec{2,3,4}`,
  `sqrt.highp_{float,vec3,vec4}`, `fract.highp_{float,vec3}`,
  `length.highp_{float,vec2}`. `greaterThan` and `lessThanEqual` differ
  where `lessThan` and `greaterThanEqual` do not: the operand order of the
  compare is what differs (NIR has `flt` and `fge` only, so `a > b` is
  `b < a`): the swapped forms are the ones to check first.
- **MR1.** `mixcol_hp_loop` (`for_constant_iterations`, unrolled) is
  byte-equal at the tip. The six cases here keep their loop. Mesa's
  `for_uniform_iterations` program holds the accumulator and the counter
  compare at fp32 (`FCMP_OR.f32.ge`, `FADD.f32 r2, r2^, u2.w0` in the
  loop, then the narrowing of the `MKVEC` operands); ours narrows the
  uniform first (`FADD.f32 r1.h0, u2.w1, 0x0.neg`) and runs
  `FCMP_OR.v2f16` and `FADD.v2f16`, with an extra integer counter. The
  four `loops2_fs_*_basic_highp_float` references and the two new ones
  are the six byte targets. All six are NotSupported on the board, so the
  step raises no pass count before the loop lowering does.
- **MR2.** `log`: Mesa has `FMA.f32 r0, r0^, 0x3F317218, 0x0.neg` and then
  `FADD.f32 r0.h0`; ours narrows first and multiplies with `FMA.v2f16` and
  a FAU constant (one more FAU word, so every later FAU index moves).
  `tan`: Mesa's `FRCP.f32` and the product by the sine are fp32 (23
  words); ours narrows both operands and uses `FRCP.f16` and `FMA.v2f16`
  (24 words). `sin`, `cos`, `log2` and `pow` end in the kernel's own fp32
  operation and are byte-equal.
- **MR3.** `distance(in0, in1)` of two highp floats is `abs(in0 - in1)`.
  Mesa's vertex program stores one float, `FADD.f32 r0, r4^, r0^.neg` of
  the two attributes' lanes, and the fragment program is
  `LD_VAR_BUF_IMM.f32` of one lane and `FADD.f32 r0.h0, r0^.abs, 0x0.neg`
  (10 words). Ours stores both vec4 varyings and subtracts in the
  fragment shader. This is the link's expression motion
  (`nir_opt_varyings`), the mechanism of the posvary and varylink notes,
  reached here through this text. `length.highp_float` (`abs` of one
  lane) is M2-4c: Mesa's link has nothing to move there.

## 4. Every case

The reference is the one whose `.vert` and `.frag` are the case's own
pair (white space aside); **bold** is new in this item. `probe` is the
step's probe of section 1 (strip for M2-1, uniform for M2-2, any32 for
M2-3, hand for MX5 and MR4, flag for the others). Sites: `:7559` is the return in `nir_fs.rs`.

| case (`dEQP-GLES2.functional.`, `shaders.` left out) | site | step | reference (`deqp_`) | probe |
|---|---|---|---|---|
| `fragment_ops.interaction.basic_shader.64` | `:7559`, mediump uniform | M2-1 | **`mixres_interact64`** | `FsUniform` |
| `random.comparison_ops.fragment.36` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_cmp36`** | compiles, differs (fs.fragment: 9 words ours, 9 Mesa) |
| `random.exponential.fragment.91` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_exp91`** | compiles, **byte-equal** |
| `random.scalar_conversion.combined.36` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_sconvc36`** | `ArithConstant` |
| `random.scalar_conversion.combined.45` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_sconvc45`** | `FsUniform` |
| `random.scalar_conversion.combined.86` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_sconvc86`** | `ColourForm` |
| `random.scalar_conversion.fragment.36` | `:7559`, mediump uniform | M2-1 | `mixprec2_rnd_sconv36` | compiles, differs (fs.fragment: 9 words ours, 9 Mesa) |
| `random.scalar_conversion.fragment.45` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_sconv45`** | `FsUniform` |
| `random.scalar_conversion.fragment.86` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_sconv86`** | `ColourForm` |
| `random.swizzle.fragment.4` | `:7559`, mediump uniform | M2-1 | `mixprec2_rnd_swz4` | `FsOperandForm` |
| `random.swizzle.fragment.43` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_swz43`** | `ColourForm` |
| `random.texture.fragment.140` | `:7559`, 32-bit `Fneg` | M2-1 | `mixprec2_rnd_tex140` | `ColourForm` |
| `random.texture.fragment.18` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_tex18`** | `TexKind` |
| `random.texture.fragment.36` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_tex36`** | compiles, **byte-equal** |
| `random.texture.fragment.45` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_tex45`** | `TexKind` |
| `random.texture.fragment.47` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_tex47`** | compiles, **byte-equal** |
| `random.texture.fragment.5` | `:7559`, 32-bit `F2f32` | M2-1 | **`mixres_rnd_tex5`** | `TexCoord` |
| `random.texture.fragment.61` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_tex61`** | `TexKind` |
| `random.trigonometric.fragment.42` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_trig42`** | `Arithmetic` |
| `random.trigonometric.fragment.6` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_trig6`** | `Arithmetic` |
| `random.trigonometric.fragment.91` | `:7559`, mediump uniform | M2-1 | **`mixres_rnd_trig91`** | compiles, **byte-equal** |
| `random.conditionals.combined.1` | `:7559`, mediump uniform | M2-2 | **`mixres_rnd_condc1`** | `FsOperandForm` |
| `random.conditionals.fragment.1` | `:7559`, mediump uniform | M2-2 | **`mixres_rnd_cond1`** | `FsOperandForm` |
| `random.texture.fragment.116` | `:7559`, mediump uniform | M2-2 | **`mixres_rnd_tex116`** | `TexKind` |
| `random.texture.fragment.137` | `:7559`, mediump uniform | M2-2 | **`mixres_rnd_tex137`** | `ColourForm` |
| `struct.local.nested_struct_array_fragment` | `:7559`, mediump uniform | M2-2 | `mixcol_int_uniform_struct` (the same pair as `mixprec2_struct_nested`) | `FsUniform` |
| `operator.sequence.side_effects.highp_float_int_fragment` | `:7559`, highp varying lane | M2-3 | `mixprec2_seq_side` | `MixedPrecision` |
| `random.texture.fragment.145` | `:7559`, 32-bit `Fneg` | M2-3 | `t3gap_mixprec2_rnd_tex145` | `ArithConstant` |
| `functions.qualifiers.in_highp_float_fragment` | flag, `mod.rs:1273` | M2-4a | `mixcol_hp_param` | compiles, differs (fs.fragment: 14 words ours, 16 Mesa) |
| `functions.qualifiers.inout_highp_float_fragment` | flag, `mod.rs:1273` | M2-4a | **`mixres_hp_inout_param`** | compiles, **byte-equal** |
| `functions.qualifiers.out_highp_float_fragment` | flag, `mod.rs:1273` | M2-4a | `mixprec2_hp_out_param` | compiles, **byte-equal** |
| `operator.sequence.no_side_effects.highp_float_int_fragment` | flag, `nir_fs.rs:5427` | M2-4a | `mixcol_hp_seq` | compiles, **byte-equal** |
| `operator.sequence.no_side_effects.highp_vec4_fragment` | flag, `nir_fs.rs:5427` | M2-4a | **`mixres_seq_vec4`** | compiles, differs (fs.fragment: 22 words ours, 21 Mesa) |
| `operator.sequence.no_side_effects.highp_vec4_ivec4_bvec4_fragment` | flag, `nir_fs.rs:5427` | M2-4a | **`mixres_seq_vec4_ivec4_bvec4`** | compiles, **byte-equal** |
| `matrix.mul.const_highp_mat2_mat2_fragment` | flag, `nir_fs.rs:5427` | M2-4b | **`mixres_hp_mat2_mul`** | compiles, differs (fs.fragment: 15 words ours, 7 Mesa) |
| `operator.angle_and_trigonometry.cos.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `arith_op_angle_cos_fs_highp` | compiles, **byte-equal** |
| `operator.angle_and_trigonometry.sin.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `arith_op_angle_sin_fs_highp` | compiles, **byte-equal** |
| `operator.binary_operator.equal.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_eq_float`** | compiles, **byte-equal** |
| `operator.binary_operator.equal.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_eq_vec2`** | compiles, differs (fs.fragment: 15 words ours, 11 Mesa) |
| `operator.binary_operator.equal.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_eq_vec3`** | compiles, differs (fs.fragment: 18 words ours, 13 Mesa) |
| `operator.binary_operator.equal.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_eq_vec4`** | compiles, differs (fs.fragment: 20 words ours, 15 Mesa) |
| `operator.binary_operator.greater.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_gt_float`** | compiles, **byte-equal** |
| `operator.binary_operator.greater_or_equal.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_ge_float`** | compiles, **byte-equal** |
| `operator.binary_operator.less.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_lt_float`** | compiles, **byte-equal** |
| `operator.binary_operator.less_or_equal.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_bin_le_float`** | compiles, **byte-equal** |
| `operator.common_functions.fract.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixprec2_hp_fract` | compiles, differs (fs.fragment: 12 words ours, 12 Mesa) |
| `operator.common_functions.fract.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_hp_fract_vec3`** | compiles, differs (fs.fragment: 20 words ours, 18 Mesa) |
| `operator.common_functions.step.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_hp_step`** | compiles, **byte-equal** |
| `operator.exponential.log2.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `arith_op_exponential_log2_fs_highp` | compiles, **byte-equal** |
| `operator.exponential.pow.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `arith_op_exponential_pow_fs_highp` | compiles, **byte-equal** |
| `operator.exponential.sqrt.highp_float_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_hp_sqrt_float`** | compiles, differs (fs.fragment: 12 words ours, 12 Mesa) |
| `operator.exponential.sqrt.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixprec2_hp_sqrt_vec3` | compiles, differs (fs.fragment: 20 words ours, 18 Mesa) |
| `operator.exponential.sqrt.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_hp_sqrt_vec4`** | compiles, differs (fs.fragment: 23 words ours, 24 Mesa) |
| `operator.float_compare.equal.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixcol_hp_bool` | compiles, **byte-equal** |
| `operator.float_compare.equal.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `irindex_load_vec3_cmp` | compiles, **byte-equal** |
| `operator.float_compare.equal.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixprec4_eq_vec4` | compiles, **byte-equal** |
| `operator.float_compare.greaterThan.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_gt_vec2`** | compiles, differs (fs.fragment: 14 words ours, 12 Mesa) |
| `operator.float_compare.greaterThan.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_gt_vec3`** | compiles, differs (fs.fragment: 16 words ours, 14 Mesa) |
| `operator.float_compare.greaterThan.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_gt_vec4`** | compiles, differs (fs.fragment: 17 words ours, 18 Mesa) |
| `operator.float_compare.greaterThanEqual.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_ge_vec2`** | compiles, **byte-equal** |
| `operator.float_compare.greaterThanEqual.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_ge_vec3`** | compiles, **byte-equal** |
| `operator.float_compare.greaterThanEqual.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_ge_vec4`** | compiles, **byte-equal** |
| `operator.float_compare.lessThan.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_lt_vec2`** | compiles, **byte-equal** |
| `operator.float_compare.lessThan.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_lt_vec3`** | compiles, **byte-equal** |
| `operator.float_compare.lessThan.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixprec3_hp_bvec4` | compiles, **byte-equal** |
| `operator.float_compare.lessThanEqual.highp_vec2_fragment` | flag, `nir_fs.rs:5007` | M2-4c | `mixprec4_le_vec2` | compiles, differs (fs.fragment: 14 words ours, 12 Mesa) |
| `operator.float_compare.lessThanEqual.highp_vec3_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_le_vec3`** | compiles, differs (fs.fragment: 16 words ours, 14 Mesa) |
| `operator.float_compare.lessThanEqual.highp_vec4_fragment` | flag, `nir_fs.rs:5007` | M2-4c | **`mixres_le_vec4`** | compiles, differs (fs.fragment: 17 words ours, 18 Mesa) |
| `operator.geometric.length.highp_float_fragment` | flag, `nir_fs.rs:5012` | M2-4c | **`mixres_hp_length_float`** | compiles, differs (fs.fragment: 13 words ours, 13 Mesa) |
| `operator.geometric.length.highp_vec2_fragment` | flag, `nir_fs.rs:5012` | M2-4c | `mixprec2_hp_length_vec2` | compiles, differs (fs.fragment: 15 words ours, 14 Mesa) |
| `random.texture.fragment.27` | `:7559`, mediump uniform | MX5 | **`mixres_rnd_tex27`** | compiles, **byte-equal** |
| `loops.do_while_dynamic_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | `loops2_fs_do_dyn_basic_highp_float` | compiles, differs (fs.fragment: 27 words ours, 21 Mesa) |
| `loops.do_while_uniform_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | `loops2_fs_do_uni_basic_highp_float` | compiles, differs (fs.fragment: 24 words ours, 18 Mesa) |
| `loops.for_dynamic_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | **`mixres_loop_for_dyn`** | compiles, differs (fs.fragment: 27 words ours, 20 Mesa) |
| `loops.for_uniform_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | `loops2_fs_for_uni_basic_highp_float` | compiles, differs (fs.fragment: 23 words ours, 17 Mesa) |
| `loops.while_dynamic_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | `loops2_fs_wh_dyn_basic_highp_float` | compiles, differs (fs.fragment: 27 words ours, 20 Mesa) |
| `loops.while_uniform_iterations.basic_highp_float_fragment` | flag, `nir_fs.rs:5427` | MR1 | **`mixres_loop_wh_uni`** | compiles, differs (fs.fragment: 23 words ours, 17 Mesa) |
| `operator.angle_and_trigonometry.tan.highp_float_fragment` | flag, `nir_fs.rs:5007` | MR2 | `arith_op_angle_tan_fs_highp` | compiles, differs (fs.fragment: 24 words ours, 23 Mesa) |
| `operator.exponential.log.highp_float_fragment` | flag, `nir_fs.rs:5007` | MR2 | `arith_op_exponential_log_fs_highp` | compiles, differs (fs.fragment: 16 words ours, 16 Mesa) |
| `operator.geometric.distance.highp_float_fragment` | flag, `nir_fs.rs:5012` | MR3 | **`mixres_hp_distance`** | compiles, differs (vs.position) |
| `fragment_ops.interaction.basic_shader.1` | `:7559`, mediump uniform | MR4 | **`mixres_interact1`** | `FsOperandForm` |
| `random.conditionals.fragment.84` | `:7559`, mediump uniform | MR4 | **`mixres_rnd_cond84`** | `MixedPrecision` |
| `random.conditionals.fragment.97` | `:7559`, mediump uniform | MR4 | **`mixres_rnd_cond97`** | `FsUniform` |
| `random.trigonometric.fragment.43` | `:7559`, mediump uniform | MR4 | **`mixres_rnd_trig43`** | `Arithmetic` |

`scalar_conversion.combined.36` has the fragment shader of
`fragment.36` and another vertex shader; `mixres_rnd_sconvc36` is its
own pair.

## 5. The references and the pin

57 references, `tools/mali/testdata/deqp_mixres_<shape>`: `.vert` and
`.frag` verbatim from the `.qpa` (each with a `.license` naming the
case), `.expect.json` from `tools/mali/deqp_ref.sh --instrument shim`
(Mesa 26.2.1, G610 drm-shim, `--uniform-values`) and `.nir.sha` from
`tools/mali/nir_refs.sh`. They were drawn at `7183f671`. At `7b982f20`
the shim was built again on another machine by
`tools/mali/drm_shim_ref.sh build` from the tarball of
`third_party/mesa-26.2.1/UPSTREAM`: `deqp_ref.sh` redraws all 57
`.expect.json` byte for byte, `nir_refs.sh` reports all 57 `.nir.sha`
unchanged, and each `.vert` and `.frag` is the text of its case in this
tip's measure (`programs.tsv`). G310 against G610 was not run here
(plan item `g310-equiv-3`).

With the 27 cases that an earlier reference holds, each of the 84 cases
has Mesa's words for its own pair.

`tests/mali_deqp_mixres.rs`: every reference is `#[ignore]`d and in
`REFUSED`. At the tip all 57 refuse with the `MixedPrecision` text.
`refusals_pinned` also accepts, per reference, the next refusal a probe
of section 1 measured, and lets the 36 references of `MAY_COMPILE`
compile (the ones a probe compiles). Reason: train 3c (M2-1 to M2-3) and
plan #402's `lower-mixprec3` are finished and not in this tip, and their
commits are not reachable from here, so the pin must hold whichever lands
first. The pin was run in the scratch tree under the uniform, any32 and
flag probes, alone and together: green each time. That checks it against
these probes, not against those commits. It fails on a text no probe
gave and on a compile outside `MAY_COMPILE`. `settled_lists` (ignored) names every
entry that a landed step has moved; the step that lands moves it to
`LOWERED` or `DIFFERS`.

## 6. Order

1. **M2-1** (21), then **M2-2** (5) and **M2-3** (2): train 3c. M2-1
   first (section 3). After it, check `mixres_rnd_exp91`, `_rnd_tex36`,
   `_rnd_tex47`, `_rnd_trig91` (byte-equal under the probe) and
   `_rnd_cmp36` with `mixprec2_rnd_sconv36` (the zero half).
2. **MX5** (1) and **MR4** (4), one liveness change after M2-1: a real
   backward liveness over `main` (blocks, `if` arms, variables) in place
   of the top-level rule. `mixres_rnd_tex27` is byte-equal under the
   probe. If M2-2 lands before this, M2-2 must keep refusing these five.
3. **M2-4a** (6): four are byte-equal with the relief alone;
   `in_highp_float` and `no_side_effects.highp_vec4` wait for the fp32
   island (their words differ), so the relief must stay off for them
   until M2-4c.
4. **M2-4c** (35), the largest. Land the 19 byte-equal shapes first by
   relieving the flag for exactly those forms (scalar compares, `equal` /
   `greaterThanEqual` / `lessThan` vector compares, `sin`, `cos`, `log2`,
   `pow`, `step`), then the fp32 island for the 16 others.
5. **MR2** (2) with M2-4c's island: the same narrowing moved one
   operation later.
6. **M2-4b** (1): the fp32 fold through `mesa_fold.rs`.
7. **MR3** (1): with the link's expression motion (posvary / varylink),
   not a mixed-precision step.
8. **MR1** (6): after the loop lowering keeps these loops; NotSupported
   on the board until then.

## 7. Reproducing

```text
# the test
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mixres
# which REFUSED entries a landed step moved
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_mixres -- --ignored settled_lists
# a reference (MESA_SHIM_WORK defaults to $CONNECTED_DEPS_DIR/mesa-shim)
tools/mali/deqp_ref.sh <case>.vert <case>.frag tools/mali/testdata/deqp_mixres_<shape> --instrument shim
mkdir -p "$TMPDIR/nir" && tools/mali/nir_refs.sh --scratch "$TMPDIR/nir" 'deqp_mixres_*'
# the ranking
python3 -I tools/mali/host-rank.py build/measure
```
