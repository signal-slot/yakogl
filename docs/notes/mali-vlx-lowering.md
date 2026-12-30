<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# VL-X: the 26 vertex-loop cases without a step (plan #387 item `vlx-refs`)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `05ca62d`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

`docs/notes/mali-lowering-schedule.md` 5.6b lists VL-X as 26 NotSupported
vertex cases that no note holds. This note draws their shapes against Mesa
26.2.1, says for each whether 5b's VL-V3 (kept loop, `vs_kept_begin` /
`vs_kept_end`) or VL-V6 (vector subscript writes in a kept loop) covers it,
and orders the steps. No compiler change; the references are
`tools/mali/testdata/deqp_vlx_*` (drm-shim, `deqp_ref.sh --instrument shim`),
pinned by `tests/mali_deqp_e/mali_deqp_vlx.rs`. The sources are rebuilt from
`es2fShaderIndexingTests.cpp` and `es2fShaderStructTests.cpp` of VK-GL-CTS
05ca62d, not from a `.qpa`. Self-check: `deqp_loops2_vs_idx_mat3_dynw_dlr`
drawn again came out byte-equal; the new sources differ from the committed
`deqp_loops2_vs_idx_*` ones only in the type and its padding (diff). Each
`.nir.sha` is from `tools/mali/nir_refs.sh`. G310 = G610 words
(`mali-g310-vs-g610.md`), so the references serve both boards.

## 1. The 26 cases

