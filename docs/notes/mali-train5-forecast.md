<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): host forecast of the train 5 and residue lowering steps

Plan #387, item `train5-forecast`. **HOST-ONLY**: the numbers are compile and
link outcomes of the Mali online compiler on this host, no render.

**Tip: `7183f6713b44`** (`7183f6713`, the tip of main this item started
from: `tests: PowerVR 4x depth/stencil resolve at dEQP sizes 119x131 and 40x40`). Measured with
`tools/mali/deqp-host-measure.sh` (CTS `93bca018` with
`tools/cts/cts-yakogl-target.patch`, 4 cores, the four board slices
`tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608`, the script's default),
ranked with `python3 -I tools/mali/host-rank.py <out>`. 10,597 cases
were run, **4,490 have a host refusal** (49 texts, `host-rank.py`'s total), 6,107
do not. Reproduce: `tools/mali/deqp-host-measure.sh --out <dir>` at the tip,
then `host-rank.py <dir>`; the per-step columns below come from
`<dir>/measure.tsv` and the case lists of each note (sections "Method").

## 1. How to read the tables

* **First-refusal cases** are the must-pass cases whose first host refusal is
  the family's text (`host-rank.py`'s count) and which the note's step
  removes. The step of a case is its row in the note's own case list
  (`mali-ctrlres-lowering.md` and `mali-varyres-lowering.md` appendices) or the
  note's dEQP group pattern (the other notes), applied to `measure.tsv`.
* **`next_family`** is the measure's column: the refusal of the *other* stage
  of the same case (a case that loses its fragment refusal may still have a
  vertex one). `-` means the other stage is clean. A second refusal in the
  **same** stage cannot be seen before the first is lowered; each family's
  section says what its note expects there. **Net compiling, at most** is the
  first-refusal cases minus those with a `next_family`: an upper bound of new
  compiles, not of passes (no render on the host).
* Per-family totals equal `host-rank.py`'s count of the family's texts at the
  tip (section 9 checks them). Numbers of a note's own tip (`349f989f`,
  `e63ab28e`) are older: a step may have lost or gained cases since; the
  "Note" column says where that is so.

## 2. `ControlFlow` and `DiscardForm` (`mali-ctrlres-lowering.md`)

Texts: rank 12 `control flow (if, a loop, a return before the end` 104 and
rank 26 `a discard other than a highp fragment shader's ...` 20: **124**. The
note's own steps 2-5 and CR1 are train 5 (46 cases at its tip); cf-dead is
train 4 commit 1; the loops row belongs to the loop steps.

| Step | Refusal text (host-rank row) | dEQP groups (cases) | First-refusal cases | `next_family` (other stage) | Net compiling, at most | Note |
|---|---|---|--:|---|--:|---|
| cf-dead | ControlFlow / DiscardForm | random.conditionals 31, fragment_ops.interaction.basic_shader 8, random.all_features 3, discard.basic_never 1 ... | 52 | 367:CONTROL_FLOW 5, 367:FRAGCOLOR_LANE 2, 367:CONST_FOLD 1, 367:ARITH 1, constop 1 | 42 | cf-dead |
| CR step 2 | ControlFlow / DiscardForm | discard.basic_always 1, discard.basic_dynamic 1, discard.basic_uniform 1, discard.function_always 1 ... | 12 | - | 12 | disc-forms |
| CR step 3 | ControlFlow / DiscardForm | random.conditionals 6, fragment_ops.interaction.basic_shader 3, struct.local 2 | 11 | - | 11 | fs-select32 |
| CR1 | ControlFlow / DiscardForm | random.conditionals 6 | 6 | - | 6 | fs-nested-select |
| CR step 4 | ControlFlow / DiscardForm | random.conditionals 6, conditionals.if 3, algorithm.hsl_to_rgb_vertex 1 | 10 | 367:ARITH 1 | 9 | vs-nested-select |
| CR step 5 | ControlFlow / DiscardForm | conditionals.if 4, builtin_variable.frontfacing 1, operator.sequence 1, return.return_in_static_loop_dynamic_fragment 1 | 7 | - | 7 | fs-mask-logic |
| loops | ControlFlow / DiscardForm | loops.do_while_dynamic_iterations 6, loops.do_while_uniform_iterations 6, loops.for_dynamic_iterations 2, loops.for_uniform_iterations 2 ... | 24 | - | 24 | loop steps (not this note) |
| unlisted | ControlFlow / DiscardForm | functions.misc 1, random.conditionals 1 | 2 | - | 2 | not in the note (new at the tip) |
| **Total** | | | **124** | | **113** | |

