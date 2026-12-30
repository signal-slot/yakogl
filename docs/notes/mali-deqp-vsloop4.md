<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the vertex-shader loop shapes still refused at the tip (vsloop4)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-vsloop4` (issue #20, ROADMAP stage 5). This item adds
references only. It changes no compiler code. The refusal is
`MaliError::LoopVertex`, "Valhall: a loop in a vertex shader is not lowered
yet". The references are `tools/mali/testdata/deqp_vsloop4_*`. The test is
`tests/mali_deqp_e/mali_deqp_vsloop4.rs`: a byte-compare through `tests/mali_ref` per
reference, each one `#[ignore]`d with its refusal, and a non-ignored
`refusals_pinned` that holds each refusal's text.

Everything here is HOST-ONLY. Nothing was run on the NanoPC-T6.

## 1. The measure

`tools/mali/deqp-host-measure.sh --cases <the 196> --slice
tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055` at `f1f8bc63`. The case
list is the 196 cases whose `refusals.tsv` text in those slices is the VS
loop refusal. Features: `gpu-mali shaderc-online no-shader-table
report-es2` on the Linux OSAL, the script's library. Sources: VK-GL-CTS
93bca01, prepared in `$CONNECTED_DEPS_DIR/VK-GL-CTS-host` as the script
documents.

