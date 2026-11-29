<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the residue of the three vertex varying refusals (posvaryres, design)

Plan #387, item posvaryres-refs. A design and Mesa 26.2.1 references for the
dEQP-GLES2 cases whose **first** refusal at the measured tip is one of the
three vertex varying texts: `VaryingForm` ("a varying lane left unwritten"),
`VaryingNotFromAttribute` ("a varying lane computed from no attribute") and
`PositionLane` ("a gl_Position lane left unwritten"). No compiler change.
The posvary design ([`mali-posvary-lowering.md`](mali-posvary-lowering.md),
steps P1 to P5, counted at `9ac31f30`, before trains 1 and 2) is the
starting point; this note measures what is left of it at the tip and splits
it into steps.

References: `tools/mali/testdata/deqp_posvaryres_*` (14 pairs),
`tests/mali_deqp_posvaryres.rs` (every one pinned refused, `refusals_pinned`).

## 1. Measure

- **Tip measured: `a0efaf66c9ed`** (`a0efaf66c`, main at the time of this
  item), HOST-ONLY, clean working tree. (This item was measured before at
  `188957932` and at `7183f6713`. Between `188957932` and `7183f6713` came
  four Mali compiler changes, `acd108f9`, `00ec223e`, `c3132019` and
  `5a24fedb` (vsunif V3 in part); between `7183f6713` and `a0efaf66c` came
  two, `03f8b0b7c` (a D24S8 depth texture sampled in place, back end) and
  `3e1f6fadb` (a control-flow fragment shader compiled alone waits for the
  link, `mod.rs`). The case list, texts and board statuses are the same at
  all three tips. At `a0efaf66c` probe (b) was rerun with the same result.
  The sites and probe (a) are carried from `7183f6713`: `nir.rs`,
  `nir_fs.rs`, `motion.rs`, `link.rs` and `src/shaderc/online/backend.rs`
  have not changed since, and only the `mod.rs` line moved.)
- Command (4 cores), the method of `mali-deqp-families.md` section 19:

```sh
tools/mali/deqp-host-measure.sh --cts "$CONNECTED_DEPS_DIR/VK-GL-CTS-host" \
    --out "$TMPDIR/measure" --jobs 3 --chunk 100
```

