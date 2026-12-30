<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Mali (Valhall, v10): the dEQP-GLES2 vertex-shader `sequence` and `function_call_inout` loops

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `05ca62d`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Plan #402 item `ref-vsloop3` (issue #20, ROADMAP stage 5). This item adds
references only. It changes no compiler code. The refusal is
`MaliError::LoopVertex`, "Valhall: a loop in a vertex shader is not lowered
yet". Two vertex loop shapes are in neither design:
`docs/notes/mali-deqp-vsloop.md` (step 1, the loops Mesa unrolls) and
`docs/notes/mali-deqp-vsloop2.md` (step 2, the loops Mesa keeps). They are
`loops.*.sequence_vertex` and `loops.*.function_call_inout_vertex`.
`docs/notes/mali-loops2-lowering.md` covers them as parts of its steps LP7
and LP6. This note gives both shapes complete reference sets and names the
refusal site of each at the tip.

The references are `tools/mali/testdata/deqp_vsloop3_*`. The test is
`tests/mali_deqp_nir/mali_deqp_vsloop3.rs`: a byte-compare through `tests/mali_ref` per
reference, with its `MATCHED` word counts and a `refusals_pinned` test that
holds each refusal's exact text. After `lower-vsloop3` (section 5) and
`lower-vsloop-seq` (section 6) all six references compile and none is
refused.

## 1. The cases

All 12 vertex cases of the two shapes (`{for,while,do_while}` x
`{uniform,dynamic}` iterations) are Fail on the board at `8ff01055`. The
`constant_iterations` twins pass. None of the 12 appear among the 196 VS loop
refusals of `tools/cts/log/2026-11-24-t6-gles2-S{1..4}-8ff01055/refusals.tsv`,
because at `8ff01055` they stopped earlier at a vertex uniform refusal:

| board refusal at `8ff01055` | cases |
|---|---:|
| "a uniform other than a float, vec2, vec3, vec4 or mat4" (the `dynamic` ones) | 6 |
| "a vertex shader uniform that is not highp (Mesa's fp16 uniform), other than ..." (the `uniform` ones) | 6 |

`lower-vsunif` lowered both of those refusals, so the 12 cases now reach the
loop walk. They are new cases in the VS loop count that criterion c4 measures
(105 or fewer). Their six `function_call_return` twins took the same path,
but they compile at the tip.

HOST-ONLY at `c28470db`: each of the 12 programs was compiled through
`tests/mali_ref`'s `compile_pair`, and each one gives the VS loop refusal.
The sources are rebuilt from `es2fShaderLoopTests.cpp`'s
`createSpecialLoopCase` (VK-GL-CTS 05ca62d, its templates and specialisation
parameters line for line). They are not from a `.qpa`: no host deqp-gles2
build was made for this item. The same rebuild gives the six existing
`deqp_loops2_vs_*_{sequence,function_call_inout}` sources byte for byte. The
refusal site was found by instrumenting a scratch copy (a `line!()` print at
every `LoopVertex`). That instrumentation was never committed.

## 2. The shapes and their references

