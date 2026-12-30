<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali `VaryingForm`, `VaryingNotFromAttribute` and `PositionLane` residue: the 59 first-refusal cases at `7183f671`, steps PV1-PV6 and P5

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01861b0e3ef3c387027a9791e6d065f900c`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Date 2026-11-28. Plan #387 item `posvaryres-refs` (stage 5, issue #7; NanoPC-T6
Mali-G610, and the Verdin iMX95 Mali-G310, whose words are the G610's,
`mali-g310-vs-g610.md`). It adds 54 Mesa 26.2.1 references
(`tools/mali/testdata/deqp_posvaryres_*`) and `tests/mali_deqp_d/mali_deqp_posvaryres.rs`.
It changes no code. **HOST-ONLY**: compile and link outcomes, nothing ran on a
board; the board status quoted is the NanoPC-T6's at `37305608` (the slices).

Section 19.1 of `mali-deqp-families.md` gives, at `e9033663`, `VaryingForm`
52, `VaryingNotFromAttribute` 35 and `PositionLane` 3. Their design is
[`mali-posvary-lowering.md`](mali-posvary-lowering.md) (steps P1 to P5, counts
from before trains 1 and 2). This note measures the three texts again, names
the refusing site of every case and maps each case to a step.

## 1. Measure

- Tip: the integration tip **`7183f6713b44ec9863b28a8a72db9645656465f3`**.
- `tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --out build/measure --jobs 3 --chunk 100`,
  CTS `93bca01861b0e3ef3c387027a9791e6d065f900c` (the script prepared the
  tree: fetched at that commit, `external/fetch_sources.py`,
  `tools/cts/cts-yakogl-target.patch`), the 10,597 cases of the slices
  `2026-11-15-t6-gles2-S{1..4}-37305608`.
- All 10,597 began, 106 chunk processes exited 1, none crashed. 4,490 cases
  still meet a compile or link refusal (1,393 vertex, 3,082 fragment, 15
  link; 3,998 Fail and 492 NotSupported on the board).
- **59 cases have one of the three texts as their first refusal**, all in the
  vertex shader:

| Text (`MaliError`) | Cases | Board Fail / NS | At `e9033663` | dEQP groups |
|---|--:|---|--:|---|
| `VaryingForm` ("a varying lane left unwritten") | 52 | 2 / 50 | 52 | `shaders.indexing` 49 (`varying_array` 16, `tmp_array` 12, `vector_subscript` 12, `matrix_subscript` 9), `shaders.struct` 3 |
| `VaryingNotFromAttribute` ("a varying lane computed from no attribute ...") | 4 | 3 / 1 | 35 | `shaders.random` 3, `shaders.indexing.tmp_array` 1 |
| `PositionLane` ("a gl_Position lane left unwritten") | 3 | 0 / 3 | 3 | `shaders.indexing.vector_subscript` 3 |
| Total | 59 | 5 / 54 | 90 | |

  None of the three is at the plan's 100 line. 54 of the 59 are NotSupported
  on the board: dEQP reports a refused compile of these optional-indexing
  shaders as NotSupported, so a lowered case turns NotSupported into a
  result, not a Fail into a Pass.
- Refusing site: a scratch copy of the tip (never committed) printed the
  line at each construction of the three errors in
  `src/shaderc/online/mali/{nir.rs,nir_fs.rs,mod.rs,motion.rs}`. It then
  compiled each case's program pair from `programs.tsv` (one per case)
  through `tests/mali_ref`'s `compile_pair`. All 59 were refused there too,
  each with the same text. Lines are those of `7183f671`; they drift.

| Site | What it refuses | Cases |
|---|---|--:|
| `nir.rs:8693`, the varying layout: a stored lane is `Val::Undef` | a lane of a local written only through a store the walk does not follow | 52 (`VaryingForm`) |
| `nir.rs:2299`, `alu_sized`: an operand is `Val::Undef` (`Fmul [Undef, 1.0]`, the `dot` with `vec3(1.0)`) | the same undef local read whole by `dot` before it reaches a varying | 3 (`PositionLane`) |
| `nir.rs:8766`, `const_flat && ` a lane that is not flat | a kept-flat constant lane beside an interpolated lane, in the stand-alone compile | 2 (`VaryingNotFromAttribute`) |
| `mod.rs:2180` (`vs_constants`: `consts.full()`), then `nir.rs:8718` (a constant lane that is not kept) | more constant varying lanes than `link::MAX_CONSTS` (16) | 1 (`VaryingNotFromAttribute`) |
| `nir.rs:8742`, the arm "no attribute behind it (a phi of uniforms)" | `deqp_posvary_loop_phi_array` | 1 (`VaryingNotFromAttribute`) |
| `nir.rs:8605`, `:8675`, `:8718` alone, `motion.rs:216`, `:225`, `nir_fs.rs:10508` | | 0 |

`nir.rs:8605` is the only site that is about `gl_Position`; no case reaches
it. The `PositionLane` text of the 3 cases is misnamed, as
`mali-posvary-lowering.md` section 5 found for `fract`.

## 2. What the posvary steps left

`tests/mali_deqp_d/mali_deqp_posvary.rs` at this tip: 12 of the 18 `deqp_posvary_*`
references are byte-equal (P1's three `unwritten_*`, P2's six `fract_*`, P4's
`tex_uniform_w*` and `flat_lane_vec4_v86`). Five more have a vertex shader
that compiles and a fragment shader refused alone with another text
(`flat_sep_rnd13`, `flat_sep_kau_bs26`, `flat_sep_vec4_bs51`,
`flat_lane_vec4_c30`, `unwritten_declared_dead_read`). So P1 to P4 are in the
tree, and of the P steps **only P5 (`loop_phi_array`, 1 case) is still a first
refusal of these texts**. `VaryingNotFromAttribute` fell from 35 at
`e9033663` to 4.

The other 58 cases are not posvary shapes. 53 of them are
`mali-vsunif-lowering.md`'s V2 (VT2 in `mali-lowering-schedule.md` 5), "stores
at a run-time index", which came out from behind the vertex `UniformType`
text with train 3b and which that note left refused (its section 8). VT2 has
four references and counted 50 cases; the measure gives 55 with the three
`dot` reads and two more struct loops, in four mechanisms (PV1 to PV4). The
last 3 are random programs with two mechanisms of their own (PV5, PV6).

## 3. Steps

| Step | Mechanism (one line) | Site | Cases (Fail / NS) | dEQP groups | References (`deqp_`) | Needs |
|---|---|---|--:|---|---|---|
| **PV1** | `tmp[ui_k] = x` into a local **vector**: per component `bcsel(index == c, x, old)`. `ICMP_OR.u32.eq.m1` of the int FAU word against a byte immediate per component, masks paired with `MKVEC.v2i16`, `MUX.v2i16` over fp16 pairs | `nir.rs:8693` (12), `nir.rs:2299` (3) | 15 (0 / 15) | `indexing.vector_subscript.vec{2,3,4}_dynamic_subscript_write_{component,direct,static_subscript,static_loop_subscript,dynamic_subscript}_read_vertex` | 14 new `posvaryres_vec{2,3,4}_{comp,direct,static,sloop,dyn}`; drawn earlier: `vsunif_vec2_dynwrite` | VT3's fp16 narrowing for every case; VT3's run-time read tree for the 3 `_dyn` |
| **PV2** | the same store into a local **array or matrix column**: one mask per element from a `<` chain (`ICMP_OR.s32.lt.m1` against `0x3020100.b3/.b2`, `0x1000000.b3`, joined with `LSHIFT_OR` / `LSHIFT_AND ... .not`), `MUX.v2i16` per fp16 pair of the element | `nir.rs:8693` | 21 (0 / 21) | `indexing.tmp_array.{float,vec2,vec3,vec4}_dynamic_write_{static,static_loop,dynamic}_read_vertex` 12, `indexing.matrix_subscript.mat{2,3,4}_dynamic_write_{static,static_loop,dynamic}_read_vertex` 9 | 19 new `posvaryres_tmp_{float,vec2,vec3,vec4}_{static,sloop,dyn}`, `posvaryres_mat{2,3,4}_{static,sloop,dyn}`; drawn earlier: `vsunif_tmp_dynwrite`, `vsunif_mat2_dynwrite` | as PV1 (7 `_dyn`) |
| **PV3** | the same store into a **varying array**: the `<` chain of PV2, but the values stay fp32 and each lane is a `CSEL.u32.eq`; four slots stored whole | `nir.rs:8693` | 16 (0 / 16) | `indexing.varying_array.{float,vec2,vec3,vec4}_dynamic_write_{static,static_loop,dynamic,dynamic_loop}_read` | 15 new `posvaryres_var_{float,vec2,vec3,vec4}_{static,sloop,dyn,dloop}`; drawn earlier: `vsunif_varying_array` | no fp16 step. 13 of the 16 fragment shaders are refused alone today (section 5) |
| **PV4a** | a local array written at the **counter of a loop the walk unrolls** (`for (i < 3) rgb[i] = ...`): the store's index must fold to the iteration's constant | `nir.rs:8693` | 2 (2 / 0) | `struct.local.loop_struct_array_vertex`, `struct.uniform.loop_struct_array_vertex` | `posvaryres_struct_local_loop`, `posvaryres_struct_unif_loop` | the int sum of three `uniform int` at 32 bits (`ISUB.s32`/`IADD.s32`, `S32_TO_F32`) |
| **PV4b** | the same with a **uniform bound** (`i < ui_three`): Mesa keeps one guarded region (`ICMP_OR.s32.lt.m1 0 < n`, `BRANCHZ`), `CSEL.u32.eq` per later iteration's guard, zeros on the path that does not run | `nir.rs:8693` | 1 (0 / 1) | `struct.uniform.dynamic_loop_struct_array_vertex` | `posvaryres_struct_unif_dloop` | PV4a; the vertex loop steps for a uniform bound (`mali-loops-lowering.md`, vsloop) |
| **PV5** | more than 16 constant varying lanes: `VaryingConsts` is full, the program falls back to a build that refuses the constants | `mod.rs:2180`, `nir.rs:8718` | 1 (1 / 0) | `random.scalar_conversion.combined.37` | `posvaryres_rnd_scalar37` | - |
| **PV6** | the **stand-alone** vertex compile refuses a kept-flat constant lane beside an interpolated lane of another varying, a pair the program's link never asks for (its fragment shader does not read both) | `nir.rs:8766` | 2 (2 / 0) | `random.scalar_conversion.combined.15`, `random.basic_expression.combined.70` | `posvaryres_rnd_scalar15`, `posvaryres_rnd_basic70` | `basic70`: the fragment `ArithConstant` steps |
| **P5** (posvary) | a loop's phi over a 40-element local array, in a varying | `nir.rs:8742` | 1 (0 / 1) | `indexing.tmp_array.float_const_write_dynamic_loop_read_vertex` | drawn earlier: `posvary_loop_phi_array` | thread-local storage (vsunif V4), the int-uniform loop |
| | **Total** | | **59** (5 / 54) | | 54 new, 5 drawn earlier | |

15 + 21 + 16 + 2 + 1 + 1 + 2 + 1 = 59. By text: `VaryingForm` 52 = PV1 12 +
PV2 21 + PV3 16 + PV4a 2 + PV4b 1; `PositionLane` 3 = PV1; and
`VaryingNotFromAttribute` 4 = PV5 1 + PV6 2 + P5 1. Appendix A puts each case
in its row.

PV1, PV2 and PV3 are VT2 of the schedule split by what the references show:
three word forms, not one. PV4 to PV6 are new.

### 3.1 PV1 to PV3: stores at a run-time index

Mesa lowers an indirect store to a select per element on the index
(`nir_lower_indirect_derefs`, `mali-vsunif-lowering.md` V2; for a varying
array `nir_lower_indirect_derefs_to_if_else_trees` on the shader's outputs,
`M:src/gallium/drivers/panfrost/pan_shader.c:568`), which the selection
flattens. The **first** store into a variable has no compare at all: its
"old" value is undef, `bcsel(c, x, undef)` is `x`, so the value is taken
unconditionally, and its index uniform (`ui_zero`) is not a uniform of the
program unless a read uses it. Only the later stores are selects.

`posvaryres_vec3_direct` (31 words), the vector form: the attribute is loaded
`.v3`, narrowed (`V2F32_TO_V2F16 r0, r0, r1`; `FADD.f32 r1.h0, r2, 0x0.neg`
for the odd lane), `coords.y * 0.5` is `FMA.v2f16 r2, r0.h11, 0x38000000.h11,
0x0.neg`. Each later store is then three compares of its index word (`u5.w1` =
`ui_one`, `u6.w0` = `ui_two`) with 0, 1 and 2: `ICMP_OR.u32.eq.m1 r5, u5.w1, 0x0, 0x0`,
`... 0x1000000.b3`, `... 0x3020100.b2`; the masks of components 0 and 1 are
paired (`MKVEC.v2i16 r4, r5.h0, r4.h0`) for one `MUX.v2i16 r4, old, new.h00,
mask`, component 2 has a `MUX.v2i16 ... mask.h00` of its own. So the first
`MUX` selects between `coords.x` (the first store, unconditional) and
`coords.y * 0.5` on `ui_one`. A `vec2` needs one mask pair and one `MUX`
(20 words), a `vec4` two pairs per store (44 words).

`posvaryres_tmp_float_static` (65 words), the array form: the element masks
are not equalities. Per later store, `lt3 = index < 3`, `lt2 = index < 2`, `lt1 =
index < 1` (`ICMP_OR.s32.lt.m1 r, index, 0x3020100.b3 / .b2 / 0x1000000.b3`)
and the four element masks are made of them with `LSHIFT_OR.i32
r, a, 0x0.b00, b` and `LSHIFT_AND.i32 r, a, 0x0.b00, b.not` (the binary
tree of the lowering, flattened), then a
`MUX.v2i16 r, old.h00, new.h00, mask.h00` per element. Nine `ICMP_OR`, nine
`LSHIFT_OR` and nine `LSHIFT_AND` for the three later stores of a four-element
array, whatever the element type; the `MUX` count is 12 for `float` and `vec2`
(one pair per element) and 24 for `vec3` and `vec4`. A `mat2` has two
columns and one `lt1` per store, a `mat3` three (`lt2`, `lt1`).

`posvaryres_var_float_static` (58 words), the varying form: the same `<`
chain and `LSHIFT` masks, but the values are fp32 (`FMA.f32 r4, r0,
0x34000000.h1, 0x0.neg`; nothing is narrowed, the varying is stored as
f32) and the select is `CSEL.u32.eq r, mask, 0x0, new, old` per lane: 12,
24, 36 and 48 `CSEL` for `float` to `vec4`.

Reads after the stores:

- at constant indices, by component, whole by `dot`, or in a loop of a
  constant bound: plain registers. The references of those reads are
  **byte-identical** per type (section 4), so the unrolled loop's `tmp[i]`
  must fold to `tmp[0]`, `tmp[1]`, ... before the walk sees it;
- at `uniform int` indices (`_dyn`, 10 cases of PV1 and PV2): VT3's read
  tree, `ICMP_OR.s32.lt.m1` and `MUX.v2i16` again (`vec2_dyn`: 24 words
  against 20; `tmp_vec4_dyn`: 109 against 88);
- a varying array is read by the fragment shader: section 5.

Lowering, in the vertex walk (`nir.rs` `build`, where a store's subscript
reaches the walk from `glsl.rs`): a store at a run-time index into a local
or an output becomes, per element in ascending order, a select between the
old element and the new value under the element's mask, built once per
store and shared by the element's lanes; the variable's first store is the
value itself. The mask form follows the target:
equality per component for a vector, the `<` tree for an array, a matrix or
a varying array. The value width follows the variable: fp16 pairs for a
mediump local (VT3), fp32 lanes for a varying. An element with no earlier
store has the new value as its "old".

### 3.2 PV4: a local array written at an unrolled loop's counter

Probes on the scratch build (not committed) show the trigger alone refuses:

```glsl
mediump float rgb[3];
for (int i = 0; i < 3; i++) { rgb[i] = a_coords.x; }
v_color = vec4(rgb[0], rgb[1], rgb[2], 1.0);     // nir.rs:8693
```

with any stored value (an attribute lane, a local, a product, `s[2-i]`,
`v[i]`), with or without a second statement in the body, at `highp` or
`mediump`; the same three stores written out (`rgb[0] = ...; rgb[1] = ...;`)
compile. So the unrolled iteration's `rgb[i]` is not a constant-index store
when the walk meets it, and the element stays undef. The read side of the same
loops is fine (`alpha += s[i].b` alone compiles).

Mesa's words once it is one:

- `struct_local_loop` (19 / 7 words): `LD_ATTR_IMM.v3`, the three lanes
  stored in the order z, y, x (the `s[2-i]`), then `MOV.i32 r2, u6.w0`,
  `ISUB.s32 r2, u5.w1, r2`, `IADD.s32 r2, r2, u6.w1`, `S32_TO_F32` for
  `alpha`: a convergent lane in the interpolated vec4's free word, no
  `FMA x, 0, x` (P4's fill). The fragment loads `.v4.src_f32`.
- `struct_unif_loop` (22 / 7): four uniform lanes, every one stored through
  `FMA.f32 r, u, 0x0, u`, the fragment loads `.v4.src_flat32` (the all-flat
  case of `varyconst_*`).
- `struct_unif_dloop` (40 / 7), PV4b: `ICMP_OR.s32.lt.m1 r0, 0x0, u6.w1`
  (`0 < ui_three`) and `BRANCHZ.eq.reconverge`; inside, the three `rgb`
  elements narrowed (`FADD.f32 r.h0, u, 0x0.neg`) and `alpha` as a
  `CSEL.u32.eq` chain on `1 < n` and `2 < n`; on the other path four
  `IADD_IMM.i32 r, 0x0, #0x0` (the unwritten elements are zero); after the
  join `F16_TO_F32`, `S32_TO_F32` and the four `FMA x, 0, x`. All four lanes
  flat.