Same-stage expectation of the note: steps 3, CR1 and 5 need the fragment
integer compares of `fsintres` / intval-rest first; step 4 needs intval-vs16
(done); `combined.66` meets Arithmetic. 10 cases of cf-dead have a
`next_family`; they stay refused after it. The two unlisted cases
(`functions.misc.argument_eval_order_2_fragment`,
`random.conditionals.combined.51`) have no step: new at this tip.

## 3. `FusedMultiplyAdd` (`mali-fmares-lowering.md`)

Text: rank 9, **116**, all vertex, all with a clean fragment stage.

| Step | Refusal text (host-rank row) | dEQP groups (cases) | First-refusal cases | `next_family` (other stage) | Net compiling, at most | Note |
|---|---|---|--:|---|--:|---|
| K4 | FusedMultiplyAdd (row 9) | constant_expressions.builtin_functions 7 | 7 | - | 7 | K4a |
| K5 | FusedMultiplyAdd (row 9) | operator.angle_and_trigonometry 32, random.trigonometric 32, random.all_features 2 | 66 | - | 66 | K5, fp32/fp16 trig |
| K6a | FusedMultiplyAdd (row 9) | matrix.mul 9 | 9 | - | 9 | const matrix column |
| K6b | FusedMultiplyAdd (row 9) | matrix.mul 9 | 9 | - | 9 | attribute matrix column |
| K6c | FusedMultiplyAdd (row 9) | matrix.mul 3, matrix.mul_assign 3 | 6 | - | 6 | attribute x uniform matrix |
| K7a | FusedMultiplyAdd (row 9) | operator.geometric 8, invariance.highp 3, invariance.lowp 3, invariance.mediump 3 | 17 | - | 17 | refract, invariance |
| K7b | FusedMultiplyAdd (row 9) | operator.geometric 2 | 2 | - | 2 | scalar reflect |
| **Total** | | | **116** | | **116** | |

K6 and K7 are half fp16 (lowp/mediump): a step that builds them at fp32 is
"compiled, not Mesa's" and must leave them refused (the note, 3.1). The
note's own forecast (K4 7, K5 66, K6 24, K7 19) matches the measure exactly;
what K5's 34 random cases meet next is not measurable.

## 4. `FsVaryingLoad` (`mali-varyres-lowering.md`)

Texts: rank 7 (132) and rank 39 (3, the same text cut differently): **135**
(the note counted 124 at `349f989f`; 11 cases are new, listed as `unlisted`).

| Step | Refusal text (host-rank row) | dEQP groups (cases) | First-refusal cases | `next_family` (other stage) | Net compiling, at most | Note |
|---|---|---|--:|---|--:|---|
| VR1a | FsVaryingLoad (rows 7 and 39) | operator.binary_operator 48, operator.common_functions 6 | 54 | - | 54 | varyres |
| VR1b | FsVaryingLoad (rows 7 and 39) | operator.binary_operator 16 | 16 | - | 16 | varyres |
| VR1c | FsVaryingLoad (rows 7 and 39) | operator.common_functions 6 | 6 | - | 6 | varyres |
| VR2 | FsVaryingLoad (rows 7 and 39) | random.swizzle 1, return.conditional_return_always_fragment 1, return.conditional_return_never_fragment 1 | 3 | - | 3 | varyres |
| varyload-lower-1 | FsVaryingLoad (rows 7 and 39) | random.basic_expression 8, operator.geometric 6, operator.unary_operator 6, indexing.varying_array 4 ... | 33 | - | 33 | train 3c, existing |
| VR3 | FsVaryingLoad (rows 7 and 39) | random.basic_expression 4, random.scalar_conversion 3, random.swizzle 3, random.comparison_ops 1 ... | 12 | - | 12 | fix before or with varyload-lower-1 |
| unlisted | FsVaryingLoad (rows 7 and 39) | operator.common_functions 2, operator.geometric 2, random.basic_expression 2, random.scalar_conversion 2 ... | 11 | - | 11 | not in the note (new at the tip) |
| **Total** | | | **135** | | **135** | |