| shape | case | reference | Mesa 26.2.1, varying program | site at `c28470db` |
|---|---|---|---|---|
| `sequence` | `for_uniform_iterations.sequence_vertex` | **new** `deqp_vsloop3_for_uni_sequence` | 2 loops kept, 33 instrs | `nir.rs:5573` (`vs_kept_begin`) |
| | `for_dynamic_iterations.sequence_vertex` | `deqp_loops2_vs_for_dyn_sequence` | 2 loops, 39 instrs | same |
| | `while_uniform_iterations.sequence_vertex` | `deqp_loops2_vs_wh_uni_sequence` | 2 loops, 32 instrs | same |
| | `while_dynamic_iterations.sequence_vertex` | **new** `deqp_vsloop3_wh_dyn_sequence` | 2 loops, 38 instrs | `nir.rs:5573` |
| | `do_while_uniform_iterations.sequence_vertex` | **new** `deqp_vsloop3_do_uni_sequence` | 2 loops, 32 instrs | `nir.rs:5573` |
| | `do_while_dynamic_iterations.sequence_vertex` | `deqp_loops2_vs_do_dyn_sequence` | 2 loops, 38 instrs | same |
| `function_call_inout` | `for_uniform_iterations.function_call_inout_vertex` | `deqp_loops2_vs_for_uni_function_call_inout` | `func` inlined, 1 loop kept, 24 instrs | `nir.rs:5808` (`vs_kept_end`) |
| | `for_dynamic_iterations.function_call_inout_vertex` | **new** `deqp_vsloop3_for_dyn_function_call_inout` | inlined, 1 loop, 29 instrs | `nir.rs:5808` |
| | `while_uniform_iterations.function_call_inout_vertex` | **new** `deqp_vsloop3_wh_uni_function_call_inout` | inlined, 1 loop, 27 instrs | `nir.rs:5808` |
| | `while_dynamic_iterations.function_call_inout_vertex` | `deqp_loops2_vs_wh_dyn_function_call_inout` | inlined, 1 loop, 32 instrs | same |
| | `do_while_uniform_iterations.function_call_inout_vertex` | `deqp_loops2_vs_do_uni_function_call_inout` | inlined, 1 loop, 24 instrs | same |
| | `do_while_dynamic_iterations.function_call_inout_vertex` | **new** `deqp_vsloop3_do_dyn_function_call_inout` | inlined, 1 loop, 29 instrs | `nir.rs:5808` |
| **total** | 12 cases (12 Fail) | 6 new, 6 earlier | | |

The instruction and loop counts are the shaderdb line of the
`MESA_SHADER_VARYING` program (`BIFROST_MESA_DEBUG=shaderdb`). Every
position program has 24 instructions and 0 loops, because the loops feed only
`v_color`. Mesa unrolls nothing in these shapes, since every bound is a
uniform (`ui_N`) or a per-vertex `one*ui_N`. "Same" in the site column means
the earlier reference's case refuses at the same site. Their pins in
`tests/mali_deqp_nir/mali_deqp_loops2.rs` hold the same refusal text.

## 3. What Mesa does

All six new references were drawn with
`tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_vsloop3_<name> --instrument shim`.
The shim is `$CONNECTED_DEPS_DIR/mesa-shim`, built with
`drm_shim_ref.sh build` from the 26.2.1 tarball (sha256 as in
`third_party/mesa-26.2.1/UPSTREAM`). As a self-check, three earlier
references drawn again were byte-equal to their committed `.expect.json`:
`deqp_loops2_vs_wh_uni_sequence`,
`deqp_loops2_vs_for_uni_function_call_inout` and
`deqp_vsloop2_for_dyn_unconditional_continue`. Each `.nir.sha` is from
`tools/mali/nir_refs.sh` (`deqp_loops2_vs_wh_uni_sequence` came out `SAME`).

- **`sequence`: kept, two loops one after the other.** Each loop has the
  vsloop2 form: one exit test `BRANCHZ.reconverge` forward, the mediump
  `res` carried as two `MKVEC.v2i16` fp16 pairs, and an unconditional back
  edge `BRANCHZ.eq.reconverge 0x0`. The second loop starts on the
  first loop's counter (`for (; i < ...)`, `while (i++ < ...)`,
  `do ... while (++i < ...)`) and on its fp16 pairs. Between the two
  loops Mesa moves the counter and one pair through registers
  (`deqp_vsloop3_for_uni_sequence`: `MOV.i32 r1, r2^`,
  `MOV.i32.reconverge r2, r3^`, `MOV.i32 r3, r2^`). After the second
  loop comes the `F16_TO_F32` tail and the three `STORE.i32.estream`.
- **`function_call_inout`: inlined, then one kept loop.** After
  `nir_inline_functions` the `inout` call is `res = res.yzwx`, and the loop
  is the plain kept loop of `deqp_loops_vs_for_uni` (24 instructions for
  `for`/`do_while` uniform). The `while` form and the `dynamic` bounds carry
  a second counter register (`IADD_IMM.i32 r3, r5, #0x1`, `MOV.i32 r2, r5^`
  in `deqp_vsloop3_wh_uni_function_call_inout`, 27 instructions).

## 4. What a lowering needs