Possible inflow: 44 vertex cases of
`indexing.*_static_loop_write_*` are refused earlier today with
`ArithConstant` (their `coords = coords * 0.5` in the body). The probe of
that body's form with a sum in place of the product is refused at
`nir.rs:8693`. They probably reach PV4a when the constant-product steps
lift them. Not measured.

### 3.3 PV5: the constant table

`rnd_scalar37` stores 19 constant lanes in seven varyings. `vs_constants`
finds `VaryingConsts` full (`link::MAX_CONSTS` = 16, `mod.rs:2180`); the
next site reached is `nir.rs:8718`, a constant lane that is not kept, whose
error the compile returns. Mesa propagates every constant: no
`vs.varying` region, the fragment program is the 7-word constant colour.
Measured on the scratch build: with `MAX_CONSTS` at 32 and nothing else
changed, the pair compiles **byte-equal** to `posvaryres_rnd_scalar37`. The
table's size also sizes a cache key (`backend.rs` `key`, `6 * MAX_CONSTS`
bytes). An ES 2 program has at most `4 * MAX_VARYINGS` constant lanes.

**Landed** (plan #387, `mali-train-5f`, PV5): `link::MAX_CONSTS` is 32, the
record key's constant-lane bytes (`backend.rs` `key`) grow with it, and
`rnd_scalar37` is byte-equal (`LOWERED`).

### 3.4 PV6: a refusal of the stand-alone compile only

`compile_pair`, like `glCompileShader`, first compiles the vertex shader
alone, for a fragment shader that reads every lane. `rnd_scalar15`'s `e` is
three constants and a uniform lane (kept flat) and its `f` has an attribute
lane; `rnd_basic70`'s `q` and `e` are the same pair. `nir.rs:8766` refuses a
kept-flat constant beside an interpolated lane because no reference draws
what Mesa does when a fragment shader reads both. Neither program asks:

- `rnd_scalar15`'s fragment shader reads `e` alone (its other
  `gl_FragColor` stores are overwritten). Mesa stores the four lanes of `e`
  flat (20 words: `IADD_IMM` constants, `FADD_IMM.f32` + `FMA x, 0, x` for
  the uniform lane), the fragment loads `.v4.src_flat32` (10 words);