- CTS `93bca01861b0e3ef3c387027a9791e6d065f900c`, the `HOST_DEQP_CTS` tree
  of `tools/cts/deps.toml` (`tools/cts/deps-env.sh --build HOST_DEQP_CTS`:
  `external/fetch_sources.py` run, `tools/cts/cts-yakogl-target.patch`
  applied; prepared by the script itself in
  `$CONNECTED_DEPS_DIR/VK-GL-CTS-host`). Cases: the 10,597 of the slices
  `2026-11-15-t6-gles2-S{1..4}-37305608` (the script's default).
- Result: 10,597 cases, 4,489 with a host refusal (4,490 at `7183f6713`,
  4,566 at `188957932`), no crash (the 106
  `exit=1` lines are the chunks' own process exits, one per chunk of 100).
  **59 cases** have one of the three texts as their first refusal:

| text | cases | board Fail | board NotSupported |
|---|--:|--:|--:|
| `VaryingForm` | 52 | 2 | 50 |
| `VaryingNotFromAttribute` | 4 | 3 | 1 |
| `PositionLane` | 3 | 0 | 3 |
| **total** | **59** | **5** | **54** |

  Section 19.1 of `mali-deqp-families.md` (at `e9033663`) gave 52, 35 and
  3. `VaryingForm` and `PositionLane` are unchanged; `VaryingNotFromAttribute`
  fell from 35 to 4 with `4378e983` ("a convergent varying lane before an
  interpolated one moves after it", Mesa's `fs_assign_slot_groups`), which
  took out the `fill` refusal both in the vertex shader compiled alone and in
  the linked compile (section 2).
- **Sites.** Each case's program (its `programs.tsv` pair) went through
  `tests/mali_ref`'s `compile_pair` with a temporary `eprintln!` of
  `file!():line!()` at every construction of the three variants (`nir.rs`,
  `nir_fs.rs`, `mod.rs`, `motion.rs`). All 59 reproduce with the same text.
  The instrumentation was reverted; nothing under `src/` changed. This was
  done at `7183f6713`; the lines below are those of `a0efaf66c` (the same
  files, `mod.rs:2180` now `mod.rs:2259`).
- **Two probes**, scratch only and reverted: (a) the **linked** vertex
  compile alone (no stand-alone vertex compile before it) for the four
  `VaryingNotFromAttribute` cases; (b) every write at a uniform index
  rewritten as a constant-index write (`tmp[ui_one] =` to `tmp[1] =`, the
  vertex shader only) for the 52 `shaders.indexing` index cases, to see what
  such a case meets next. Probe (b) changes the shader, so it only names the
  next text; it is not a byte compare.

| site at `a0efaf66c` | text | cases | what it is | step |
|---|---|--:|---|---|
| `nir.rs:8693` (`Val::Undef` in a stored lane) | `VaryingForm` | 49 | a store at a run-time index (`tmp[ui_one] = ..`) into a local vector, matrix, array or a varying array | V2 (vsunif) |
| `nir.rs:8693` | `VaryingForm` | 3 | a store at a loop counter's index (`rgb[i] = ..`) | PV2 |
| `nir.rs:2299` (`alu_sized`: an `Undef` operand) | `PositionLane` | 3 | V2's store read by `dot` | PV3 |
| `nir.rs:8766` (`const_flat` beside an interpolated lane) | `VaryingNotFromAttribute` | 2 | refused by the vertex shader compiled alone | PV1 |
| `mod.rs:2259` (`vs_constants`: `consts.full()`), then `nir.rs:8718` | `VaryingNotFromAttribute` | 1 | 19 constant lanes, past `link::MAX_CONSTS` = 16 | PV4 |
| `nir.rs:8742` (no attribute behind a lane: a phi of uniforms) | `VaryingNotFromAttribute` | 1 | a loop's phi stored in a varying | P5 (posvary) |
| | | **59** | | |

## 2. What changed since the posvary design

- P1 (`unwritten_*`), P2 (`fract_*`), P3 (scalar flat after a full vec4)
  and P4 (`tex_uniform_w`, and with `4378e983` the convergent lane before an
  interpolated one, `deqp_posvary_flat_lane_vec4_v86` byte-equal) have
  landed. None of the 59 cases is one of their shapes.
- **31 cases left the three texts with `4378e983`.** None of them carries
  one of the three texts first at `a0efaf66c` either (the 59 above are the
  whole list). They are the 24 + 7
  `fill` cases (`fragment_ops.interaction.basic_shader.*`,
  `shaders.random.{basic_expression,conditionals,scalar_conversion}.combined.*`
  and `shaders.random.{basic_expression,comparison_ops,swizzle}.vertex.*`).
  At `a0efaf66c` 7 of them compile and link with no refusal
  (`basic_shader.{19,27,29,60}`, `basic_expression.combined.53`,
  `basic_expression.vertex.{86,89}`) and `scalar_conversion.combined.87`
  passes even on the host (both rechecked at this tip in `measure.tsv`); at
  `188957932` the 23 others met a fragment text first
  (`FragColorLane` 9, `Arithmetic` 5 (2 "arithmetic other than" and 3
  "a fragment shader operand of a form"), `FsVaryingLoad` 4, `FsUniform` 2,
  `ConstFold` 1, `ControlFlow` 1, `FragCoordFp16` 1). They are no longer this note's
  cases, and no reference of this item is drawn for them. (An earlier
  draft of this item, at `349f989f`, drew 16 references for them; they are
  not part of this change.)
- **The 52 `VaryingForm` cases are not posvary's.** Section 19.1 of
  `mali-deqp-families.md` gives them to the posvary P-steps; their site is
  the unwritten-lane check, but the cause is a store at a run-time index,
  which `docs/notes/mali-vsunif-lowering.md` step **V2** already designs
  (50 cases there: the 49 index cases here plus
  `shaders.struct.local.loop_struct_array_vertex`) with the references
  `deqp_vsunif_{vec2,tmp,mat2}_dynwrite` and `deqp_vsunif_varying_array`.
  The vertex loop unrolling of `b4bbd522` (plan #402 `lower-vsloop` step 1)
  did not change the three loop-counter cases: they are still refused at
  `nir.rs:8693`.

## 3. The steps

| step | mechanism | cases (Fail / NS) | dEQP groups | references | depends on |
|---|---|--:|---|---|---|
| **PV1** | the stand-alone vertex compile answers `glCompileShader` without refusing a constant lane kept flat beside an interpolated one (`const_flat`, a layout only the link decides) | 2 (2 / 0) | `shaders.random.basic_expression.combined.70`, `shaders.random.scalar_conversion.combined.15` | `constflat_s15` (byte-equal once linked), `constflat_c70` (then a fragment text) | none |
| **PV4** | more than 16 constant lanes: all propagated into the fragment shader | 1 (1 / 0) | `shaders.random.scalar_conversion.combined.37` | `consts_full_s37` | none |
| **V2** (vsunif) | a store at a run-time index into a local vector, matrix, array or a varying array: Mesa's `nir_lower_indirect_derefs` selects | 49 (0 / 49) | `shaders.indexing.{vector_subscript 12, tmp_array 12, matrix_subscript 9, varying_array 16}` | vsunif's four, plus `mat4_dynw`, `tmp_float_dynw`, `tmp_vec4_dynw_loop`, `vary_float_dynw`, `vec4_dynw_dynr` | vsunif V3 (fp16 selects, for byte equality) |
| **PV3** | V2's store read by a `dot` (`*_dynamic_subscript_write_direct_read_vertex`): the undef operand of `alu_sized` | 3 (0 / 3) | `shaders.indexing.vector_subscript.vec{2,3,4}_dynamic_subscript_write_direct_read_vertex` | `vec2_dynw_dot`, `vec3_dynw_dot`, `vec4_dynw_dot` | V2 (no own change expected) |
| **PV2** | a store at a loop counter's index (`rgb[i] = s[2-i].a` in a vertex loop) | 3 (2 / 1) | `shaders.struct.local.loop_struct_array_vertex`, `shaders.struct.uniform.{,dynamic_}loop_struct_array_vertex` | `struct_local_loop`, `struct_unif_loop`, `struct_unif_dynloop` | the vertex loop unrolling (`lower-vsloop`, step 1 landed); the dynamic one also the loops design's kept vertex loops |
| **P5** (posvary) | a loop's phi of uniforms and constants stored in a varying | 1 (0 / 1) | `shaders.indexing.tmp_array.float_const_write_dynamic_loop_read_vertex` | `deqp_posvary_loop_phi_array` (the same pair) | the scratch array (vsunif V4) and the int-uniform vertex loop (`LoopVertex`) |
| | **total** | **59 (5 / 54)** | | 14 new + 5 existing | |

The appendix maps each of the 59 cases to its step and reference.

### 3.1 PV1: the stand-alone vertex compile, a constant kept flat (2 cases)

Site: `nir.rs:8766` (`const_flat` with an interpolated lane beside it),
reached from `online_compile` for `SHC_STAGE_VERTEX`; its comment says why
the pair is refused ("Mesa's link may propagate the constant rather than
fill a free word"). `backend.rs` `or_without_consts` (`:1255`) already
answers this compile for two other link-only refusals (a constant lane,
`VaryingNotFromAttribute` from the constants; two equal lanes,
`VaryingDuplicate`) by building the shader without those lanes: "the record
only answers glCompileShader: the program's vertex shader is built at link
for the fragment shader's reads (`vs_for_fragment`)".

Mechanism: when the stand-alone compile is refused at `nir.rs:8766`,
answer `glCompileShader` with a record built without the constant lanes
(the arm `or_without_consts` already has), and leave the layout to the
linked compile. What must hold: the stand-alone record is never the
program's vertex shader on the Mali (`link_by_sources`,
`vs_for_fragment`), and a relink failure reaches `glLinkProgram`'s status
and log.

Measured (probe a): the linked compile alone of `constflat_s15` is
byte-equal to Mesa (vertex and fragment words, FAU, secondary offset; a
20-word varying program and a 10-word fragment); `constflat_c70`'s fragment
shader is then refused for a constant product (`ConstFold`, "a constant
product in a shape Mesa's algebraic rules move or fold"). PV1 removes 2
cases from `VaryingNotFromAttribute`; 1 then compiles with Mesa's words
(HOST-ONLY: its board verdict is not known).

### 3.2 PV4: more constant lanes than the table holds (1 case)

`shaders.random.scalar_conversion.combined.37` stores 19 constant lanes
(`a`, `b`, `l`, `o` vec4s and `c`, `d`, `j`; `b` and `o` computed from
constants, `j` reassigned). `link::MAX_CONSTS` is 16 (`link.rs:109`) and
`vs_constants` refuses a full table (`mod.rs:2259`); the compile then meets
`nir.rs:8718` (a constant lane not kept). Probe (a): the linked compile
alone meets the same two sites. Mesa (`consts_full_s37`) propagates every
lane: no `vs.varying` program, the fragment shader the 7-word constant
colour (FAU `3f700000`, `3a803b00`, `3b800000`). Mechanism: a table of
`4 * MAX_VARYINGS` lanes (or the fragment's read count). Small and
independent.

### 3.3 V2 and PV3: stores at a run-time index (49 + 3 cases)

The design is vsunif V2 (`mali-vsunif-lowering.md` section 4, V2): each
element `e` gets `bcsel(index == e, x, old)` from `nir_lower_indirect_derefs`,
fp16 `MUX.v2i16` selects on `ICMP_OR` of the int uniform's FAU word, and it
needs V3 to be byte-equal (V3 landed in part with `5a24fedb`, a mediump
uniform compared at fp16; the 14 references are still refused at
`a0efaf66c`). This item adds references for the sub-shapes
vsunif's four do not draw: `mat4_dynw` (four columns, 92 `vs.varying`
words), `tmp_float_dynw` (scalar elements, 65), `tmp_vec4_dynw_loop` (the
reads in a constant loop, 88), `vec4_dynw_dynr` (a dynamic write and a
dynamic read of a vec4, 68) and `vary_float_dynw` (a float varying array,
58; its fragment shader reads `var[0..3]`, 12 words).

Probe (b) at `a0efaf66c` (the 52 programs of the measure with their writes
made constant, through `tools/mali/route.sh measure`, the product's route:
each stage compiled alone, the linked vertex compile, the link), the same
result as at `7183f6713`: 36 of the 49 and all 3 PV3 cases then compile; the 13 others are `varying_array` cases whose
**fragment** shader meets a text of its own: `Arithmetic` 8
(`*_dynamic_read`, `*_dynamic_loop_read`: the fragment's run-time index
read), `FsVaryingLoad` 4 (`float`, `vec2` static reads), `FragColorLane` 1
(`vec3_dynamic_write_static_loop_read`). (At `349f989f` the two `vec3`
static reads met `ColourForm`; `vec3_dynamic_write_static_read` now
compiles.) PV3's three `*_direct_read_vertex` cases fail one step earlier
than the other `vector_subscript` cases only because `dot(tmp, ..)` reads
the unwritten lanes as an operand (`alu_sized`, the misnamed
`PositionLane`, posvary section 5); once V2 writes the lanes they are
ordinary operands. The `vec{2,3,4}_dynw_dot` references are their byte
targets (20, 31 and 44 `vs.varying` words).

Dependencies of the index cases: the `static_loop_read` reads (14 cases)
are constant-bound loops; in the vertex shader (10 cases) the unrolling of
`b4bbd522` already handles them (probe (b) compiles all 10), and of the four
`varying_array` ones, read by a fragment loop, one compiles and three meet
the fragment texts above; the reads at a uniform index
(`*_dynamic_read`, vertex) are the vsunif V2 selects themselves; the
`varying_array.*_dynamic_loop_read` and `*_dynamic_read` fragment shaders
need the fragment run-time index read (the `Arithmetic` text, 8 cases)
after V2. No constant fold is needed beyond what the tip does: the indices
are uniforms (`ui_zero` .. `ui_three`), which Mesa does not fold either.

### 3.4 PV2: a store at a loop counter's index (3 cases)

`rgb[i] = s[2-i].a; alpha += s[i].b;` in `for (int i = 0; i < 3; i++)`
(`struct.local` with a local struct array, `struct.uniform` with a uniform
one) and in `i < ui_three` (`dynamic_loop_struct_array`). Site
`nir.rs:8693`: lane 0 of `v_color` is undef. Mesa:

- `struct_unif_loop` (22 `vs.varying` words): unrolled, the index constant;
  every lane is a uniform, stored **flat** (`FMA.f32 r2, u7.w1, 0x0, u7.w1`:
  the mediump struct member is read as its fp32 FAU word), the int sum
  `IADD.s32` of the three members and `S32_TO_F32`.
- `struct_unif_dynloop` (40 words): the loop bounded by `ui_three` and the
  array length 3 becomes guarded selects, `ICMP_OR.s32.lt.m1` of `ui_three`
  against `0x3020100.b2` / `0x1000000.b3` and `CSEL.u32.eq`, one
  `BRANCHZ.reconverge` for `ui_three <= 0`, the lanes narrowed to fp16
  (`FADD.f32 r.h0, u7.w0, 0x0.neg`) and widened at the store, all four flat.
- `struct_local_loop` (19 words), the local-array form of the first.

Mechanism: in the vertex walk's loop unrolling (`b4bbd522`), a store whose
index is the counter takes the counter's constant in each copy; the
dynamic bound needs the kept-loop or guarded form of the loops design.
vsunif V2 counts `struct.local.loop_struct_array_vertex` among its 50; it
is the same mechanism as the two `struct.uniform` ones and has no vsunif
reference, so whichever step comes first takes it (this note counts it
under PV2 only).

### 3.5 P5: the loop phi (1 case)

As posvary section 7: `deqp_posvary_loop_phi_array` is the case's own pair,
pinned `NO_ATTR` in `tests/mali_deqp_posvary.rs` (`4378e983` kept its
refusal). It needs the 40-element array in thread-local storage (vsunif V4)
and the int-uniform vertex loop; keep it last. Probe (b) does not change
it (its writes are at constant indices already).

## 4. Order and forecast

1. **PV1** first: one place (`backend.rs` `or_without_consts`), no layout
   code, 2 cases off the text, 1 byte-equal at once (`constflat_s15`).
2. **PV4**: `link::MAX_CONSTS` and the table, 1 case.
3. **V2 + PV3** in train 3b (vsunif), with V3; the five new index
   references and the three `dot` ones are byte targets for it. 52 cases;
   probe (b) forecasts 39 compiling and 13 moving to fragment texts
   (`Arithmetic` 8, `FsVaryingLoad` 4, `FragColorLane` 1).
4. **PV2** with the next `lower-vsloop` step (the counter's constant in a
   store's index); the dynamic form with the loops design's kept vertex
   loops. 3 cases.
5. **P5** last (vsunif V4, `LoopVertex`). 1 case.

After all of them the three texts have no first-refusal case left
(`VaryingNotFromAttribute` 4 by PV1 2, PV4 1, P5 1; `VaryingForm` 52 by
V2 49 and PV2 3; `PositionLane` 3 by PV3). None of the three texts blocks
100 or more cases on its own after V2: V2 is the only step above the
plan's threshold (49 + 3).

## 5. Checks of the references

- The 14 pairs are verbatim from the .qpa of the measure: each `.vert` and
  `.frag` is byte-equal to the `programs/` pair of the case its
  `.vert.license` names in the `a0efaf66c` measure (rechecked by the
  program hash of `programs.tsv`; they were first taken from the same CTS
  at `349f989f`, as the `.vert.license` says; the shader text does not
  depend on the tip).
- Drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument
  shim` on Mesa 26.2.1's drm-shim (`drm_shim_ref.sh build` from the
  `third_party/mesa-26.2.1/UPSTREAM` tarball, sha256 checked), G610. At
  `7183f6713` every pair was redrawn into scratch and the 14 `expect.json`
  are byte-equal to the committed ones. They were not redrawn at
  `a0efaf66c`: the reference scripts (`tools/mali/deqp_ref.sh`,
  `drm_shim_ref.sh`, `gl_ref.py`) and `third_party/mesa-26.2.1` have not
  changed since `7183f6713`, and Mesa's words do not depend on our tip.
- `.nir.sha` from `tools/mali/nir_refs.sh 'deqp_posvaryres_*'`: 0 written,
  14 unchanged, 0 no draw.
- `tools/mali/g310_check.sh 'deqp_posvaryres_*'`: 14 identical on the
  G310v2 and the G610.
- `tools/mali/route.sh measure` on the 14 at `a0efaf66c`: 14 `REFUSED`
  rows with the texts of section 1.

## Appendix: the 59 cases

"board" is the NanoPC-T6 status of the slices; "next" is probe (a) for PV1
and PV4 (the linked compile alone) and probe (b) for V2 and PV3 (the
writes made constant), empty where no probe was run.

| # | case (`dEQP-GLES2.functional.`) | board | first refusal | site at `a0efaf66c` | step | reference | next (host probe) |
|--:|---|---|---|---|---|---|---|
| 1 | `shaders.random.basic_expression.combined.70` | Fail | `VaryingNotFromAttribute` | `nir.rs:8766` | PV1 | `deqp_posvaryres_constflat_c70` | `ArithConstant` (linked compile alone) |
| 2 | `shaders.random.scalar_conversion.combined.15` | Fail | `VaryingNotFromAttribute` | `nir.rs:8766` | PV1 | `deqp_posvaryres_constflat_s15` | byte-equal (linked compile alone) |
| 3 | `shaders.random.scalar_conversion.combined.37` | Fail | `VaryingNotFromAttribute` | `mod.rs:2259`, then `nir.rs:8718` | PV4 | `deqp_posvaryres_consts_full_s37` | the same text at link (the step itself) |
| 4 | `shaders.indexing.tmp_array.float_const_write_dynamic_loop_read_vertex` | NotSupported | `VaryingNotFromAttribute` | `nir.rs:8742` | P5 (posvary) | `deqp_posvary_loop_phi_array` (same pair) |  |
| 5 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 6 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 7 | `shaders.indexing.matrix_subscript.mat2_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_vsunif_mat2_dynwrite` (same pair) | compiles (constant-index probe) |
| 8 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 9 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 10 | `shaders.indexing.matrix_subscript.mat3_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 11 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 12 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_mat2_dynwrite` / `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 13 | `shaders.indexing.matrix_subscript.mat4_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_posvaryres_mat4_dynw` | compiles (constant-index probe) |
| 14 | `shaders.indexing.tmp_array.float_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 15 | `shaders.indexing.tmp_array.float_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_tmp_vec4_dynw_loop` | compiles (constant-index probe) |
| 16 | `shaders.indexing.tmp_array.float_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 17 | `shaders.indexing.tmp_array.vec2_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 18 | `shaders.indexing.tmp_array.vec2_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_tmp_vec4_dynw_loop` | compiles (constant-index probe) |
| 19 | `shaders.indexing.tmp_array.vec2_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 20 | `shaders.indexing.tmp_array.vec3_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 21 | `shaders.indexing.tmp_array.vec3_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_tmp_vec4_dynw_loop` | compiles (constant-index probe) |
| 22 | `shaders.indexing.tmp_array.vec3_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 23 | `shaders.indexing.tmp_array.vec4_dynamic_write_dynamic_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_tmp_dynwrite` / `deqp_posvaryres_tmp_float_dynw` | compiles (constant-index probe) |
| 24 | `shaders.indexing.tmp_array.vec4_dynamic_write_static_loop_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_posvaryres_tmp_vec4_dynw_loop` | compiles (constant-index probe) |
| 25 | `shaders.indexing.tmp_array.vec4_dynamic_write_static_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_vsunif_tmp_dynwrite` (same pair) | compiles (constant-index probe) |
| 26 | `shaders.indexing.varying_array.float_dynamic_write_dynamic_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 27 | `shaders.indexing.varying_array.float_dynamic_write_dynamic_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 28 | `shaders.indexing.varying_array.float_dynamic_write_static_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `FsVaryingLoad` |
| 29 | `shaders.indexing.varying_array.float_dynamic_write_static_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_posvaryres_vary_float_dynw` | `FsVaryingLoad` |
| 30 | `shaders.indexing.varying_array.vec2_dynamic_write_dynamic_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 31 | `shaders.indexing.varying_array.vec2_dynamic_write_dynamic_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 32 | `shaders.indexing.varying_array.vec2_dynamic_write_static_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `FsVaryingLoad` |
| 33 | `shaders.indexing.varying_array.vec2_dynamic_write_static_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `FsVaryingLoad` |
| 34 | `shaders.indexing.varying_array.vec3_dynamic_write_dynamic_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 35 | `shaders.indexing.varying_array.vec3_dynamic_write_dynamic_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 36 | `shaders.indexing.varying_array.vec3_dynamic_write_static_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `FragColorLane` |
| 37 | `shaders.indexing.varying_array.vec3_dynamic_write_static_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | compiles (constant-index probe) |
| 38 | `shaders.indexing.varying_array.vec4_dynamic_write_dynamic_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 39 | `shaders.indexing.varying_array.vec4_dynamic_write_dynamic_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | `Arithmetic` |
| 40 | `shaders.indexing.varying_array.vec4_dynamic_write_static_loop_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_varying_array` / `deqp_posvaryres_vary_float_dynw` | compiles (constant-index probe) |
| 41 | `shaders.indexing.varying_array.vec4_dynamic_write_static_read` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_vsunif_varying_array` (same pair) | compiles (constant-index probe) |
| 42 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_component_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 43 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_dynamic_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 44 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_static_loop_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 45 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_static_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 46 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_component_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 47 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_dynamic_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 48 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_static_loop_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 49 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_static_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 50 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_component_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 51 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_dynamic_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | `deqp_posvaryres_vec4_dynw_dynr` | compiles (constant-index probe) |
| 52 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_static_loop_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 53 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_static_subscript_read_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | V2 (vsunif) | shape of `deqp_posvaryres_vec4_dynw_dynr` / `deqp_vsunif_vec2_dynwrite` | compiles (constant-index probe) |
| 54 | `shaders.indexing.vector_subscript.vec2_dynamic_subscript_write_direct_read_vertex` | NotSupported | `PositionLane` | `nir.rs:2299` | PV3 (with V2) | `deqp_posvaryres_vec2_dynw_dot` | compiles (constant-index probe) |
| 55 | `shaders.indexing.vector_subscript.vec3_dynamic_subscript_write_direct_read_vertex` | NotSupported | `PositionLane` | `nir.rs:2299` | PV3 (with V2) | `deqp_posvaryres_vec3_dynw_dot` | compiles (constant-index probe) |
| 56 | `shaders.indexing.vector_subscript.vec4_dynamic_subscript_write_direct_read_vertex` | NotSupported | `PositionLane` | `nir.rs:2299` | PV3 (with V2) | `deqp_posvaryres_vec4_dynw_dot` | compiles (constant-index probe) |
| 57 | `shaders.struct.local.loop_struct_array_vertex` | Fail | `VaryingForm` | `nir.rs:8693` | PV2 | `deqp_posvaryres_struct_local_loop` |  |
| 58 | `shaders.struct.uniform.dynamic_loop_struct_array_vertex` | NotSupported | `VaryingForm` | `nir.rs:8693` | PV2 | `deqp_posvaryres_struct_unif_dynloop` |  |
| 59 | `shaders.struct.uniform.loop_struct_array_vertex` | Fail | `VaryingForm` | `nir.rs:8693` | PV2 | `deqp_posvaryres_struct_unif_loop` |  |
