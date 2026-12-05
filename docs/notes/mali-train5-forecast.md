<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall): host forecast of the train 5 / residue lowering steps, per step, at `d207ede50`

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01861b0e3ef3c387027a9791e6d065f900c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #387 item `train5-forecast` (ROADMAP stage 5, issue #7). For each step
of the merged residue designs ([`mali-fclres-lowering.md`](mali-fclres-lowering.md),
[`mali-ctrlres-lowering.md`](mali-ctrlres-lowering.md),
[`mali-fmares-lowering.md`](mali-fmares-lowering.md),
[`mali-varyres-lowering.md`](mali-varyres-lowering.md),
[`mali-varydup-lowering.md`](mali-varydup-lowering.md),
[`mali-vsloop-lowering.md`](mali-vsloop-lowering.md) and
[`mali-train4-refs.md`](mali-train4-refs.md)) this note gives the must-pass
dEQP-GLES2 cases whose **first** host refusal the step removes, the dEQP
groups, and a net forecast. **HOST-ONLY**: compile and link outcomes of
`deqp-gles2` against the Mali C pair, never a render verdict. No compiler
change is part of this item. The G310 needs no separate count: its shader
words are the G610's ([`mali-g310-vs-g610.md`](mali-g310-vs-g610.md)).

**Tip: `d207ede50cff39b080c0df1b73de275ac38036b9`** (the integration tip,
2026-11-29). It builds as committed (the duplicate `vivante-st` key of
earlier tips is gone).

## 1. How it was measured

- `tools/mali/deqp-host-measure.sh --out <dir> --jobs 3 --chunk 100` (build,
  then `--stage run`, then `--stage extract`), the script's default case
  list: the 10,597 board-refused cases of the slices
  `tools/cts/log/2026-11-15-t6-gles2-S{1..4}-37305608`. CTS
  `93bca01861b0e3ef3c387027a9791e6d065f900c`, the script's own prepared tree
  (`$CONNECTED_DEPS_DIR/VK-GL-CTS-host`, `external/fetch_sources.py`,
  `tools/cts/cts-yakogl-target.patch`). All 10,597 began, 106 chunk
  processes exited 1 (dEQP's "not every case passed"), **none crashed**.
- `python3 -I tools/mali/host-rank.py <dir>`: **4,489** must-pass cases carry
  a host first refusal (49 texts; 6,108 have none: not passes, the host reads
  black). The per-family totals below are host-rank's per-text counts at this
  tip; where host-rank prints one `MaliError` text in two cut forms, both rows
  are added (`FsVaryingLoad` 132 + 3, `Defect(IrIndex)` 48 fs + 1 vs).
- **Step of a case.** ctrlres and varyres: the note's appendix (every case
  named). fmares, varydup, vsloop and train4-refs: the note's case lists and
  case-name patterns (section 2 of each). fclres names no cases, only shapes
  and refusal sites, so its sites were measured again: a scratch copy of the
  tip (a `git worktree` in `$TMPDIR`, never committed; `git diff src` here is
  empty) printed `line!()` at every `Err(MaliError::ColourForm)` of
  `nir_fs.rs` and, at the three sites that fire most, the operands
  (`alu_of`, `input_lane`); each of the 1,066 cases' programs (the measure's
  `programs/`) went through `tests/mali_ref::compile_pair`. All 1,066
  reproduce the text and each fires exactly one site. Section 2.1 gives the
  site-to-shape rule.
- **Net forecast.** `measure.tsv`'s `next_family` is the *partner* shader's
  own refusal (the other stage, compiled before the link). A case with one
  there stops at it after the step; the net column is the first-refusal
  cases without one. A later refusal in the *same* stage cannot be seen
  before the step exists, so the net column is an upper bound of new
  compiles, not of passes (each design's own "next refusal expected" column
  still applies).

## 2. Per family

### 2.1 `ColourForm` (fclres): 1,066 at `d207ede50`

Text: "a gl_FragColor lane other than the varying's own lane or a constant".
All fragment stage. `next_family` is empty for all 1,066.

Site-to-shape rule (lines of `nir_fs.rs` at `d207ede50`, the note's lines at
`1e1380b1` in brackets): `:11583` [11057], `vectorise`'s two load lanes that
are no pair: S1 when both lanes are of one load, else S2/S14a. `:11705`
[11179], `vectorise`'s final arm: a compare/`Bcsel` operand is S4; `Undef`
beside an `Ffma` S11a; a constant beside a computed lane S6 (S6a in
`shaders.operator`, else S6b/c); `I2f` beside another operand S11c; the same
one-lane op on both halves S8; two input lanes S11b; the two lanes of one
two-lane node S7; the rest S11d. `:12676` [12053], `lane_tree`'s last arm:
`B2f`/`Bcsel`/compare/`Iand` is S3/S5/S9, `I2f` S10, `F2f16` S12.
`:13300` [12641], `select`'s `conv_form`: S13/S14b. `:2509`: `Undef`.