- `rnd_basic70`'s reads only a constant: no `vs.varying`, the 7-word colour.

Measured on the scratch build: with the check at `nir.rs:8766` skipped,
`rnd_scalar15` compiles **byte-equal**, and `rnd_basic70` moves to its
fragment shader's own `ArithConstant`. Skipping it everywhere is not the
lowering: the linked build for a fragment shader that does read both lanes
would then compile words no reference backs. The step is to keep the check
for a build with known reads (`compile_vs_for_reads`) and, in the
stand-alone compile, to take the build "for a fragment shader that reads
nothing" (as `lowered_vs_constants` does) or defer to the link. A reference
of a fragment shader that reads both lanes is not a dEQP case of this list
and was not drawn.

**Landed** (plan #387, `mali-train-5f`, PV6): `nir.rs` `build` asks whether
the pair check is a lone shader's only refusal (`walk`'s `pair`) and, when it
is, records the shader as the build for a fragment shader that reads nothing;
the linked build (`compile_vs_for_reads`) keeps the check. `rnd_scalar15` is
byte-equal (`LOWERED`); `rnd_basic70`'s vertex shader compiles and its
fragment shader is refused next, with `FsOperandForm` at this tip (not
`ArithConstant` as measured at `7183f671`).

### 3.5 P5