Note's own same-stage forecast (not measurable here): `varyload-lower-1`
moves 33, 20 of them to Mesa's words, 13 to the next text; VR1's `div` and
integer operands probably meet Arithmetic or IntValue next (16 + 32 cases).
The text falls under 100 once `varyload-lower-1` lands (135 - 33 = 102: not
quite; with VR3's 12 it is 90) and VR1's 76 take it to the `unlisted` 11.

## 5. `LoopVertex` (`mali-vsloop-lowering.md`)

Text: rank 8 `a loop in a vertex shader`, **117** (the note counted 179 at
`e63ab28e`: V1's 62 cases are gone from the host's first refusals, V1 having
reached the tip; its 2 `return_in_*` cases are still refused).

| Step | Refusal text (host-rank row) | dEQP groups (cases) | First-refusal cases | `next_family` (other stage) | Net compiling, at most | Note |
|---|---|---|--:|---|--:|---|
| V1 (2 of its table row left) | LoopVertex (row 8) | return.return_in_dynamic_loop_always_vertex 1, return.return_in_static_loop_dynamic_vertex 1 | 2 | - | 2 | landed otherwise: 62 cases fewer than the 179 |
| V2 | LoopVertex | - | 0 | - | 0 | compiles already |
| V3 | LoopVertex | loops.do_while_dynamic_iterations 6, loops.do_while_uniform_iterations 6, loops.for_dynamic_iterations 6, loops.for_uniform_iterations 6 ... | 36 | - | 36 | uniform 18 / dynamic 18 |
| V4 | LoopVertex | loops.do_while_dynamic_iterations 1, loops.do_while_uniform_iterations 1, loops.for_dynamic_iterations 1, loops.for_uniform_iterations 1 ... | 8 | - | 8 |  |
| V5 | LoopVertex | loops.do_while_dynamic_iterations 4, loops.do_while_uniform_iterations 4, loops.for_dynamic_iterations 4, loops.for_uniform_iterations 4 ... | 25 | - | 25 | note: 16 + 8 hidden |
| V6 | LoopVertex | indexing.vector_subscript 18 | 18 | - | 18 | all NotSupported |
| V7 | LoopVertex | functions.control_flow 2, struct.local 1, struct.uniform 1 | 4 | - | 4 |  |
| (no step) | LoopVertex | indexing.tmp_array 4, indexing.matrix_subscript 3, indexing.vector_subscript 3, loops.do_while_dynamic_iterations 2 ... | 24 | - | 24 | shapes section 2 does not table (sequence, function_call_inout, dynamic write/read loops, struct.local) |
| **Total** | | | **117** | | **117** | |

The note's own forecast of the byte-equal outcome (V3 18 uniform, V4/V5/V7 not
measured, V6 0 until constprod K2-K5) stands; `next_family` is clean for all
117, so every case's next refusal, if any, is in the vertex stage.
`V6` cases are NotSupported by the board, so they add no board failures to
the count.

## 6. `VaryingDuplicate`, `AttributeNumbering`, `LinkedVertexNotLowered` (`mali-varydup-lowering.md`)

Texts: rank 18 (50), rank 29 (12), rank 33 (8): **70**, the note's 70
exactly (61 Fail / 9 NS by the note's board status).

| Step | Refusal text (host-rank row) | dEQP groups (cases) | First-refusal cases | `next_family` (other stage) | Net compiling, at most | Note |
|---|---|---|--:|---|--:|---|
| VD1 swz_mixed | VaryingDuplicate (row 18) | swizzles.vector_swizzles 33 | 33 | - | 33 |  |
| VD1 prec_mixed | VaryingDuplicate | linkage.varying_differing_precision_3 1 | 1 | - | 1 |  |
| VD2 | VaryingDuplicate | conversions.scalar_to_matrix 6 | 6 | - | 6 |  |
| VD3 | VaryingDuplicate | indexing.vector_subscript 9 | 9 | - | 9 |  |
| VD4 | VaryingDuplicate | random.conditionals 1 | 1 | - | 1 |  |
| AN1 | AttributeNumbering (row 29) | random.scalar_conversion 5, random.basic_expression 3, random.conditionals 3, random.swizzle 1 | 12 | - | 12 |  |
| LV1 | LinkedVertexNotLowered (row 33) | attribute_location.bind_aliasing.cond_float 1, attribute_location.bind_aliasing.cond_mat2 1, attribute_location.bind_aliasing.cond_mat3 1, attribute_location.bind_aliasing.cond_mat4 1 ... | 8 | - | 8 |  |
| **Total** | | | **70** | | **70** | |

Rank 28 (`a Mali link whose stages place a varying at different offsets`, 15)
and rank 35 (`Defect(Encode)`, 7 with one `IrIndex`) are not this note's texts (the note's `bind`
follow-up).