| host outcome at `f1f8bc63` | cases |
|---|---:|
| first refusal is the VS loop refusal | 53 (33 Fail, 20 NotSupported on the board) |
| first refusal is another one (vs, a constant product Mesa's algebraic rules move or fold, `367:CONST_FOLD`) | 6 (`shaders.invariance.*.loop_*`) |
| no refusal on the host | 137 |

`measure-402-mid5` counted 39 at `758a4bb0a`. This item did not reconcile
the two counts. The 53 here include the 18 `indexing.vector_subscript`
cases, which are NotSupported on the board. The 53 counts board Fail and
NotSupported alike.

## 2. Which of the 53 are covered

The vertex source of each of the 53 cases, verbatim from the host `.qpa`,
was compared byte for byte with every `tools/mali/testdata/*.vert`.

| group | cases | covered by |
|---|---:|---|
| `loops.{for,while,do_while}_{uniform,dynamic}_iterations.{nested,nested_sequence,nested_tricky_dataflow_1,nested_tricky_dataflow_2,conditional_break,mixed_break_continue}_vertex` | 30 | 28 a byte-equal source among `deqp_loops2_vs_*`, `deqp_vsloop_*`, `deqp_vsloop2_*`. The other two are `{while,do_while}_uniform_iterations.nested_tricky_dataflow_2`. That shape is drawn by four references of the other loop and bound combinations (`deqp_loops2_vs_for_{uni,dyn}_nested_tricky_dataflow_2`, `deqp_vsloop_do_dyn_nested_tricky_dataflow_2`, `deqp_vsloop2_wh_dyn_nested_tricky_dataflow_2`), so it is skipped. |
| `return.return_in_{dynamic,static}_loop_*_vertex` | 4 | byte-equal `deqp_loops2_vs_ret_*`, `deqp_vsloop_ret_dynamic_loop_always` |
| `functions.control_flow.{mixed_return_break_continue,return_after_loop_sequence}_vertex` | 2 | byte-equal `deqp_loops2_vs_fn_*`, `deqp_loops3_vs_fn_*` |
| `struct.uniform.dynamic_loop_nested_struct_array_vertex` | 1 | byte-equal `deqp_vsloop2_struct_dyn_nested_array` |
| `indexing.vector_subscript.vec{2,3,4}_dynamic_loop_subscript_write_*_read_vertex` | 18 | 4 byte-equal sources (`deqp_idxloc_vs_vec3_dl_component`, `deqp_loops2_vs_idx_vec_{w_direct,dldl,w_dynsub}`). The other 14 are section 3. |

The `sequence` shape (LP7's `loops.*.sequence_vertex`) is not among the 53,
and `lower-vsloop-seq` handles it. It is not drawn here.

## 3. The shapes (HOST-ONLY shape table)

The 18 `vector_subscript` cases are the V4 group of
`docs/notes/mali-deqp-idxloc.md`: a `mediump vecN tmp` written as
`tmp[i] = coords.x` in a `for (int i = 0; i < ui_N; i++)` loop, then read
in one of six ways. All 18 were drawn on the shim. Mesa gives nine distinct
`vs.varying` programs, compared word for word. Two of the nine are already
referenced. The other seven are the shapes here.

| shape | reference | cases (read kind), HOST-ONLY first refusal `LoopVertex` | board at `8ff01055` | Mesa 26.2.1 `vs.varying` |
|---|---|---|---|---|
| VL4-A | `deqp_vsloop4_idx_vec2_dl_static` | vec2 `static_subscript`, `static_loop_subscript`, `component`, `direct` (4) | 4 NS | 1 loop kept, 25 words |
| VL4-B | `deqp_vsloop4_idx_vec2_dl_dl` | vec2 `dynamic_loop_subscript` (1) | 1 NS | 2 loops kept, 33 words |
| VL4-C | `deqp_vsloop4_idx_vec2_dl_dynsub` | vec2 `dynamic_subscript` (1) | 1 NS | 1 loop kept, 30 words |
| VL4-D | `deqp_vsloop4_idx_vec3_dl_direct` | vec3 `direct` (1) | 1 NS | 1 loop kept, 33 words |
| VL4-E | `deqp_vsloop4_idx_vec3_dl_dl` | vec3 `dynamic_loop_subscript` (1) | 1 NS | 2 loops kept, 42 words |
| VL4-F | `deqp_vsloop4_idx_vec3_dl_dynsub` | vec3 `dynamic_subscript` (1) | 1 NS | 1 loop kept, 46 words |
| VL4-G | `deqp_vsloop4_idx_vec4_dl_static` | vec4 `static_subscript`, `static_loop_subscript`, `component` (3) | 3 NS | 1 loop kept, 36 words |
| covered | `deqp_idxloc_vs_vec3_dl_component` | vec3 `component`, `static_subscript`, `static_loop_subscript` (3) | 3 NS | 1 loop kept, 33 words (the same words for all three) |
| covered | `deqp_loops2_vs_idx_vec_{w_direct,dldl,w_dynsub}` | vec4 `direct`, `dynamic_loop_subscript`, `dynamic_subscript` (3) | 3 NS | byte-equal sources |

Every `vs.position` is 24 words with no loop, and every `fs.fragment` is 8.
Each case's board status is NotSupported, and its board text is the VS
loop refusal itself. "Loops kept" counts the back edges (`BRANCHZ.eq.reconverge 0x0, offset:-N`).

## 4. What Mesa does

All seven references were drawn with
`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_vsloop4_<name> --instrument shim`.
The shim is `$CONNECTED_DEPS_DIR/mesa-shim`, built with
`drm_shim_ref.sh build` from the 26.2.1 tarball (sha256 as in
`third_party/mesa-26.2.1/UPSTREAM`), with `LLVM_DIR=/usr/lib/llvm-21`.
Self-checks on the same shim:

- `deqp_vsloop3_wh_dyn_sequence` was drawn again, and its `.expect.json`
  was byte-equal to the committed one.
- The drawn regions of the four covered programs equal those of
  `deqp_idxloc_vs_vec3_dl_component` and
  `deqp_loops2_vs_idx_vec_{w_direct,dldl,w_dynsub}`. Only the `trace`
  name differs.
- Each `.nir.sha` is from `tools/mali/nir_refs.sh`.
  `deqp_idxloc_vs_vec3_dl_component` came out `SAME`.

The write loop is the same kept loop in all seven:

- The bound test is `ICMP_OR.s32.ge.m1` against the uniform, then a
  forward `BRANCHZ.reconverge`.
- `tmp` is carried as fp16 pairs.
- The write `tmp[i] = coords.x` is an `ICMP_OR.u32.eq.m1` of the counter
  against byte constants (`0x0`, `0x1000000.b3`, `0x3020100.b2`/`.b3`).
  The masks are packed by `MKVEC.v2i16` into the mask of a
  `MUX.v2i16 tmp, tmp, coords.h00, mask`.
- `coords = coords.yx… * 0.5` is `FMA.v2f16 …, 0x38000000.h11, 0x0.neg`.
  For vec3 and vec4 it is followed by an `MKVEC.v2i16` lane rotation (in
  `idx_vec3_dl_dynsub`, also a `U16_TO_U32`).
- The back edge is an unconditional `BRANCHZ.eq.reconverge 0x0`.

What follows the loop:

- **VL4-A and VL4-G** (constant lanes): `FADD.v2f16` of the pair halves
  (`r.h00`, `r.h11`), then `F16_TO_F32` and the three `STORE.i32.estream`.
  The read kinds `component`, `direct`, `static_subscript` and the
  constant-bound `static_loop_subscript` (unrolled) give the same words.
- **VL4-D** (vec3 `direct`): the same loop as the covered vec3 `component`
  program. Its words differ from that program's only in the two
  `FADD.v2f16` after the loop, which sum the lanes in another order
  (`r2.h11, r3.h00`, then `r2.h00`).
- **VL4-B and VL4-E** (a second run-time loop): a second kept loop of the
  same form. It reads `tmp[i]` by an `ICMP_OR.s32.lt.m1` ladder into
  `MUX.v2i16` and accumulates with `FADD.v2f16`.
- **VL4-C and VL4-F** (a run-time index `tmp[ui_k]`): no second loop. Each
  read is an `ICMP_OR.s32.lt.m1` ladder of the index uniform against byte
  constants, into `MUX.v2i16` over the carried pairs.

## 5. What a lowering needs

These are notes for `proto-vsloop4`, not a design.

- **Site.** At `f1f8bc63` all seven refuse in the vertex walk with
  `LoopVertex`. The site was not instrumented for this item.
- **The kept write loop with a run-time-indexed write.** The vertex walk
  must carry a `mediump vecN` local whose lanes the body writes by
  `i == k` masks. That is the fragment F6 form of
  `docs/notes/mali-deqp-idxloc.md` (`deqp_idxloc_fs_vec2_dl_static`, the
  same ladder) on the vertex side, with the kept-loop cap's words
  (`docs/notes/mali-deqp-vsloop2.md`).
  - vec2 is one pair (VL4-A, B, C).
  - vec3 is a pair plus a lone half (VL4-D, E, F).
  - vec4 is two pairs (VL4-G and the covered vec4 references).
- **The reads after the loop**, by kind:
  - constant lanes: VL4-A, D, G;
  - a second kept loop, which is LP7's "after the first": VL4-B, E;
  - a run-time index ladder: VL4-C, F.

  The second-loop reads share LP7's sequence half with `lower-vsloop-seq`.
  They should come after it.

Counts: lowering all seven shapes frees 12 cases from the VS loop refusal.
With the two covered programs it would free all 18 `vector_subscript`
cases. All 18 are NotSupported on the board, so none is Fail.

## 6. The lowering (plan #402 `lower-vsloop4`)

The vertex walk takes all seven references and the four covered programs
(`deqp_idxloc_vs_vec3_dl_component`,
`deqp_loops2_vs_idx_vec_{dldl,w_direct,w_dynsub}`). None is refused now.
The diff is proto-vsloop4's (sha256 `c01aa0ce…`), plus the order steps
below. The parts, all in `src/shaderc/online/mali/nir.rs` unless named:

- `vs_kept_begin`: a mediump vector that the body reads before it writes
  it is carried as fp16 pairs from 0. A vec3's third lane is one lone fp16
  half (`VS_LONE`), narrowed alone (`SCALAR_F2F16`, so `LD_ATTR_IMM.v3`).
  A mediump float that starts from a constant is a 16-bit phi when the
  body reads fp16 lanes (the second loop's `res += tmp[i]`).
- `vs_pair_bcsel16`: the two selects of a lane write are one
  `MUX.v2i16` over the masks' `MKVEC.v2i16`.
- `vs_bisect16`: a run-time read `tmp[k]` is Mesa's `ilt` bisection.
- `vs_alu16_by_source`: `coords.yzx * 0.5` is one op per carried value.
- A mediump `dot(v, vec3(1.0))` of fp16 lanes is a 16-bit add chain.
- A varying lane that is a widened fp16 value is stored on its own.
- `select.rs`: a `vec2` of one pair's halves is a swizzle, and a 32-bit
  mask in a 16-bit `vec2` is read at `.h0`.

Mesa's NIR, printed by the drm-shim (`BIFROST_MESA_DEBUG=shaders` through
`drm_shim_ref.sh run`), fixed three orders. The walk now produces each one:

- **Compares of a lane write's mask.** For a vec3 or vec4 they stand right
  before the mask's `vec2`, the higher lane first (`ieq 1`, `ieq 0`; then
  `ieq 3`, `ieq 2`). For a vec2 the lower lane comes first
  (`vs_mask_compares`).
- **Joined fp16 ops.** One that `nir_opt_vectorize` joins stands where its
  earlier lane stood: `fmul %10.yx`, then the lone `fmul %11`.
- **The latch `vec2`.** The `vec2` of two arithmetic results stands after
  the counter's step, and a vec3's lone half comes after the pairs:
  `iadd`, `vec2 %25.x, %26`, `mov %25.y`.

Verdicts (`vs.varying` words, ours/Mesa's; the other regions equal Mesa's):

| reference | words | verdict |
|---|---|---|
| VL4-A `idx_vec2_dl_static` | 28/25 | Mesa's words plus the cap's (`CapEdit` unit test) |
| VL4-B `idx_vec2_dl_dl` | 39/33 | Mesa's words plus two caps (`CapEdit` unit test) |
| VL4-C `idx_vec2_dl_dynsub` | 33/30 | Mesa's words plus the cap's (`CapEdit` unit test) |
| VL4-D `idx_vec3_dl_direct` | 36/33 | Mesa's instructions plus the cap's, some in another order |
| VL4-E `idx_vec3_dl_dl` | 48/42 | the same, with two caps |
| VL4-F `idx_vec3_dl_dynsub` | 49/46 | the same as D |
| VL4-G `idx_vec4_dl_static` | 39/36 | the same as D |

What D to G still lack is the back end's schedule, not the walk. Our IR
for D's write-loop body, before scheduling, is now Mesa's BIR (the same
instructions in the same order, without Mesa's two phi-copy `MOV.i32`s).
Mesa's `bi_pressure_schedule` reorders that block: the lone lane's compare
and `MUX.v2i16` before the pair's `MUX.v2i16`, the FMAs swapped, the
counter's step last. Our `sched.rs` makes exactly that bottom-up order,
but drops it, because its maximum pressure (2) is not below the original
order's (2). Counting Mesa's printed BIR by hand gives the same 2 and 2.
So what Mesa's scheduler sees must differ from the printed BIR (a pass
between the print and the schedule, or the liveness it uses). The next
step is to print `bi_pressure_schedule`'s input and its two maxima in
the drm-shim.