| Step | Shapes | dEQP groups | First-refusal cases (Fail / NS) | Next (other stage) | Net forecast |
|---|---|---|--:|---|--:|
| R1 | S6a 124, S6b/c 45 | shaders.operator 124, shaders.random 45 | 169 (169 / 0) | - | 169 |
| R2 | S1 | shaders.operator 107, indexing 25, random 13, matrix 12 | 162 (158 / 4) | - | 162 |
| F2C (`fclane-lower-3`, mechanism C) | S4 135 (`:11705`), S3/S5/S9 390 (`:12676`) | uniform_api.value 430, info_query 59, random 30, shaders.operator 4 | 525 (525 / 0) | - | 525 |
| R3 | S8 | shaders.operator 38, random 10, matrix 4 | 52 (52 / 0) | - | 52 |
| R4 | S2/S14a 38, S11b 7 | shaders.matrix 41, random 3, fragment_ops.interaction 1 | 45 (45 / 0) | - | 45 |
| R5 | S11a | shaders.matrix 17 | 17 (17 / 0) | - | 17 |
| R6 | S11c 7, S13/S14b 18 | shaders.random 16, matrix 4, struct 4, fragment_ops.interaction 1 | 25 (25 / 0) | - | 25 |
| (left) S7 | fclane E / arith | shaders.operator 28 | 28 | - | - |
| (left) S11d | | random 17, matrix 4, struct 4, interaction 1 | 26 (25 / 1) | - | - |
| (left) S10 | intval | random 6, linkage 3, interaction 1 | 10 | - | - |
| (left) S12 | | random 3, operator 2 | 5 | - | - |
| (left) `Undef`, `:1992` (`Fs::op`) | | random 1, functions 1 | 2 | - | - |
| **Total** | | | **1,066** (= host-rank) | | |

Against the note's 943 (G310 slices, `1e1380b1`): F2C grew 428 to 525
(uniform_api inflow), R1 157 to 169, R2 145 to 162; R3 43 to 52; R4 57 to 45;
R5 and R6 are unchanged.

### 2.2 `ControlFlow` and `DiscardForm` (ctrlres): 103 + 20 = 123

Texts: "control flow (if, a loop, a return before the end) ..." and "a
discard other than a highp fragment shader's `if (a < b) discard;` ...".

| Step | dEQP groups | First-refusal cases | Next (other stage) | Net forecast |
|---|---|--:|---|--:|
| cf-dead (train 4 commit 1) | shaders.random 34, fragment_ops.interaction 8, discard 5, linkage 3, operator 1 | 51 | `367:CONTROL_FLOW` 4, `367:FRAGCOLOR_LANE` 2, `367:CONST_FOLD` 1, `367:ARITH` 1, `constop` 1 | 42 |
| 2 disc-forms | shaders.discard 12 | 12 | - | 12 |
| 3 fs-select32 | random 6, fragment_ops.interaction 3, struct 2 | 11 | - | 11 |
| CR1 fs-nested-select | random 6 | 6 | - | 6 |
| 4 vs-nested-select | random 6, conditionals 3, algorithm 1 | 10 | `367:ARITH` 1 (`combined.66`) | 9 |
| 5 fs-mask-logic | conditionals 4, builtin_variable 1, operator 1, return 1 | 7 | - | 7 |
| loops (train 4 loop steps) | shaders.loops 20, discard 3, struct 1 | 24 (all NS) | - | 24 |
| (no step: new inflow) | `shaders.functions.misc.argument_eval_order_2_fragment`, `shaders.random.conditionals.combined.51` | 2 | - | - |
| **Total** | | **123** (= 103 + 20) | | |

Of the note's 122 cases, 121 are here in their steps; `shaders.linkage.varying_4`
(cf-dead) has no host refusal at this tip. The two inflow cases are fragment
`ControlFlow`, Fail on the board.

### 2.3 `FusedMultiplyAdd` (fmares): 116

Text: "a fused multiply-add other than a matrix product's (a built-in
function's) ...". All vertex, all Fail; `next_family` empty for all 116.