## 7. `gl_FragColor` lane residue (`mali-fclres-lowering.md`)

Text: rank 2, **1,066**, all with a clean vertex stage (`next_family` empty).
The note's steps are shapes of one shader, and the host measure does not
record the refusing site (the note instrumented the compiler for that: a
compiler change, outside this item). The per-step column is therefore the
note's own design count at `e63ab28e` (HOST-ONLY first refusals, the 943 of
its section 4); the measured column is what this measure can give: the
mechanism-C cases (all `uniform_api`, with `info_query`) at the tip, and the other cases by dEQP
group.

| Step | Shapes | Refusal text | dEQP groups | Note's cases (`e63ab28e`) | Measured at the tip | Next refusal expected (the note) |
|---|---|---|---|--:|--:|---|
| F2C (`fclane-lower-3`, not this note's) | S3, S4, S5, S9 | gl_FragColor lane | uniform_api.value 430, info_query 59, uniform_api.random 30 | 428 | **519** (all `uniform_api`; 93 more than the note's 428: the mechanism-C shaders now first meet this text) | the intval masks (schedule R1 steps 1-2) |
| R1 | S6a, S6b, S6c | gl_FragColor lane | shaders.operator 116, shaders.random 41 | 157 | (shaders: see below) | ARITH for 17 (`Fexp2`, `mod`, `Frcp`, `Frsq`) |
| R2 | S1 | gl_FragColor lane | shaders.operator 105, indexing 26, random 5, struct 4, matrix 4 | 145 | (shaders: see below) | ARITH for `mix`/`smoothstep`/`reflect`/`distance` (15) |
| R3 | S8 | gl_FragColor lane | shaders.operator 29, random 10, matrix 4 | 43 | (shaders: see below) | ARITH for `Fexp2`/`Flog2` (6) |
| R4 | S2, S11b, S14a | gl_FragColor lane / link | shaders.matrix 34 + 7 + 12, random 3 | 57 | (shaders: see below) | VaryingForm / varylink |
| R5 | S11a | gl_FragColor lane | shaders.matrix.mul 15, mul_assign 2 | 17 | (shaders: see below) | none known |
| R6 | S11c, S13, S14b | gl_FragColor lane | shaders.random 18, struct 4, ... | 25 | (shaders: see below) | intval for `I2f` of int expressions |
| (left) | S7, S11d, S10, S12, `Undef` | gl_FragColor lane | operator, random, matrix | 71 | (shaders: see below) | |
| | | | | **943** | **1,066** | |