- **`sequence`** (`vs_kept_begin`, `nir.rs:5573`): the kept-loop walk
  takes a carried pair only when each lane is a 32-bit value before the
  loop. The second loop of a sequence sees the first loop's fp16 pairs, so
  it refuses. The lowering must:
  - accept a pair that an earlier kept loop left as the second loop's entry
    value, with no repacking;
  - give the vertex walk's flat `Step` list a second `KeptLoop` record after
    the first;
  - carry the shared counter out of the first loop into the second, with
    Mesa's register moves between the loops.

  This is LP7's "after the first" half in `mali-loops2-lowering.md`. Nested
  loops are its other half.
- **`function_call_inout`** (`vs_kept_end`, `nir.rs:5808`): at the latch,
  the carried pair's lanes are the phis themselves, or are not both fp16.
  The inlined `inout` copy-back leaves the local as the walk found it, so
  `(v0, v1) == (Lane(id, 0), Lane(id, 1))` holds. The lowering must write the
  inlined callee's parameter back into the caller's local before the kept
  walk reads the latch, so that the latch value is the rebuilt pair (LP6's
  `inout` item). The three `dynamic` forms also need Mesa's mediump
  `int(a_one + 0.5)` narrowing in the vertex walk, as for every vertex `dyn`
  form (LP6, and `deqp_vsloop2_for_dyn_unconditional_continue`).

Counts for criterion c4: lowering `sequence` frees 6 cases, and lowering
`function_call_inout` frees 6. That is 12 of the VS loop refusals at the
tip, all Fail on the board.

## 5. What `lower-vsloop3` took (plan #402)

The lowering is in `src/shaderc/online/mali/nir.rs`. It is a rebase of
`proto-vsloop3` onto the tip after `lower-vsloop2`. Items 1 and 5 are
taken as written. Item 2 was already on the tip in lower-vsloop2's own form.
Item 4 is replaced by a placement order. Item 3 is not taken.

- **`function_call_inout`: taken, all six cases.** The three
  `deqp_vsloop3_*_function_call_inout` and the three
  `deqp_loops2_vs_{for_uni,wh_dyn,do_uni}_function_call_inout` are Mesa's
  words plus the kept-loop cap's. `CapEdit` unit tests in
  `src/shaderc/online/mali/tests.rs` check them word by word.
  `tests/mali_deqp_nir/mali_deqp_vsloop3.rs` `MATCHED` and `tests/mali_deqp_nir/mali_deqp_loops2.rs`
  `COMPILED` pin the word counts.
  - `vs_kept_end` unwraps the inlined highp `inout` parameter's `f2f32` of an
    fp16 lane at the latch (`f2f16(f2f32(x))` is `x`).
  - `vs_split_alu_of_phi` is Mesa's `opt_split_alu_of_phi`
    (nir_opt_if.c:370). It splits the `while (i++ < n)` counter.
    - It runs only on a kept loop without jumps (a header with two
      predecessors).
    - It runs only when the latch (Mesa's continue block) holds work, which
      is `nir_block_contains_work`: something other than a `vec` or `mov`.
      The inlined `inout` call's `f2f32` is that work. A body of
      `res = res.yzwx` alone and a `do_while`'s empty block after its test
      are not.
    - This one condition replaces the prototype's two fitted ones: "the
      counter is read after the loop" and "a compare reads the step". It
      also keeps `deqp_loops2_vs_wh_dyn_unconditional_continue` unsplit, as
      Mesa leaves it.
  - The split runs before the latch's pair `vec2`s are placed. Its step
    then stands after the body's last store, as a `for`'s step does, so the
    `vec2`s keep Mesa's order (`res.zw`'s first). The prototype's `<=` at
    the "moves one on" test (item 4) gave this order for this loop. It also
    broke five kept-jump references (`deqp_vsloop_do_uni_double_continue`,
    `deqp_loops2_vs_do_*_conditional_{body,continue}`,
    `deqp_vsloop2_do_dyn_double_continue`), so it is not taken.
