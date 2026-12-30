<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the vertex-shader loop cases no reference draws (loopvs)

Plan #402 item `ref-loopvs2` (issue #20, ROADMAP stage 5). This item adds
references only. It changes no compiler code. The refusal is
`MaliError::LoopVertex`, "Valhall: a loop in a vertex shader is not lowered
yet". The references are `tools/mali/testdata/deqp_loopvs_*`. The test is
`tests/mali_deqp_d/mali_deqp_loopvs.rs`: a byte-compare through `tests/mali_ref` per
reference, each one `#[ignore]`d with its refusal, and a non-ignored
`refusals_pinned` that holds each refusal's text.

Everything here is HOST-ONLY. Nothing was run on the NanoPC-T6.

## 1. The case list

The list is plan #402 item `proto-vsloop-old`'s HOST-ONLY measure at
`7a91313bb`: `tools/mali/deqp-host-measure.sh` over the four
`tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` slices, VK-GL-CTS
93bca01. 61 cases first refuse with the VS loop refusal (39 Fail, 22
NotSupported on the board). Two groups have their own items: the 18
NotSupported `indexing.vector_subscript.*` cases (`lower-vsloop4`,
`deqp_vsloop4_*`) and the 6 Fail `sequence` cases (`lower-vsloop-seq`).
That leaves 37 cases (33 Fail, 4 NotSupported). A case maps to a reference
when its vertex source is byte-equal to a `tools/mali/testdata/deqp_*.vert`.
This item did not run the measure again. The slices' logs hold the refusal
texts but not the shader sources.

## 2. The mapping

Case names are after `dEQP-GLES2.functional.shaders.` and all end in
`_vertex`. References are after `tools/mali/testdata/deqp_`.

| group | case | board at `8ff01055` | reference |
|---|---|---|---|
| G1 nested | loops.for_uniform_iterations.nested | Fail | loops2_vs_for_uni_nested |
| G1 nested | loops.for_uniform_iterations.nested_sequence | Fail | loops2_vs_for_uni_nested_sequence |
| G1 nested | loops.for_dynamic_iterations.nested | Fail | loops2_vs_for_dyn_nested |
| G1 nested | loops.for_dynamic_iterations.nested_sequence | Fail | loops2_vs_for_dyn_nested_sequence |
| G1 nested | loops.for_uniform_iterations.nested_tricky_dataflow_1 | Fail | loops2_vs_for_uni_nested_tricky_dataflow_1 |
| G1 nested | loops.for_uniform_iterations.nested_tricky_dataflow_2 | Fail | loops2_vs_for_uni_nested_tricky_dataflow_2 |
| G1 nested | loops.for_dynamic_iterations.nested_tricky_dataflow_1 | Fail | vsloop_for_dyn_nested_tricky_dataflow_1 |
| G1 nested | loops.for_dynamic_iterations.nested_tricky_dataflow_2 | Fail | loops2_vs_for_dyn_nested_tricky_dataflow_2 |
| G1 nested | loops.while_uniform_iterations.nested | Fail | loops2_vs_wh_uni_nested |
| G1 nested | loops.while_uniform_iterations.nested_sequence | Fail | loops2_vs_wh_uni_nested_sequence |
| G1 nested | loops.while_uniform_iterations.nested_tricky_dataflow_1 | Fail | vsloop_wh_uni_nested_tricky_dataflow_1 |
| G1 nested | loops.while_uniform_iterations.nested_tricky_dataflow_2 | Fail | **loopvs_wh_uni_nested_tricky_dataflow_2 (new, LV2)** |
| G1 nested | loops.while_dynamic_iterations.nested | Fail | loops2_vs_wh_dyn_nested |
| G1 nested | loops.while_dynamic_iterations.nested_sequence | Fail | loops2_vs_wh_dyn_nested_sequence |
| G1 nested | loops.while_dynamic_iterations.nested_tricky_dataflow_1 | Fail | loops2_vs_wh_dyn_nested_tricky_dataflow_1 |
| G1 nested | loops.while_dynamic_iterations.nested_tricky_dataflow_2 | Fail | vsloop2_wh_dyn_nested_tricky_dataflow_2 |
| G1 nested | loops.do_while_uniform_iterations.nested | Fail | loops2_vs_do_uni_nested |
| G1 nested | loops.do_while_uniform_iterations.nested_sequence | Fail | vsloop_do_uni_nested_sequence |
| G1 nested | loops.do_while_uniform_iterations.nested_tricky_dataflow_1 | Fail | loops2_vs_do_uni_nested_tricky_dataflow_1 |
| G1 nested | loops.do_while_uniform_iterations.nested_tricky_dataflow_2 | Fail | **loopvs_do_uni_nested_tricky_dataflow_2 (new, LV1)** |
| G1 nested | loops.do_while_dynamic_iterations.nested | Fail | loops2_vs_do_dyn_nested |
| G1 nested | loops.do_while_dynamic_iterations.nested_sequence | Fail | loops2_vs_do_dyn_nested_sequence |
| G1 nested | loops.do_while_dynamic_iterations.nested_tricky_dataflow_1 | Fail | vsloop2_do_dyn_nested_tricky_dataflow_1 |
| G1 nested | loops.do_while_dynamic_iterations.nested_tricky_dataflow_2 | Fail | vsloop_do_dyn_nested_tricky_dataflow_2 |
| G2 break/continue | loops.do_while_uniform_iterations.conditional_break | Fail | loops2_vs_do_uni_conditional_break |
| G2 break/continue | loops.do_while_dynamic_iterations.conditional_break | Fail | loops2_vs_do_dyn_conditional_break |
| G2 break/continue | loops.do_while_uniform_iterations.mixed_break_continue | Fail | vsloop_do_uni_mixed_break_continue |
| G2 break/continue | loops.do_while_dynamic_iterations.mixed_break_continue | Fail | loops2_vs_do_dyn_mixed_break_continue |
| G3 return | return.return_in_dynamic_loop_always | Fail | vsloop_ret_dynamic_loop_always |
| G3 return | return.return_in_dynamic_loop_dynamic | Fail | loops2_vs_ret_dyn |
| G3 return | return.return_in_dynamic_loop_never | Fail | loops2_vs_ret_dynamic_loop_never |
| G3 return | return.return_in_static_loop_dynamic | Fail | loops2_vs_ret_static_dyn |
| G4 functions | functions.control_flow.mixed_return_break_continue | Fail | loops2_vs_fn_mixed, loops3_vs_fn_mixed |
| G4 functions | functions.control_flow.return_after_loop_sequence | NotSupported | loops2_vs_fn_after_seq, loops3_vs_fn_after_seq |
| G5 struct arrays | struct.local.dynamic_loop_struct_array | NotSupported | vlx_struct_local_dynamic_loop_struct_array |
| G5 struct arrays | struct.local.dynamic_loop_nested_struct_array | NotSupported | vlx_struct_local_dynamic_loop_nested_struct_array |
| G5 struct arrays | struct.uniform.dynamic_loop_nested_struct_array | NotSupported | vsloop2_struct_dyn_nested_array |