The non-`uniform_api` cases at the tip are **547** (R1-R6 and left are 515
in the note: the host case list here is the T6's four slices, the note's the
G310's six, and trains 2 and 3a moved cases between them). By dEQP group
(measured): operator.binary_operator 116, operator.common_functions 102, operator.unary_operator 40, random.basic_expression 39, matrix.mul 35, random.scalar_conversion 22, operator.sequence 15, random.swizzle 14, operator.geometric 13, random.comparison_ops 13, indexing.matrix_subscript 12, indexing.vector_subscript 12, operator.exponential 11, random.conditionals 10, struct.local 9, matrix.add 7, matrix.sub 7, random.texture 7, matrix.div 6, operator.angle_and_trigonometry 6, random.exponential 6, fragment_ops.interaction.basic_shader 5, matrix.mul_assign 4, matrix.add_assign 3, matrix.matrixcompmult 3, matrix.sub_assign 3, struct.uniform 3, constant_expressions.operators 2, matrix.div_assign 2, matrix.negation 2, matrix.post_decrement 2, matrix.post_increment 2, matrix.pre_decrement 2, matrix.pre_increment 2, matrix.unary_addition 2, random.trigonometric 2, functions.overloading 1, indexing.varying_array 1, linkage.uniform_struct_partial_int_float 1, linkage.uniform_struct_partial_ivec2_ivec2 1, linkage.uniform_struct_partial_vec2_int 1, random.all_features 1. A case-by-case split into R1..R6 needs the refusing site
of each program; that is the instrument of the note's section 1, left to the
first R-step's own session (`next_family` is empty for all 1,066).

## 8. Train 4 steps (`mali-train4-refs.md`)

The note lists references, not cases; each step lifts a refusal text that
other steps also lift. The count below is the **measured first-refusal count of
the text the step lifts** at the tip (a shared bucket, not a per-step
forecast), or the per-step count from sections 2-3 where one exists. The
per-step design forecasts are those of `mali-lowering-schedule.md` 5.5a.

| Commit | Step | Text lifted (host-rank row) | Cases at the tip | Per-step count |
|--:|---|---|--:|---|
| 1 | cf-dead | `ControlFlow` / `DiscardForm` (12, 26) | 124 | **52** (section 2), 10 with a `next_family` |
| 2 | reordered lanes | none described | 0 | not countable (`cfdead-refs`) |
| 3 | audit F1 (+ D1) | no refusal: wrong words of shaders that compile | 0 | none first-refusal (schedule est. 228 + 13 cases compile with wrong words) |
| 4 | load_mat3 | `Defect(IrIndex)` (19) | 48 | shared with commit 6; not split at the tip |
| 5 | fix C | `Defect(LaneCycle)` (30) | 11 | **11** |
| 6 | mat4_pair_unread | `Defect(IrIndex)` (19) | 48 | shared with commit 4 |
| 7 | step 4a's pair trees, D1 pair residue | `FsOperandForm` (5, 34), `Arithmetic` (1) | 196 + 1,104 | shared; arithmetic split is `arithres-refs`' |
| 8 | highp fragment shapes | `MixedPrecision` (13) | 84 | shared with `mixres-refs` |
| 9 | K2 | `ArithConstant` (4, 11) | 255 vs + 105 fs = 360 | shared with K1/K3 (`vsconstprod-design`) |
| 10 | K4 | `FusedMultiplyAdd` (9) | 116 | **7** (section 3) |
| 11 | K5 | `FusedMultiplyAdd` (9) | 116 | **66** (section 3) |
| 12 | T1 | `TexCoord` (6) | 177 | shared with `texcoord-design`; schedule T1 forecast 104 |
| 13-15 | loops A0 .. LS2-vs | `LoopMediump` (16), loop forms (25, 31), `LoopVertex` (8), ctrl loops | 53 + 21 + 10 + 117 + 24 = 225 | vs **117** (section 5, V1 gone); fs: ctrl `loops` **24** (section 2); the other fs rows by their own notes |

K6 and K7 (not train 4 commits) are 33 cases in section 3.

## 9. Totals against `host-rank.py`

| Family | Texts (rank: count) | Sum | Section |
|---|---|--:|---|
| ControlFlow + DiscardForm | 12: 104, 26: 20 | 124 | 124 (table) |
| FusedMultiplyAdd | 9: 116 | 116 | 116 |
| FsVaryingLoad | 7: 132, 39: 3 | 135 | 135 |
| LoopVertex | 8: 117 | 117 | 117 |
| VaryingDuplicate + AttributeNumbering + LinkedVertexNotLowered | 18: 50, 29: 12, 33: 8 | 70 | 70 |
| gl_FragColor lane | 2: 1066 | 1,066 | 1,066 |

The tables' totals are these sums; every case of a family's texts is in one
row (no case is dropped; the `unlisted` and `(no step)` rows hold what the
note's step list does not name).

## 10. Order the forecast suggests (for `schedule-refresh-3` / `-4`)

* Largest first-refusal blocks per step: F2C 519 (waits for intval masks),
  R1-R6 547 together, VD1 34, K5 66, VR1a 54, cf-dead 52, V3 36.
* Under 100 per family on its own: `FusedMultiplyAdd` (116, but K5 alone is
  66), `FsVaryingLoad` after `varyload-lower-1` and VR3, `LoopVertex` after
  V3, `ControlFlow` after cf-dead (124 - 52 = 72).
* Every `next_family` is empty except cf-dead (10), step 4 (1): the vertex or
  fragment partner stage is not what holds these cases back.