- **`sequence`: not taken.** With item 3 (the second loop entering on the
  first loop's fp16 pairs), the three `deqp_vsloop3_*_sequence` compile.
  Their `vs.varying` still differs from Mesa's beyond the cap's 3 words:
  38/33, 39/32 and 45/38 words, ours/Mesa. The cases are:
  - the register copies between the two loops;
  - `while`'s `i + 1` before the compare;
  - the `do_while` exit's `MKVEC.v2i16` where Mesa has `MOV.i32`.

  They stay refused and pinned with `LOOP_VERTEX`, as do
  `deqp_loops2_vs_*_sequence` (LP7).

For criterion c4, the 6 `function_call_inout` cases leave the VS loop
refusal. The 6 `sequence` cases remained until `lower-vsloop-seq`
(section 6).

## 6. What `lower-vsloop-seq` took (plan #402)

`lower-vsloop-seq` applies `proto-vsloop-seq`'s diff (written against
`758a4bb0a`) onto the tip. Every hunk applied. HOST-ONLY: nothing here ran
on the NanoPC-T6. Mesa 26.2.1's NIR for the six programs
(`NIR_DEBUG=print_vs` on the drm-shim) showed four gaps after section 5's
item 3 (the second loop entering on the first loop's fp16 pairs):

| gap | forms | Mesa | fix |
|---|---|---|---|
| register copies between the loops | `for` | `mediump int i; for (i = 0; ...)` has no declaration initialiser, so the counter phi comes first in each loop header | front-end table `Module::local_init` (`ir.rs`, `lower.rs`); `nir.rs` `registration_order` treats a constant first store as an initialiser only when the table says so |
| `i + 1` before the compare | `while` | `bi_iterator_schedule` (bifrost_compile.c, before `bi_pressure_schedule`) moves the step after the compare, so the latch has no `MOV` | `sched.rs` `iterator_schedule`, a transcription |
| order of the two `vec2`s at the latch | `while` | `zw`'s first | `nir.rs` `vs_kept_end`: a `vec2` that lands at the very end advances `pair_at` too, in jump-free loops only |
| lanes the second loop pairs | `do_while` | `res` leaves the first loop rotated; Mesa pairs `(w,x)` and `(y,z)`, each a whole first-loop phi | `nir.rs` `vs_pair_groups` |

- **`sequence`: taken, all six cases.** The three `deqp_vsloop3_*_sequence`
  and the three `deqp_loops2_vs_{for_dyn,wh_uni,do_dyn}_sequence` (LP7's
  "after the first" half) are Mesa's words plus each loop's 3 cap words,
  checked word by word by six new `CapEdit` unit tests in
  `src/shaderc/online/mali/tests.rs`. Ours/Mesa `vs.varying` words:
  `for_uni` 39/33, `wh_dyn` 44/38, `do_uni` 38/32, `for_dyn` 45/39,
  `wh_uni` 38/32, `do_dyn` 44/38. `tests/mali_deqp_nir/mali_deqp_vsloop3.rs` has no
  refused reference left; `tests/mali_deqp_nir/mali_deqp_loops2.rs` moves the three LP7
  ones from `OPEN_STEPS` to `COMPILED`.
- **Pins that moved with it.** Nine `while (i++ < n)` loops with jumps in
  `tests/mali_deqp_nir/mali_deqp_loops2.rs` `KEPT_JUMPS` lose their latch copy (one word
  each) and stay `false`: Mesa splits `i + 1` into its own phi there
  (`opt_split_alu_of_phi`), which the walk does not do in loops with jumps.
  The `deqp_loops2_vs_wh_dyn_unconditional_continue` `CapEdit` list was
  regenerated, 7 fixes instead of 11.
- **Reach.** `iterator_schedule` runs on every Mali program, fragment
  shaders included; it skips the cap's words (`Nir::cap_head` /
  `Prog::cap_words`, kept apart from `cap_nodes` so no block switches to
  `schedule_capped`). No fragment reference and no glmark2 verdict moved.
  `local_init` is left empty by `powervr/unroll.rs` and
  `vivante/wide128.rs`, which keeps their old behaviour.
- **Left.** LP7's nested half (`vs_*_nested_sequence`, `vs_*_nested`, the
  `tricky_dataflow` ones) stays in `OPEN_STEPS`. Plan #402
  `lower-vsloop-old` later took its four `for` nests (see
  `mali-loops2-lowering.md` LP7).

For criterion c4, all 12 cases of this note leave the VS loop refusal.