| Step | dEQP groups | First-refusal cases | Net forecast |
|---|---|--:|--:|
| K4 (train 4 commit 10) | constant_expressions.builtin_functions.common.mod_*_vertex 7 | 7 | 7 |
| K5 (train 4 commit 11) | shaders.random 34 (trigonometric 32, all_features 2), operator.angle_and_trigonometry 32 | 66 | 66 |
| K6a | matrix.mul.const_* 9 | 9 | 9 |
| K6b | matrix.mul.dynamic_*_vec* 9 | 9 | 9 |
| K6c | matrix.mul.dynamic_highp_mat*_mat* 3, mul_assign 3 | 6 | 6 |
| K7a | invariance 9, operator.geometric.refract 8 | 17 | 17 |
| K7b | operator.geometric.reflect.*_float_vertex 2 | 2 | 2 |
| **Total** | | **116** (= host-rank) | |

Unchanged since `349f989f`. The note's own forecast (the 34 random K5 cases
meet a vertex text next, the 9 invariance cases not forecast) is a
same-stage refusal the host cannot see yet.

### 2.4 `FsVaryingLoad` (varyres): 135

Text: "a fragment varying load or conversion of a form no reference draws ...".
All fragment, all Fail; `next_family` empty for all 135.

| Step | dEQP groups | First-refusal cases | Net forecast |
|---|---|--:|--:|
| varyload-lower-1 (train 3c) | operator 14, random 13, indexing 4, interaction 1 | 33 | 33 (the note: 20 byte-equal, 13 to `MixedPrecision` 9, link offsets 3, `ColourForm` 1) |
| VR3 | random 12 | 12 | 12 |
| VR1a | operator 54 | 54 | 54 |
| VR1b | operator 16 | 16 | 16 |
| VR1c | operator 6 | 6 | 6 |
| VR2 | return 2, random 1 | 3 | 3 |
| (no step: new inflow) | `operator.common_functions.step.highp_float_vec{2,3}`, `operator.geometric.refract.highp_vec{2,3}_float`, `random.basic_expression.{combined.30,vertex.18}`, `random.comparison_ops.fragment.0`, `random.conditionals.combined.75`, `random.scalar_conversion.{combined,fragment}.0`, `random.swizzle.vertex.27` | 11 | - |
| **Total** | | **135** (= host-rank 132 + 3) | |

The note's 124 cases are all still here, in their steps; 11 are new.

### 2.5 `VaryingDuplicate`, `AttributeNumbering`, `LinkedVertexNotLowered` (varydup): 50 + 12 + 8 = 70

`next_family` empty for all 70.

| Step | Text | dEQP groups | First-refusal cases | Net forecast |
|---|---|---|--:|--:|
| VD1 | VaryingDuplicate | shaders.swizzles 33, linkage 1 | 34 | 34 |
| VD2 | VaryingDuplicate | conversions.scalar_to_matrix 6 | 6 | 6 |
| AN1 | AttributeNumbering | shaders.random 12 | 12 | 12 |
| VD3 | VaryingDuplicate | indexing.vector_subscript 9 (NS) | 9 | 9 |
| VD4 | VaryingDuplicate | random.conditionals.combined.85 | 1 | 1 |
| LV1 | LinkedVertexNotLowered | attribute_location.bind_aliasing 8 | 8 | 8 |
| **Total** | | | **70** (= 50 + 12 + 8) | |

Unchanged since `349f989f`.

### 2.6 `LoopVertex` (vsloop): 117