| group | cases | references | state at the tip |
|---|---:|---|---|
| `loops.{for,while,do_while}_{uniform,dynamic}_iterations.{sequence,function_call_inout}_vertex` | 12 | **already drawn**: `deqp_loops2_vs_*_{sequence,function_call_inout}` and `deqp_vsloop3_*` (`mali-deqp-vsloop3.md`), so the "no reference" of the schedule is out of date for these | `function_call_inout` 6: compile since vsloop3's step, 3 byte-equal but for the cap, 3 more in `mali_deqp_loops2`; `sequence` 6: refused `LoopVertex`. Owner: 5b VL-V5 (sequenced kept loops) |
| `indexing.tmp_array.{float,vec2,vec3,vec4}_dynamic_write_dynamic_loop_read_vertex` | 4 | `deqp_loops2_vs_idx_tmp_{float,vec4}_dynw_dlr`, new `deqp_vlx_tmp_{vec2,vec3}_dynw_dlr` | compile, other words (section 2, X1) |
| `indexing.matrix_subscript.{mat2,mat3,mat4}_dynamic_write_dynamic_loop_read_vertex` | 3 | `deqp_loops2_vs_idx_mat3_dynw_dlr`, new `deqp_vlx_mat{2,4}_dynw_dlr` | compile, other words (X1) |
| `indexing.vector_subscript.{vec2,vec3,vec4}_dynamic_subscript_write_dynamic_loop_subscript_read_vertex` | 3 | `deqp_loops2_vs_idx_vec3_dynsubw_dlr`, new `deqp_vlx_vec_vec{2,4}_dynsubw_dlr` | refused `EqualLanes` (X2) |
| `struct.local.{dynamic_loop_assignment,nested_dynamic_loop_assignment}_vertex` | 2 | new `deqp_vlx_struct_local_{dynamic_loop_assignment,nested_dynamic_loop_assignment}` | refused "a varying lane computed from no attribute" (X3) |
| `struct.local.dynamic_loop_nested_struct_array_vertex`, `struct.uniform.dynamic_loop_nested_struct_array_vertex` | 2 | new `deqp_vlx_struct_local_dynamic_loop_nested_struct_array`; `deqp_vsloop2_struct_dyn_nested_array` (byte-equal source of the uniform one) | refused `LoopVertex` (X4 = 5b VL-V7's `struct_dyn_nested_array`) |
| `struct.local.dynamic_loop_struct_array_vertex`, `struct.uniform.dynamic_loop_struct_array_vertex` | 2 | new `deqp_vlx_struct_local_dynamic_loop_struct_array`; `deqp_posvaryres_struct_unif_dloop` (byte-equal source of the uniform one) | local refused `LoopVertex`; uniform compiles with other words (X5) |

The schedule says "struct `dynamic_loop_*` 4" and "vector/matrix/array 10":
the generator has 6 struct cases whose name starts or contains
`dynamic_loop` and the vector, matrix and array groups hold 3 + 3 + 4 = 10, so
the 26 is 12 + 10 + 4 with 2 of the 6 struct cases not counted. Which 4 of the 6
are NotSupported on the board was not measured (no board run in this item);
all 6 have a reference, so the count does not matter for the steps. The
vector group is the three `dynamic_subscript` writes, the only
`vector_subscript` shape with a `dynamic_loop` read and a dynamic write.

## 2. What Mesa does, per shape (vs.varying program, G610)

Counted on the references' `vs.varying` text:

| reference | words | back edge | fwd branch | MUX | ICMP | shape |
|---|---:|---:|---:|---:|---:|---|
| `tmp_vec2_dynw_dlr` | 76 | 0 | 0 | 17 | 14 | unrolled ladder, fp16 pairs |
| `tmp_vec3_dynw_dlr` | 99 | 0 | 0 | 34 | 14 | unrolled ladder |
| `mat2_dynw_dlr` | 35 | 0 | 0 | 5 | 4 | unrolled ladder (`ui_two` bound) |
| `mat4_dynw_dlr` | 107 | 0 | 0 | 34 | 14 | unrolled ladder |
| `vec_vec2_dynsubw_dlr` | 28 | 1 | 1 | 2 | 4 | **kept** loop, `MUX.v2i16` in the body |
| `vec_vec4_dynsubw_dlr` | 54 | 1 | 1 | 9 | 16 | kept loop |
| `struct_local_dynamic_loop_assignment` | 29 | 1 | 1 | 0 | 2 | kept loop, 4 `CSEL` per pass |
| `struct_local_nested_dynamic_loop_assignment` | 28 | 1 | 1 | 0 | 2 | kept loop, `CSEL`s |
| `struct_local_dynamic_loop_nested_struct_array` | 88 | 1 | 1 | 16 | 6 | kept loop, fp16 pairs |
| `struct_local_dynamic_loop_struct_array` | 26 | 0 | 0 | 0 | 3 | unrolled, `ICMP` + `CSEL` ladder |

- **Ladders (tmp array, matrix).** The `for (i < ui_n)` loop reads a
  4-element array (3 for mat3): Mesa unrolls it to the array length, each
  pass guarded by `ICMP_OR.s32.lt.m1 k, ui_n`, and the dynamic-index write
  `arr[ui_k] = v` becomes `ICMP_OR.u32.eq` + `MUX.v2i16` over fp16 pairs
  (`mat2`: words 6-16). There is no loop, so VL-V3 does not apply; this is the
  same family as the fragment ladders of `mali-deqp-idxloc.md` F2/F3 and the
  `IDX_DIFFERS` pins of `tests/mali_deqp_nir/mali_deqp_loops2.rs`. Ours compiles them (plan
  #377 `lower-dynwrite`) with other words: fp32 `FADD.f32`/`CSEL` per element
  and a loop (`BRANCHZ.reconverge offset:7` / `BRANCHZ.eq offset:-11` in `mat2`),
  41/35, 119/107, 82/76 and 100/99 words (mat2, mat4, tmp vec2, tmp vec3), and
  the FAU lacks Mesa's fp16 constant pairs (`0x7e007e00`, `0x30003000`, ...).
- **Vector subscript.** The write is a dynamic subscript (ladder of
  `ICMP_OR.u32.eq` + `MUX.v2i16`, words 3-7 of vec2) and the read a loop that
  Mesa **keeps** (`ui_two`/`ui_four` is the vector length, but the vector read
  is not unrolled): one exit, one back edge, `ICMP_OR.s32.lt` + `MUX.v2i16` of
  the element in the body. `v_color = vec3(res)` writes three equal lanes, so
  the first refusal today is `EqualLanes` before the loop is reached.
- **Struct, assignment forms.** `S s = S(coords...); for (...) if (i ==
  ui_one) s = S(...)`: a kept loop of four `CSEL.u32.eq` (the `if` is an
  select on the loop-carried `s`); one output lane (`s.c`, an int) is the
  uniform `ui_zero`/`ui_one` or the converted counter, a lane that comes from
  no attribute, which is the refusal today.
- **Struct arrays.** local `dynamic_loop_nested_struct_array`: kept loop,
  fp16 `MKVEC.v2i16`/`MUX` of 16 selects. local `dynamic_loop_struct_array`:
  unrolled to the array length (3), `ICMP` against `ui_three` and `CSEL`
  per pass. Uniform nested array: 110 words, one kept outer loop and the inner
  loop unrolled with guarded loads (`mali-deqp-vsloop2.md` section 5, the
  `deqp_vsloop2_struct_dyn_nested_array` row). Uniform struct array: no loop,
  two forward `BRANCHZ.eq.reconverge` guarding uniform loads, 40 words.

## 3. Steps

| step | shapes | covered by | needs |
|---|---|---|---|
| **X0** (not new) | the 12 `iterations` cases | VL-V5 (sequence), the landed vsloop3 step (inout) | nothing here; update the schedule line: all 12 have references |
| **X1** vertex ladder from an unrolled uniform-bound loop | tmp array 4, matrix 3 (7 cases, and idxloc V2/V3 with 11 more) | **neither V3 nor V6**: Mesa has no loop. Own step, sibling of the fragment ladder FS-FR1 | the fp16 ladder words of FS-FR1 (`ICMP_OR.s32.lt.m1` against the bound, `MUX.v2i16`, fp16 constants in the FAU), VP-VC2 (mediump compare/uniform), then retire the fp32 kept loop of `lower-dynwrite` for a loop whose bound is the array length |
| **X2** vector subscript with a dynamic write and a kept loop read | vec2, vec3, vec4 (3) | **VL-V6** (write ladder inside/before a kept loop) on top of VL-V3 | VL-V3's kept walk, plus the `EqualLanes` varying step of `mali-varydup-lowering.md` (three equal lanes of `vec3(res)`, which is what blocks the compile today) |
| **X3** struct assignment in a kept loop | `struct.local.{dynamic_loop_assignment,nested_dynamic_loop_assignment}` (2) | VL-V3 (kept loop with `CSEL` carried values, no `MUX.v2i16`), **not V6** | the "varying lane from no attribute" step (posvary P-series: `s.c` is a uniform/int lane), `S32_TO_F32` of the carried int |
| **X4** kept loop with struct array selects | local and uniform `dynamic_loop_nested_struct_array` (2) | **VL-V7** (`struct_dyn_nested_array` of the schedule) after VL-V3/V5; V6 not needed | VL-V3, fp16 `MKVEC`/`MUX` pairs in the carried state; for the uniform one the guarded inner-loop loads of `mali-deqp-vsloop2.md` |
| **X5** unrolled struct array loop | local and uniform `dynamic_loop_struct_array` (2) | **neither**: unrolled in Mesa. Same unroll-and-guard as X1 for ints (`ICMP` + `CSEL`, no `MUX.v2i16`); the uniform one is the F4 "branches" form | VL-V1b/IndexedLocal unroll; the uniform one is already in `deqp_posvaryres_struct_unif_dloop`'s step (PV4b/posvaryres) |

Order inside the loop owner's train: X0 as VL-V3/V5 land; **X2** and **X4**
right after VL-V3 (they are V6 and V7 with these references); **X3** after
the posvary no-attribute step; **X1** and **X5** are not kept-loop work and
are best placed with FS-FR1 (ladder words) in 5c, since they share one
ladder lowering and its fp16 constants.

Cases: X0 12, X2 3, X3 2, X4 2 (V3/V5/V6/V7 chain, 19); X1 7, X5 2 (ladder
family, 9). That is 28 because the struct group has 6 cases here and only 4
of them are in the 26.

## 4. Observation not acted on

`deqp_posvaryres_struct_unif_dloop` (the uniform struct array,
`struct.uniform.dynamic_loop_struct_array_vertex`) compiles at the tip to 22
words with no guard, where Mesa has 40 with two guarded uniform-array loads
and an `ICMP` per pass against `ui_three`: ours loads all three elements
whatever `ui_three` is. This could be a wrong-pixels risk when `ui_three` is below 3 (the dEQP draw
sets 3, so it would agree); not investigated here.

## 5. Pins

`tests/mali_deqp_e/mali_deqp_vlx.rs`: `refusals_pinned` (7 refusals, text),
`compiled_differs_pinned` (4 compiled references, `vs.varying` word counts
ours/Mesa), `references_listed` (every `deqp_vlx_*` has a pin; the 12
`iterations` references and the 2 shared ones exist). One `#[ignore]`d
`assert_matches` per reference names its step. A lowering moves the pin of the
reference it takes and removes its `#[ignore]`.