Unchanged from `mali-posvary-lowering.md` section 7 and 9: the lane is
`Interp` (a read of a thread-local array at a loop index), it needs the
40-element array in thread-local storage (vsunif V4, `tmp_float_const`) and
the `int`-uniform loop. Last.

## 4. The new references

All 54 were drawn with `tools/mali/deqp_ref.sh <pair> tools/mali/testdata/deqp_posvaryres_<name> --instrument shim`
(Mesa 26.2.1's gallium panfrost on the drm-shim, GPU g610, `--uniform-values`),
built with `tools/mali/drm_shim_ref.sh build` from the tarball of
`third_party/mesa-26.2.1/UPSTREAM` (sha256 checked) into
`$CONNECTED_DEPS_DIR/mesa-shim`. Each pair is the case's verbatim `.qpa`
source from the run of section 1, and each `.license` names its case.
`tools/mali/nir_refs.sh 'deqp_posvaryres_*'` wrote the `.nir.sha` (54 written,
0 errors). As a check of the build, `deqp_ref.sh` on the pairs of
`deqp_vsunif_vec2_dynwrite`, `deqp_vsunif_varying_array` and
`deqp_posvary_loop_phi_array` gave their committed `expect.json` byte for
byte.

One reference per case, because a case counts only when it is byte-equal.
Many are equal to each other in Mesa's words, which the lowering can use:

| Equal in all three regions | |
|---|---|
| `vec2_direct` = `vec2_static` = `vec2_sloop` = `vsunif_vec2_dynwrite` | `vec3_comp` = `vec3_static` = `vec3_sloop`; `vec4_comp` = `vec4_static` = `vec4_sloop` |
| `tmp_{float,vec2,vec3}_static` = `tmp_{float,vec2,vec3}_sloop` | `tmp_vec4_sloop` = `vsunif_tmp_dynwrite` |
| `mat{3,4}_static` = `mat{3,4}_sloop` | `mat2_sloop` = `vsunif_mat2_dynwrite` |
| `var_{float,vec2,vec3}_static` = `var_{float,vec2,vec3}_sloop` | `var_vec4_sloop` = `vsunif_varying_array` |

`vec3_direct` and `vec4_direct` have the word counts of their `_comp`
siblings and other words (the `dot`'s sum order). The four reads of each
`var_<type>` share one `vs.varying` program. `rnd_basic70` and
`rnd_scalar37` have no `vs.varying` and the same fragment words.

Word counts (`vs.varying` / `fs.fragment`; `vs.position` is the 24 words in
every one) are in Appendix A and pinned in the test's `WORDS`.

`tests/mali_deqp_d/mali_deqp_posvaryres.rs` (feature set
`--no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table`):
all 54 are `REFUSED` with the text of Appendix A and `#[ignore]`d;
`refusals_pinned` and `references_parse` run.

## 5. Forecast, dependencies and order

Forecast (HOST-ONLY, upper bounds, no inflow). "Compile" means the vertex
shader leaves these texts; a case passes on a board only when its fragment
shader compiles too. The fragment shaders were compiled alone at the tip:
45 of the 59 compile, 14 do not.

| Step | Cases that leave the text | Of them, fragment shader refused alone today | Byte-equal expected |
|---|--:|---|---|
| PV6 | 2 | 1 (`basic70`: `ArithConstant`) | `rnd_scalar15` (measured) |
| PV5 | 1 | 0 | `rnd_scalar37` (measured) |
| PV4a | 2 | 0 | both, with the 32-bit int sum |
| PV3 | 16 | 13: `Arithmetic` 8 (every `_dynamic_read` and `_dynamic_loop_read`), `FsVaryingLoad` 4 (`{float,vec2}_{static,static_loop}_read`), `ColourForm` 1 (`vec3_static_loop_read`) | 3 (`vec3_static`, `vec4_static`, `vec4_static_loop`) |
| PV2 | 21 | 0 | with VT3's narrowing 14, with its read tree too 21 |
| PV1 | 15 | 0 | with VT3's narrowing 12, with its read tree too 15 |
| PV4b | 1 | 0 | with the vertex loop steps |
| P5 | 1 | 0 | with thread-local storage |
| Total | 59 | 14 | |

Dependencies:

- **fp16 vertex locals (vsunif V3 / VT3).** Every PV1 and PV2 reference
  narrows the attribute and selects at fp16 (`V2F32_TO_V2F16`,
  `FMA.v2f16`, `MUX.v2i16`). Lowered at fp32 the 36 cases would compile to
  words that are not Mesa's, which the project does not accept: PV1 and PV2
  go with VT3 or after it. The 10 `_dyn` reads also need VT3's run-time
  read tree (`vsunif_vec_subscript`, `vsunif_tmp_array`, `DIFFERS` today).
  PV3 is fp32 throughout and does not wait.
- **Loops.** The `_static_loop_` reads (12 cases) need nothing new: the
  unroll and the counter's fold exist, and Mesa's words are those of the
  constant-index read. PV4a needs the fold on the store side. PV4b and P5
  need a vertex loop with a uniform bound (`LoopVertex`'s steps). Of the
  113 vertex-stage refusals of `dynamic_loop` cases at this tip, 107 have
  another first text ("a constant product ..." 58, "a loop in a vertex
  shader" 36, "two varying lanes of equal value" 9, "a uniform read at a
  run-time index ..." 4); the 6 of this list are the four
  `varying_array.*_dynamic_loop_read` (the loop is the fragment shader's),
  `struct_unif_dloop` and P5.
- **Constant folds.** PV4a's `s[2-i]` and `rgb[i]` (the counter folded into
  the subscript); PV5 none; `basic70` the fragment `ArithConstant` steps
  (`mali-constprod-lowering.md`, `mali-constres-lowering.md`).
- **Fragment halves of PV3.** The 8 `Arithmetic` ones read the varying
  array at a run-time index or in a loop to `ui_four`: Mesa's fragment words
  are an `ICMP_OR.s32.lt.m1` tree with `CSEL.u32.eq` over the loaded slots
  (`var_float_dyn` 39 words, `var_vec3_dyn` 82), **branches for a vec4**
  (`var_vec4_dyn`: 114 words, 24 `BRANCHZ`, one `LD_VAR_BUF_IMM.v4` per
  arm), and for the loop a guard ladder of `MUX.v2i16` on `k < ui_four`
  (`var_float_dloop` 23 words). No fragment step owns these shapes; the
  16 references here are their only ones. The 4 `FsVaryingLoad` ones are
  `varyload-lower-1`'s `vary_array_static` shape.
- **Thread-local storage** for P5 (driver side, vsunif V4).

Order: PV6, PV5 and PV4a first (5 cases, the only board Fails of the list,
small and independent: a build choice, a table size, a fold). Then PV3 (16,
no fp16 dependency; one mask builder that PV2 reuses). Then PV2 and PV1
with VT3 (36). PV4b and P5 last, behind the loop and storage steps.

After all of them the three texts have 0 first refusals among the 10,597
cases, before inflow (section 3.2's 44).

## 6. Caveats

- HOST-ONLY. The host compiles and links; it runs no stream.
- First refusal only. What a vertex shader meets after its step is not
  measured except where a scratch experiment is quoted (PV5, PV6).
- The scratch experiments (site prints, `MAX_CONSTS` 32, the skipped check,
  the probes of 3.2) were made in a copy and are not in the tree.
- G310 = G610 for these 54 references is not checked here (plan item
  `g310-equiv-3`).
- `tests/mali_ref` compares the three code regions and the FAU, not the
  varying descriptors: PV3's four-slot layout and PV4's flat slots are
  unchecked by the references as committed.

## 7. Reproducing

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" --out "$PWD/build/measure" --jobs 3 --chunk 100
awk -F'\t' '$8 ~ /lane left unwritten|computed from no attribute/' build/measure/measure.tsv     # the 59
tools/mali/deqp_ref.sh <case>.vert <case>.frag tools/mali/testdata/deqp_posvaryres_<name> --instrument shim
tools/mali/nir_refs.sh 'deqp_posvaryres_*'
cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d -- mali_deqp_posvaryres::
```

## Appendix A. Every first-refusal case of the three texts, its site and step

Board: the NanoPC-T6's status at `37305608` (NS = NotSupported). Words:
Mesa's `vs.varying` / `fs.fragment` (0 = no varying program). "Fragment
shader alone": the fragment shader compiled by itself at `7183f671`.

| # | Case (`dEQP-GLES2.functional.`) | Board | Text | Site | Step | Reference (`deqp_`) | Mesa words (varying / fragment) | Fragment shader alone |
|--:|---|---|---|---|---|---|--:|---|
| 1 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat2_dyn` | 31 / 7 | compiles |
| 2 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat2_sloop` | 29 / 7 | compiles |
| 3 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `vsunif_mat2_dynwrite` (drawn earlier) | 29 / 7 | compiles |
| 4 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat3_dyn` | 62 / 7 | compiles |
| 5 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat3_sloop` | 52 / 7 | compiles |
| 6 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat3_static` | 52 / 7 | compiles |
| 7 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat4_dyn` | 113 / 7 | compiles |
| 8 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat4_sloop` | 92 / 7 | compiles |
| 9 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_mat4_static` | 92 / 7 | compiles |
| 10 | `shaders.indexing.tmp_array.float_const_write_dynamic_loop_read_vertex` | NS | `VaryingNotFromAttribute` | `nir.rs:8742` | P5 | `posvary_loop_phi_array` (drawn earlier) | 109 / 7 | compiles |
| 11 | `shaders.indexing.tmp_array.float_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_float_dyn` | 77 / 7 | compiles |
| 12 | `shaders.indexing.tmp_array.float_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_float_sloop` | 65 / 7 | compiles |
| 13 | `shaders.indexing.tmp_array.float_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_float_static` | 65 / 7 | compiles |
| 14 | `shaders.indexing.tmp_array.vec2_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec2_dyn` | 78 / 7 | compiles |
| 15 | `shaders.indexing.tmp_array.vec2_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec2_sloop` | 66 / 7 | compiles |
| 16 | `shaders.indexing.tmp_array.vec2_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec2_static` | 66 / 7 | compiles |
| 17 | `shaders.indexing.tmp_array.vec3_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec3_dyn` | 105 / 7 | compiles |
| 18 | `shaders.indexing.tmp_array.vec3_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec3_sloop` | 84 / 7 | compiles |
| 19 | `shaders.indexing.tmp_array.vec3_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec3_static` | 84 / 7 | compiles |
| 20 | `shaders.indexing.tmp_array.vec4_dynamic_write_dynamic_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec4_dyn` | 109 / 7 | compiles |
| 21 | `shaders.indexing.tmp_array.vec4_dynamic_write_static_loop_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `posvaryres_tmp_vec4_sloop` | 88 / 7 | compiles |
| 22 | `shaders.indexing.tmp_array.vec4_dynamic_write_static_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV2 | `vsunif_tmp_dynwrite` (drawn earlier) | 88 / 7 | compiles |
| 23 | `shaders.indexing.varying_array.float_dynamic_write_dynamic_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_float_dloop` | 58 / 23 | `Arithmetic` |
| 24 | `shaders.indexing.varying_array.float_dynamic_write_dynamic_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_float_dyn` | 58 / 39 | `Arithmetic` |
| 25 | `shaders.indexing.varying_array.float_dynamic_write_static_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_float_sloop` | 58 / 12 | `FsVaryingLoad` |
| 26 | `shaders.indexing.varying_array.float_dynamic_write_static_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_float_static` | 58 / 12 | `FsVaryingLoad` |
| 27 | `shaders.indexing.varying_array.vec2_dynamic_write_dynamic_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec2_dloop` | 90 / 28 | `Arithmetic` |
| 28 | `shaders.indexing.varying_array.vec2_dynamic_write_dynamic_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec2_dyn` | 90 / 59 | `Arithmetic` |
| 29 | `shaders.indexing.varying_array.vec2_dynamic_write_static_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec2_sloop` | 90 / 14 | `FsVaryingLoad` |
| 30 | `shaders.indexing.varying_array.vec2_dynamic_write_static_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec2_static` | 90 / 14 | `FsVaryingLoad` |
| 31 | `shaders.indexing.varying_array.vec3_dynamic_write_dynamic_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec3_dloop` | 121 / 41 | `Arithmetic` |
| 32 | `shaders.indexing.varying_array.vec3_dynamic_write_dynamic_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec3_dyn` | 121 / 82 | `Arithmetic` |
| 33 | `shaders.indexing.varying_array.vec3_dynamic_write_static_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec3_sloop` | 121 / 22 | `ColourForm` |
| 34 | `shaders.indexing.varying_array.vec3_dynamic_write_static_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec3_static` | 121 / 22 | compiles |
| 35 | `shaders.indexing.varying_array.vec4_dynamic_write_dynamic_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec4_dloop` | 151 / 44 | `Arithmetic` |
| 36 | `shaders.indexing.varying_array.vec4_dynamic_write_dynamic_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec4_dyn` | 151 / 114 | `Arithmetic` |
| 37 | `shaders.indexing.varying_array.vec4_dynamic_write_static_loop_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `posvaryres_var_vec4_sloop` | 151 / 22 | compiles |
| 38 | `shaders.indexing.varying_array.vec4_dynamic_write_static_read` | NS | `VaryingForm` | `nir.rs:8693` | PV3 | `vsunif_varying_array` (drawn earlier) | 151 / 22 | compiles |
| 39 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_component_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `vsunif_vec2_dynwrite` (drawn earlier) | 20 / 8 | compiles |
| 40 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_direct_read_vertex` | NS | `PositionLane` | `nir.rs:2299` | PV1 | `posvaryres_vec2_direct` | 20 / 8 | compiles |
| 41 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_dynamic_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec2_dyn` | 24 / 8 | compiles |
| 42 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_static_loop_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec2_sloop` | 20 / 8 | compiles |
| 43 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_static_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec2_static` | 20 / 8 | compiles |
| 44 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_component_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec3_comp` | 31 / 8 | compiles |
| 45 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_direct_read_vertex` | NS | `PositionLane` | `nir.rs:2299` | PV1 | `posvaryres_vec3_direct` | 31 / 8 | compiles |
| 46 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_dynamic_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec3_dyn` | 43 / 8 | compiles |
| 47 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_static_loop_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec3_sloop` | 31 / 8 | compiles |
| 48 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_static_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec3_static` | 31 / 8 | compiles |
| 49 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_component_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec4_comp` | 44 / 8 | compiles |
| 50 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_direct_read_vertex` | NS | `PositionLane` | `nir.rs:2299` | PV1 | `posvaryres_vec4_direct` | 44 / 8 | compiles |
| 51 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_dynamic_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec4_dyn` | 68 / 8 | compiles |
| 52 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_static_loop_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec4_sloop` | 44 / 8 | compiles |
| 53 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_static_subscript_read_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV1 | `posvaryres_vec4_static` | 44 / 8 | compiles |
| 54 | `shaders.random.basic_expression.combined.70` | Fail | `VaryingNotFromAttribute` | `nir.rs:8766` | PV6 | `posvaryres_rnd_basic70` | 0 / 7 | `ArithConstant` |
| 55 | `shaders.random.scalar_conversion.combined.15` | Fail | `VaryingNotFromAttribute` | `nir.rs:8766` | PV6 | `posvaryres_rnd_scalar15` | 20 / 10 | compiles |
| 56 | `shaders.random.scalar_conversion.combined.37` | Fail | `VaryingNotFromAttribute` | `mod.rs:2180`, then `nir.rs:8718` | PV5 | `posvaryres_rnd_scalar37` | 0 / 7 | compiles |
| 57 | `shaders.struct.local.loop_struct_array_vertex` | Fail | `VaryingForm` | `nir.rs:8693` | PV4a | `posvaryres_struct_local_loop` | 19 / 7 | compiles |
| 58 | `shaders.struct.uniform.dynamic_loop_struct_array_vertex` | NS | `VaryingForm` | `nir.rs:8693` | PV4b | `posvaryres_struct_unif_dloop` | 40 / 7 | compiles |
| 59 | `shaders.struct.uniform.loop_struct_array_vertex` | Fail | `VaryingForm` | `nir.rs:8693` | PV4a | `posvaryres_struct_unif_loop` | 22 / 7 | compiles |