Text: "a loop in a vertex shader". All vertex; `next_family` empty for all 117.
V1 (plan #402 `lower-vsloop`) has landed: of its 77 lines only V1a's two
are left.

| Step | dEQP groups | First-refusal cases (Fail / NS) | Net forecast |
|---|---|--:|--:|
| V1 | - (landed) | 0 | - |
| V1a (+ V1b) | return.return_in_{static_loop_dynamic,dynamic_loop_always}_vertex 2 | 2 | 2 (V1b's six `unconditional_break_vertex` cases have no host refusal at this tip; whether their words are Mesa's is V1b's byte-compare, not measured here) |
| V2 | - (compiles) | 0 | - |
| V3 | loops.*_{uniform,dynamic}_iterations 36 | 36 | 36 |
| V4 | loops 6 (`mixed_break_continue`), return 2 | 8 | 8 |
| V5 | loops 24 (`nested*`, the 8 dynamic `for`/`while` included) | 24 | 24 |
| V6 | indexing.vector_subscript 18 (NS) | 18 | 18 |
| V7 | functions.control_flow 2, struct.uniform 1 | 3 | 3 |
| (no step: T6 cases the G310-based note does not list) | loops.*_{uniform,dynamic}_iterations.{sequence,function_call_inout}_vertex 12; indexing.{matrix_subscript.mat{2,3,4}_dynamic_write,tmp_array.{float,vec2,vec3,vec4}_dynamic_write}_dynamic_loop_read_vertex 7, indexing.vector_subscript.vec{2,3,4}_dynamic_subscript_write_dynamic_loop_subscript_read_vertex 3; struct.local.{dynamic_loop_assignment,dynamic_loop_nested_struct_array,dynamic_loop_struct_array,nested_dynamic_loop_assignment}_vertex 4 | 26 (all NS) | - |
| **Total** | | **117** (= host-rank) | |

The 26 are NotSupported on the board and kept loops in Mesa's terms (the
idxloc and loops2 designs name their shapes); they need a step of their own
or a place in V3/V6.

### 2.7 train4-refs: `Defect(IrIndex)` 49, and the other train 4 commits

The note's one gap is commit 4 (load_mat3, `mali-highpfs-lowering.md` L3,
the 18 cases of `mali-deqp-irindex.md`'s list). Text: "Valhall back end
defect: an invariant of the pipeline did not hold (IrIndex)". `next_family`
empty for all 49.

| Commit / step | Text | dEQP groups | First-refusal cases | Net forecast |
|---|---|---|--:|--:|
| 4 load_mat3 | Defect(IrIndex) | conversions 16 (matrix_combine 7, matrix_to_matrix 6, scalar_to_matrix 3), functions.datatypes 1, linkage 1 | 18 | 18 |
| 6 mat4_pair_unread (by case name `matrix.*.dynamic_{lowp,mediump}_mat4*`; site not probed) | Defect(IrIndex) | shaders.matrix 24 | 24 | 24 |
| (no train 4 commit) | Defect(IrIndex) | discard.{function_,}static_loop_texture 2, operator.bool_compare.not.bvec{3,4} 2, random.scalar_conversion.{combined,fragment}.56 2, uniform_api.random.99 (vs) 1 | 7 | - |
| **Total IrIndex** | | | **49** (= host-rank 48 + 1) | |

The other commits of the note's section 4 act on texts their own designs
count; this measure gives the text totals, not a split per commit:
commit 1 cf-dead 51 of `ControlFlow`/`DiscardForm` (2.2); commit 5 fix C is
`Defect(LaneCycle)` **11**; commits 10 and 11 are fmares' K4 **7** and K5
**66** (2.3); commit 12 T1 is a part of `TexCoord` **177**; commits 13-15
(loops) hold `LoopMediump` **53**, `LoopForm` **21**, `GuardMediump` **10**
and ctrlres' loops row **24**; commits 3 (audit F1/D1), 7 (pair trees), 8
(highp fragment) and 9 (K2) are spread over `Arithmetic` 1,104, `ColourForm`
1,066 and `ArithConstant` 255 + 105 and are not split here.

## 3. Summary

| Family | host-rank total at `d207ede50` | In a listed step | Net forecast of the steps | No step |
|---|--:|--:|--:|--:|
| ColourForm (fclres R1-R6 + F2C) | 1,066 | 995 | 995 | 71 (left) |
| ControlFlow + DiscardForm (ctrlres) | 123 | 121 | 111 | 2 |
| FusedMultiplyAdd (fmares) | 116 | 116 | 116 | 0 |
| FsVaryingLoad (varyres) | 135 | 124 | 124 | 11 |
| VaryingDuplicate + AttributeNumbering + LinkedVertexNotLowered (varydup) | 70 | 70 | 70 | 0 |
| LoopVertex (vsloop) | 117 | 91 | 91 | 26 |
| Defect(IrIndex) (train4-refs commits 4, 6) | 49 | 42 | 42 | 7 |

The steps at or above 100 first-refusal cases are F2C (525), R1 (169) and R2
(162); every other step is below the line on its own.

## 4. Reproducing

```sh
tools/mali/deqp-host-measure.sh --out "$PWD/build/measure" --jobs 3 --chunk 100
python3 -I tools/mali/host-rank.py build/measure
awk -F'\t' '$5 != "" && $8 ~ /gl_FragColor lane other/' build/measure/measure.tsv   # the 1,066
```

The fclres site probe is section 1's scratch instrument (an
`eprintln!("CF@{}", line!())` before each `Err(MaliError::ColourForm)` and
the operands at `:11583`, `:11705`, `:12676`), run through
`tests/mali_ref::compile_pair`; it must not be committed. The site lines move
as `nir_fs.rs` changes: map them by function, not by number.