35 cases have a byte-equal source. The two in bold had none.

## 3. Why the two are new shapes

`proto-vsloop-old` and `ref-vsloop4` both said the two were covered by the
`nested_tricky_dataflow_2` references of the other loop and bound
combinations. Drawn on the shim, they are not: each one's Mesa
`vs.varying` program equals no earlier reference's, and they also differ from
each other. `vs.position` (24 words) and `fs.fragment` (8 words) are
the same as every sibling's.

| reference | Mesa `vs.varying` | compared with |
|---|---|---|
| `deqp_loops2_vs_do_con_nested_tricky_dataflow_2` | 11 words (unrolled) | differs |
| `deqp_loops2_vs_for_dyn_nested_tricky_dataflow_2`, `deqp_vsloop2_wh_dyn_…`, `deqp_vsloop_do_dyn_…` | 37 words (the `one * ui_N` `IMUL`s) | differ |
| `deqp_loops2_vs_for_uni_nested_tricky_dataflow_2` | 31 words | differs from LV1 at words 4-16, 18-20, 22-26 and 29-30, from LV2 at words 5-16 |
| **LV1** `deqp_loopvs_do_uni_nested_tricky_dataflow_2` | 31 words, 2 loops kept | new |
| **LV2** `deqp_loopvs_wh_uni_nested_tricky_dataflow_2` | 31 words, 2 loops kept | new; the same as `for_uni` except words 5-16 (the outer loop's head and the inner loop), so it is the nearest to an existing reference |

- **LV1** (`do { res = coords.wxyz; j = 0; while (j++ < ui_two) res = res.yzwx; coords = res; } while (++i < ui_three);`):
  the outer test is at the latch, so Mesa's outer header has no compare.
- **LV2** (`while (i++ < ui_three) { ...same body... }`): the outer
  `i++` is in the header after the compare (`IADD_IMM.i32 r2, r2^, #0x1`
  between the `ICMP_OR` and the `BRANCHZ`). `proto-vsloop-old` refuses
  this on purpose in its `vs_split_alu_of_phi` gate.

## 4. The references

`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_loopvs_<shape>
--instrument shim` (Mesa 26.2.1 drm-shim, `$CONNECTED_DEPS_DIR/mesa-shim`,
`--uniform-values`). The `.nir.sha` files come from `tools/mali/nir_refs.sh
'deqp_loopvs_*'`. As a self-check, `deqp_vsloop_do_dyn_nested_tricky_dataflow_2`
was drawn again the same way and gave its committed `expect.json`,
`trace` aside.

The sources are rebuilt from `createSpecialLoopCase` in
`modules/gles2/functional/es2fShaderLoopTests.cpp` (VK-GL-CTS 93bca01,
`LOOPCOUNT_UNIFORM`). The rebuild is the `dynamic` twin's committed
source without the `a_one` attribute and the `one` local, and with `ui_N`
in place of `one*ui_N`. That is the only difference the generator makes
between `LOOPCOUNT_DYNAMIC` and `LOOPCOUNT_UNIFORM` for this case. The
fragment shader is the siblings' own, byte for byte.

At the tip (`3e5216d1b`) both are refused with "Valhall: a loop in a
vertex shader is not lowered yet". A lowering that takes them compares
them the way the other kept-loop references are compared: Mesa's words
plus the loop cap's (`CapEdit` in `src/shaderc/online/mali/tests.rs`). It
then moves them from `REFUSED` to a matched table in
`tests/mali_deqp_d/mali_deqp_loopvs.rs`, as `tests/mali_deqp_nir/mali_deqp_vsloop3.rs` does.
