// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The loop shapes of the dEQP-GLES2 tree that the Mali online compiler still
//! refuses at 9ac31f30, with their Mesa 26.2.1 references
//! `tools/mali/testdata/deqp_loops2_*` (plan #387 item loops-ref,
//! `docs/notes/mali-deqp-loops.md` section 9). Each reference is the vertex
//! and fragment shader of one dEQP case as the host measure
//! (`tools/mali/deqp-host-measure.sh`) logged them, drawn once on Mesa's
//! drm-shim with `--uniform-values`.
//!
//! [`MATCHED`] is byte-compared (plan #402 `lower-vsloop`); [`DIFFERS`],
//! [`COMPILED`] (the mediump kept loops of plan #377,
//! docs/notes/mali-deqp-loops.md section 10), [`IDX_DIFFERS`],
//! [`VSLOOP4_DIFFERS`] and [`KEPT_JUMPS`] compile with other words. `contract`
//! checks every `deqp_loops2_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal, each of
//! the compiling lists keeps compiling, and every other one compiles or is
//! refused as a gap, never a back-end defect or a panic. The lowering that
//! lifts one, when the pair compiles, adds `mali_ref::assert_matches` for it (a
//! kept loop carries the pass counter the walk adds, which the shared compare
//! does not edit: compare it with `CapEdit` in
//! `src/shaderc/online/mali/tests.rs`, as `tests/mali_deqp_d/mali_deqp_loops.rs` says).
//!
//! [`OPEN_STEPS`] (plan #387 item loops2-refs,
//! `docs/notes/mali-loops2-lowering.md`) holds the open ones of 80 more
//! references of this prefix: one per dEQP shape of each open loop step
//! (LP1-LP8 and IDX of that note) that no reference pinned before. The 20 of
//! LP4 and LP5 left it with plan #402 `lower-vsloop` (19 in [`MATCHED`], one
//! in [`DIFFERS`]). Their sources are the dEQP
//! generators' output rebuilt line for line (each `.license` says which).
//! `open_steps_compares` is the byte compare: the shader NIR path (the
//! default build, and `mali-shader-nir`) compiles every one to Mesa's words,
//! a kept loop's but for the pass counter, and it runs there; the old walks
//! refuse them and it is `#[ignore]`d on them. The step that lifts one moves it out of [`OPEN_STEPS`] (into
//! [`COMPILED`], or a `mali_ref::assert_matches` / `CapEdit` compare for a
//! loop Mesa keeps) in the same commit.
//!
//! The six `loops.*_{uniform,dynamic}_iterations.basic_highp_float_fragment`
//! loops (plan #494 sf-highp-counter, a highp float counter in a mediump
//! shader, nir_fs/counter32.rs) are compared with [`CounterEdit`]: four on
//! their `deqp_loops2_*` references, `for_dyn` and `wh_uni` on
//! `tools/mali/testdata/deqp_hpcounter_*`, drawn the same way.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_nir mali_deqp_loops2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references whose pair compiles since plan #377's mediump kept loop
/// (docs/notes/mali-deqp-loops.md section 10), each with whether its
/// fragment words are Mesa's with the loop cap's added and its registers
/// moved (checked by the spike's word alignment; no `CapEdit` list pins them
/// yet) or differ in form (a `while (i++ < n)` counter, a loop Mesa deletes,
/// a look-up's kept branch). The `while (i++ < n)` forms are `false` since
/// the pre-RA scheduler schedules a capped block as Mesa's without the cap
/// (sched.rs `schedule_capped`, spike-loops-rest3): the counter Mesa carries
/// as `i + 1` leaves our step before the test and a phi copy, which the cap's
/// pressure used to hide. `fs_wh_con_101_iterations` is the counted loop
/// past 32 passes Mesa does not peel (nir_fs.rs `peels_initial_break`): kept
/// with its test at the top (`top_tested_loop`, issue #25309). `fs_do_uni_select_iteration_count`
/// compiles since the `ub_true ? ui_three : 0` bound is a `CSEL.u32` on the
/// bool's word (as loops' `fs_select`); it is `false`: our counter's step
/// stands before the bound's `MOV`/`CSEL`, Mesa's after.
/// `fs_do_uni_basic_mediump_float` and `fs_for_dyn_basic_mediump_float`
/// compile since the fp16 float counter is one 16-bit phi of one lane (as
/// loops' `fs_float_uni`); the second's bound reads a varying, converted
/// since a kept loop's tests are roots of the liveness `convert_inputs16`
/// reads (nir_fs.rs `mark_live`).
/// The six vertex kept loops of a float counter compile since the carried
/// mediump `res` is two 16-bit pairs in the varying program (nir.rs
/// `vs_kept_begin`), an fp16 counter one 16-bit phi; the `true` ones are
/// Mesa's words with the cap's (`CapEdit` compares in tests.rs).
/// `vs_do_dyn_basic_highp_float` is `false`: its two fp32 products in the
/// header (the step's `uf_third * one` and the bound's `uf_one * one`)
/// stand in the source's order, Mesa's the other way round. The two
/// 101-pass constant loops compile since a counted vertex loop past the
/// unroll limit is kept: `vs_do_con_101_iterations` is Mesa's words with the
/// cap's; `vs_wh_con_101_iterations` (`while (i++ < 101)`) is `false`, its
/// `i + 1` before the compare of the old `i` (Mesa's after), as
/// `vs_wh_uni_unconditional_continue`'s
/// ([`vs_wh_con_101_iterations_is_its_uniform_twin`]). The three vertex `function_call_inout`
/// loops (LP6) compile since plan #402 `lower-vsloop3`: the inlined `inout`
/// parameter gives the carried pair back unchanged (nir.rs `vs_kept_end`)
/// and `while (i++ < n)`'s counter is split as Mesa's
/// `opt_split_alu_of_phi` splits it (`vs_split_alu_of_phi`); all three are
/// Mesa's words with the cap's. The three vertex `sequence` loops (LP7)
/// compile since plan #402 `lower-vsloop-seq`: the second loop enters on
/// the first loop's fp16 pairs (nir.rs `vs_pair_groups`); all three are
/// Mesa's words with the cap's, each loop's. The four vertex `for` nests
/// (LP7: a kept loop in a kept loop, or two in sequence in one) compile
/// since plan #402 `lower-vsloop-old`: the vertex walk sets the outer kept
/// loop aside while the inner one is walked (nir.rs `walk`'s `outer_kept`)
/// and the inner one's phis take the outer one's fp16 pairs as they are
/// (`vs_pair_groups`' carried pairs); all four are Mesa's words with one
/// cap per loop. The `while (i++ < n)` nests (`vs_split_alu_of_phi`), the
/// `do_while` ones and the `tricky_dataflow` ones stay refused.
const COMPILED: &[(&str, bool)] = &[
    /* a discard in the mediump kept loop, one `demote_if` in its block
     * (nir_fs/walk_if.rs `kept_nested_discard`; tests/mali_deqp_nir/mali_deqp_discard_dynloop.rs
     * pins the instructions against Mesa's: `dyn`'s `0 < x + y` is an
     * `FADD` and a compare, Mesa's `-x < y`) */
    ("fs_disc_always", true),
    ("fs_disc_dyn", true),
    ("fs_disc_dynamic", false),
    ("fs_disc_texture", false),
    ("fs_do_con_101_iterations", true),
    ("fs_do_con_select_iteration_count", true),
    ("fs_do_dyn_101_iterations", true),
    ("fs_do_uni_101_iterations", true),
    ("fs_do_uni_basic_mediump_float", true),
    ("fs_do_uni_select_iteration_count", false),
    ("fs_for_con_select_iteration_count", true),
    ("fs_for_dyn_101_iterations", true),
    ("fs_for_dyn_basic_mediump_float", true),
    ("fs_for_dyn_basic_mediump_int", true),
    ("fs_for_dyn_conditional_body", true),
    ("fs_for_dyn_conditional_break", true),
    ("fs_for_uni_101_iterations", true),
    ("fs_for_uni_compound_statement", true),
    ("fs_for_uni_conditional_body", true),
    ("fs_for_uni_function_call_inout", true),
    ("fs_for_uni_single_iteration", true),
    /* plan #377 lower-loopundef: a mediump vector written or read at the
     * kept loop's counter (fp16 selects on its 32-bit masks, the undefined
     * lanes zero); `direct_w` is compared with its `CapEdit`s in
     * tests/mali_deqp_d/mali_deqp_loopundef.rs, `w_direct`'s two pairs stand in the
     * other order than Mesa's */
    ("fs_idx_vec_direct_w", true),
    ("fs_idx_vec_w_direct", false),
    ("fs_wh_dyn_101_iterations", false),
    ("fs_wh_dyn_conditional_body", false),
    ("fs_wh_dyn_conditional_break", false),
    ("fs_wh_uni_101_iterations", false),
    ("fs_wh_uni_compound_statement", false),
    ("fs_wh_uni_conditional_body", false),
    ("fs_wh_uni_conditional_break", true),
    ("fs_wh_uni_conditional_continue", false),
    ("fs_wh_uni_double_continue", false),
    /* plan #435 cflow2-lower (docs/notes/mali-cflow2-lowering.md): Mesa's
     * words with the cap's, compared with `CapEdit` in
     * src/shaderc/online/mali/cflow2_tests.rs. LP1's `unconditional_continue`
     * (the dead nodes after a body-level `continue` dropped), the
     * `conditional_break` do-whiles (the break and the tail test one
     * terminator), the plain `nested` ones (one mediump kept loop in
     * another) and the `do_while` nests that open with the inner loop */
    ("fs_do_dyn_conditional_break", true),
    ("fs_do_dyn_nested", true),
    ("fs_do_dyn_unconditional_continue", true),
    ("fs_do_uni_conditional_break", true),
    ("fs_do_uni_nested", true),
    ("fs_do_uni_nested_tricky_dataflow_1", true),
    ("fs_do_uni_unconditional_continue", true),
    ("fs_for_dyn_nested", true),
    ("fs_for_dyn_unconditional_continue", true),
    ("fs_for_uni_nested", true),
    ("fs_for_uni_unconditional_continue", true),
    ("fs_wh_dyn_nested", true),
    ("fs_wh_dyn_unconditional_continue", true),
    ("fs_wh_uni_nested", true),
    ("fs_wh_uni_unconditional_continue", true),
    /* plan #494 fix-lp3-seq (LP3 G1): `for` and `while` kept loops in
     * sequence, at the top level or nested in a kept loop, compared with
     * `CapEdit` in src/shaderc/online/mali/cflow2_tests.rs (with
     * `fs_for_uni_sequence` and `fs_for_uni_nested_sequence`); the do-while
     * ones stay in [`OPEN_STEPS`] */
    ("fs_for_dyn_nested_sequence", true),
    ("fs_for_dyn_sequence", true),
    ("fs_for_uni_nested_sequence", true),
    ("fs_for_uni_sequence", true),
    ("fs_wh_uni_nested_sequence", true),
    ("fs_wh_uni_sequence", true),
    /* plan #494 fix-lp3-tricky1 (LP3 G2): `nested_tricky_dataflow_1`, a
     * `for`/`while` outer body resetting the pair before its only inner
     * loop, the outer phi's copies the live halves (`U16_TO_U32`), compared
     * with `CapEdit` in src/shaderc/online/mali/cflow2_tests.rs (with
     * deqp_loops_l2_wh_dyn_nested_tricky_dataflow_1) */
    ("fs_for_dyn_nested_tricky_dataflow_1", true),
    ("fs_for_uni_nested_tricky_dataflow_1", true),
    ("fs_wh_uni_nested_tricky_dataflow_1", true),
    /* plan #494 fix-lp3-tricky2 (LP3 G3): `nested_tricky_dataflow_2`, the
     * inner loop entered on `res = coords.wxyz` and its result carried by
     * the outer loop (`coords = res`): one pair of phis for `res` and
     * `coords`, the inner phis the outer pairs regrouped, compared with
     * `CapEdit` in src/shaderc/online/mali/cflow2_tests.rs (with
     * deqp_loops_l2_for_dyn_nested_tricky_dataflow_2); the do-while ones
     * stay in [`OPEN_STEPS`] */
    ("fs_for_uni_nested_tricky_dataflow_2", true),
    ("fs_wh_dyn_nested_tricky_dataflow_2", true),
    ("fs_wh_uni_nested_tricky_dataflow_2", true),
    /* plan #494 fix-lp3-dowhile (LP3 G4, G5): do-while kept loops in
     * sequence, at the top level or nested in a kept do-while, compared
     * with `CapEdit` in src/shaderc/online/mali/cflow2_tests.rs (with
     * deqp_cflow2_kept_dw_seq) */
    ("fs_do_dyn_nested_sequence", true),
    ("fs_do_dyn_sequence", true),
    ("fs_do_uni_nested_sequence", true),
    ("fs_do_uni_sequence", true),
    ("vs_do_con_101_iterations", true),
    ("vs_do_dyn_basic_highp_float", false),
    ("vs_do_dyn_sequence", true),
    ("vs_do_uni_basic_highp_float", true),
    ("vs_do_uni_basic_mediump_float", true),
    ("vs_do_uni_function_call_inout", true),
    ("vs_for_dyn_basic_mediump_float", true),
    ("vs_for_dyn_nested", true),
    ("vs_for_dyn_nested_sequence", true),
    ("vs_for_dyn_sequence", true),
    ("vs_for_uni_basic_lowp_float", true),
    ("vs_for_uni_function_call_inout", true),
    ("vs_for_uni_nested", true),
    ("vs_for_uni_nested_sequence", true),
    ("vs_wh_con_101_iterations", false),
    ("vs_wh_dyn_basic_highp_float", true),
    ("vs_wh_dyn_function_call_inout", true),
    ("vs_wh_uni_sequence", true),
];

/// The vertex loops plan #402's `lower-vsloop` (step 1, `nir.rs`
/// `vs_put_jloop`) unrolls with their jumps, byte-equal to Mesa's words:
/// the constant `do_while` nest, the inlined `return`s in a constant or
/// infinite loop, each folded once its pass is known, and the 19 vertex
/// references of steps LP4 (constant bound) and LP5 (an unconditional break
/// or only a continue) of `docs/notes/mali-loops2-lowering.md`.
///
/// With them, the mediump fragment loops that read a local array by their
/// counter under a run-time bound (`fs_idx_*`), which Mesa unrolls by the
/// array's length with a guard per pass and one pass past the end
/// (nir_fs.rs `read_trips`; docs/notes/mali-deqp-loops.md section 15). No
/// loop is left, so no cap. `fs_idx_mat4_sd` is of that shape too.
/// `fs_idx_uni_float` is that shape over a mediump uniform float array
/// (plan #377 `lower-uniarr-dynloop`, nir_fs.rs `uniform_read_by_counter`; docs/notes/mali-deqp-uniarray.md
/// section 15): the pass past the end reads the fp16 NaN, as a local's.
/// `fs_idx_uni_vec4` is it over a `vec4` array (plan #377
/// `lower-uniarr-dynloop-vec`, section 17): its last two passes and the
/// one past the end flatten by Mesa's count of vector operations
/// (nir_fs.rs `Fs::uni_vec16`), its phis paired (`pair_phis16`).
const MATCHED: &[&str] = &[
    "fs_idx_mat4_sd",
    "fs_idx_tmp_float_dldl",
    "fs_idx_tmp_vec4_sd",
    "fs_idx_uni_float",
    "fs_idx_uni_vec4",
    "vs_do_con_nested",
    "vs_do_con_nested_sequence",
    "vs_do_con_nested_tricky_dataflow_2",
    "vs_do_con_only_continue",
    "vs_do_con_unconditional_continue",
    "vs_do_dyn_infinite_with_unconditional_break_last",
    "vs_do_dyn_unconditional_break",
    "vs_do_uni_infinite_with_unconditional_break_first",
    "vs_fn_return_in_loop",
    "vs_for_con_conditional_body",
    "vs_for_con_conditional_continue",
    "vs_for_con_double_continue",
    "vs_for_con_infinite_with_unconditional_break_first",
    "vs_for_con_unconditional_break",
    "vs_for_dyn_only_continue",
    "vs_for_uni_infinite_with_unconditional_break_last",
    /* vscprod VC1, form F4 (plan #387 mali-train-5b): an invariant
     * output's exact `value *= 1.1` products, fp16 on the attribute's
     * narrowed pairs (nir.rs `vs_fmul16_input`) */
    "vs_inv_lowp_loop_1",
    "vs_inv_mediump_1",
    /* CONST_FOLD G2 (plan #435 cfold3-lower): an invariant output's exact
     * highp `value *= 1.9` products built as written, none folded or
     * fused, beside the mediump varying (nir.rs `Nir::exact_medium`) */
    "vs_inv_highp_1",
    "vs_idx_tmp_vec4_dd",
    "vs_ret_infinite",
    "vs_ret_static",
    "vs_ret_static_loop_always",
    "vs_ret_static_loop_never",
    "vs_wh_con_conditional_break",
    "vs_wh_con_infinite_with_conditional_break",
    "vs_wh_con_mixed_break_continue",
    "vs_wh_dyn_infinite_with_unconditional_break_first",
    "vs_wh_uni_only_continue",
    /* plan #387 mali-train-4, step LP1's `only_continue` half: a loop none
     * of whose stores is read after it is deleted before the walk, as
     * `nir_opt_dead_cf` deletes it (cfdead.rs). The two below compiled to
     * other words before (their dead loop was kept or unrolled) */
    "fs_for_uni_only_continue",
    "fs_for_dyn_only_continue",
    "fs_wh_uni_only_continue",
    "fs_wh_dyn_only_continue",
    "fs_do_uni_only_continue",
    "fs_do_dyn_only_continue",
    "fs_for_uni_empty_body",
    "fs_scope_while",
];

/// The vertex loops `lower-vsloop` takes whose words differ from Mesa's
/// only in the fp16 narrowing: `for (i = 0; i < ui_three; i++) { res =
/// res.yzwx; break; }` is one guarded pass, ours fp32 `CSEL.u32` selects,
/// Mesa's `V2F32_TO_V2F16` and `MUX.v2i16` (deqp_vsmix_dyn_unconditional_break's
/// form), and its `while (i++ < ui_three)` twin (step LP5).
const DIFFERS: &[&str] = &["vs_for_uni_unconditional_break", "vs_wh_uni_unconditional_break"];

#[test]
fn matched() {
    for name in MATCHED {
        mali_ref::assert_matches(&format!("deqp_loops2_{name}"));
    }
}

/// The contract of every `deqp_loops2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let compiles: Vec<&str> = DIFFERS
        .iter()
        .chain(IDX_DIFFERS)
        .chain(VSLOOP4_DIFFERS)
        .copied()
        .chain(COMPILED.iter().map(|(n, _)| *n))
        .chain(KEPT_JUMPS.iter().map(|(n, ..)| *n))
        .collect();
    mali_ref::assert_contract("deqp_loops2_", MATCHED, &compiles);
}

/// Every word list of an expect.json, in order (the regions' `words`).
fn reference_words(json: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(at) = rest.find("\"words\": [") {
        rest = &rest[at + "\"words\": [".len()..];
        let end = rest.find(']').unwrap_or(rest.len());
        out.push(&rest[..end]);
        rest = &rest[end..];
    }
    out
}

/// `vs_wh_con_101_iterations` (`while (i++ < 101) res = res.yzwx;`, the
/// vertex shader of `loops.while_constant_iterations.101_iterations_vertex`;
/// issue #25309) is the program of `vs_wh_uni_unconditional_continue`
/// (`while (i++ < ui_three) { res = res.yzwx; continue; }`) with the bound
/// 101 in place of the uniform: Mesa compiles both to the same words, the
/// bound one pushed word either way (`ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0`
/// before the body). Mesa does not peel the counted loop's first test,
/// since the body only moves lanes (`should_peel_initial_break`,
/// nir_opt_loop.c:353-379; nir_fs.rs `peels_initial_break`), so the test
/// stays at the top and the exit takes the header's values. Ours must be
/// the same words for both too, but for the loop cap's start (the counted
/// loop's 102 head entries, `#0x66`, in place of `LOOP_CAP`'s `#0x1000`).
/// The walk used to rotate the loop as if peeled, dropping the first
/// pass's `i++`: the body ran 102 times and `v_color` was `res.yzw` of the
/// right value (the board's Fail at f00ec7b5).
#[test]
fn vs_wh_con_101_iterations_is_its_uniform_twin() {
    let con = mali_ref::Reference::load("deqp_loops2_vs_wh_con_101_iterations");
    let uni = mali_ref::Reference::load("deqp_loops2_vs_wh_uni_unconditional_continue");
    assert_eq!(reference_words(&con.json), reference_words(&uni.json), "Mesa's words of the two");
    assert_eq!(con.fs, uni.fs);
    let c = mali_ref::compile_pair(&con.vs, &con.fs).expect("vs_wh_con_101_iterations compiles");
    let u = mali_ref::compile_pair(&uni.vs, &uni.fs).expect("vs_wh_uni_unconditional_continue compiles");
    assert_eq!(c.fs.code, u.fs.code);
    assert_eq!(
        c.vs.code.len(),
        u.vs.code.len(),
        "{}",
        mali_ref::word_diff("vs", &c.vs.code, &u.vs.code).unwrap_or_default()
    );
    let apart: Vec<(u64, u64)> =
        c.vs.code.iter().zip(&u.vs.code).filter(|(x, y)| x != y).map(|(&x, &y)| (x, y)).collect();
    assert_eq!(
        apart,
        [(0x5110_c300_0000_66c0, 0x5110_c300_0010_00c0)],
        "only the cap's start differs (IADD_IMM.i32.reconverge r3, 0x0, #0x66 against #0x1000):\n{}",
        mali_ref::word_diff("vs", &c.vs.code, &u.vs.code).unwrap_or_default()
    );
}

/// `fs_wh_con_101_iterations` (`while (i++ < 101)`, the fragment shader of
/// `loops.while_constant_iterations.101_iterations_fragment`; issue #25309)
/// is the program of `fs_wh_uni_unconditional_continue` with the bound 101:
/// Mesa does not peel the counted loop's first test, so it stays at the top
/// as its uniform twin's. Ours must be the same words but for the cap's
/// start. The walk refused the loop (`LoopForm`) after unrolling it.
#[test]
fn fs_wh_con_101_iterations_is_its_uniform_twin() {
    let con = mali_ref::Reference::load("deqp_loops2_fs_wh_con_101_iterations");
    let uni = mali_ref::Reference::load("deqp_loops2_fs_wh_uni_unconditional_continue");
    assert_eq!(con.vs, uni.vs);
    let c = mali_ref::compile_pair(&con.vs, &con.fs).expect("fs_wh_con_101_iterations compiles");
    let u = mali_ref::compile_pair(&uni.vs, &uni.fs).expect("fs_wh_uni_unconditional_continue compiles");
    assert_eq!(
        c.fs.code.len(),
        u.fs.code.len(),
        "{}",
        mali_ref::word_diff("fs", &c.fs.code, &u.fs.code).unwrap_or_default()
    );
    let apart: Vec<(u64, u64)> =
        c.fs.code.iter().zip(&u.fs.code).filter(|(x, y)| x != y).map(|(&x, &y)| (x, y)).collect();
    assert_eq!(
        apart,
        [(0x5110_c300_0000_66c0, 0x5110_c300_0010_00c0)],
        "only the cap's start differs (#0x66 against #0x1000):\n{}",
        mali_ref::word_diff("fs", &c.fs.code, &u.fs.code).unwrap_or_default()
    );
}

/// The references of `docs/notes/mali-loops2-lowering.md` (without the
/// `deqp_loops2_` prefix), each with its step there. Mesa keeps a loop in the `LP2`, `LP3`, `LP6`, `LP7` and `LP8`
/// references (compare those with `CapEdit`; `vs_idx_vec3_dynsubw_dlr`, an
/// `IDX` one with a kept loop, left this table for its `CapEdit` compare in
/// `tests/mali_vs_loopcarry16.rs` with plan #494's `fix-vs-loopcarry16`); the
/// `LP1` `*_only_continue` and other `IDX` ones have no loop in Mesa's words
/// (plain `mali_ref::assert_matches`). Steps LP4 and LP5 (vertex loops with
/// no loop in Mesa's words) left this table for [`MATCHED`] and
/// [`DIFFERS`] with plan #402's `lower-vsloop`; the LP6 vertex
/// `function_call_inout` ones left it for [`COMPILED`] with
/// `lower-vsloop3`, the LP7 vertex `sequence` ones (not the nested ones)
/// with `lower-vsloop-seq`, `vs_for_dyn_nested_sequence` with
/// `lower-vsloop-old`, the LP2 do-while `conditional_continue`,
/// `double_continue` and `mixed_break_continue` ones for the `CapEdit`
/// compares of tests/mali_deqp_nir/mali_deqp_loops_guard.rs with plan #494
/// `fix-loop-guard-dowhile`.
const OPEN_STEPS: &[(&str, &str)] = &[
    ("fs_do_dyn_infinite_with_conditional_break", "LP2"),
    ("fs_do_uni_infinite_with_conditional_break", "LP2"),
    ("fs_wh_dyn_infinite_with_conditional_break", "LP2"),
    ("fs_wh_uni_infinite_with_conditional_break", "LP2"),
    ("fs_do_uni_nested_tricky_dataflow_2", "LP3"),
    ("fs_do_dyn_nested_tricky_dataflow_2", "LP3"),
    ("vs_wh_uni_nested_sequence", "LP7"),
    ("vs_wh_dyn_nested", "LP7"),
    ("vs_do_dyn_nested", "LP7"),
    ("vs_do_uni_nested_tricky_dataflow_1", "LP7"),
    ("vs_wh_dyn_nested_tricky_dataflow_1", "LP7"),
    ("vs_for_dyn_nested_tricky_dataflow_2", "LP7"),
    ("vs_do_dyn_mixed_break_continue", "LP8"),
];

/// The byte compares of [`OPEN_STEPS`] on the shader NIR path, a kept
/// loop's pass counter left out (`mali_ref::assert_matches`). On the old
/// walks each fails with its refusal.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused: steps LP2, LP3, LP6-LP8 and IDX of docs/notes/mali-loops2-lowering.md")]
fn open_steps_compares() {
    for (name, _) in OPEN_STEPS {
        mali_ref::assert_matches(&format!("deqp_loops2_{name}"));
    }
}

/// One change the kept-loop cap makes to a Mesa fragment program of a
/// highp float counter (plan #494 sf-highp-counter), at a position of the
/// result, the edits applied in order (the rule of `tests/mali_loop_fp16.rs`).
#[derive(Clone, Copy, Debug)]
enum CounterEdit {
    /// A word of the cap, inserted.
    Add(usize, u64),
    /// The reference's word, rewritten.
    Fix(usize, u64),
}

/// The pass counter's words, as nir_fs/walk_loop.rs `walk_kept_loop` makes
/// them: the pre-header's start (`.reconverge`, or `.wait1` where the
/// varying's load is waited on), the header's count down, its compare with
/// 0 and, the loop's test being a float compare's 32-bit mask, the
/// `LSHIFT_OR.i32` that joins the two exits.
fn is_counter_cap_word(w: u64) -> bool {
    let mut s = String::new();
    yakogl::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a word");
    ((s.starts_with("IADD_IMM.i32.reconverge ") || s.starts_with("IADD_IMM.i32.wait1 "))
        && s.ends_with(", 0x0, #0x1000"))
        || (s.starts_with("IADD_IMM.i32 ") && s.ends_with("^, #0xFFFFFFFF"))
        || (s.starts_with("ICMP_OR.s32.lt.m1 ") && s.ends_with(", 0x0, 0x0"))
        || (s.starts_with("LSHIFT_OR.i32 ") && s.contains("^, 0x0.b00, r"))
}

/// Reference `name` with the cap's `edits` applied to its fragment program,
/// compared with ours: no difference left.
fn assert_counter_capped(name: &str, edits: &[CounterEdit]) {
    let mut r = mali_ref::Reference::load(name);
    let at = r.json.find("\"fs.fragment\"").expect("fs.fragment");
    let start = at + r.json[at..].find("\"words\": [").expect("words") + "\"words\": [".len();
    let end = start + r.json[start..].find(']').expect("the words' end");
    let mut words: Vec<u64> = r.json[start..end]
        .split(',')
        .filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok())
        .collect();
    for &e in edits {
        match e {
            CounterEdit::Add(at, w) => {
                assert!(is_counter_cap_word(w), "{e:?}: not a word of the loop cap");
                words.insert(at, w);
            }
            CounterEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    r.json = format!("{}{}\n   {}", &r.json[..start], list.join(","), &r.json[end..]);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} (with the loop cap):\n{}", d.join("\n"));
}

/// The cap's edits of a uniform-bound `for` or `while` loop of a highp
/// float counter (`for (highp float ndx = 0.05; ndx < uf_one; ndx +=
/// uf_third)`, the same words for both): Mesa's one fp32 phi
/// (`IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD`), its test `FCMP_OR.f32.ge.m1 r1,
/// r2, u2.w1` and step `FADD.f32 r2, r2^, u2.w0` on the uniforms' words
/// (nir_fs/counter32.rs), beside the two 16-bit pair phis of `res`.
const FOR_UNI_EDITS: &[CounterEdit] = &[
    CounterEdit::Fix(3, 0x0110c23d4ccccdc0), // IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD (Mesa: .reconverge)
    CounterEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CounterEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: r3)
    CounterEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CounterEdit::Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
    CounterEdit::Add(9, 0x00b4c1011145c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r5^
    CounterEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
    CounterEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
    CounterEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: -7)
    CounterEdit::Fix(17, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: r3^.h0)
];

/// `loops.for_uniform_iterations.basic_highp_float_fragment`.
#[test]
fn fs_for_uni_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped("deqp_loops2_fs_for_uni_basic_highp_float", FOR_UNI_EDITS);
}

/// `loops.while_uniform_iterations.basic_highp_float_fragment`: the `for`
/// form's words.
#[test]
fn fs_wh_uni_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped("deqp_hpcounter_fs_wh_uni_basic_highp_float", FOR_UNI_EDITS);
}

/// `loops.do_while_uniform_iterations.basic_highp_float_fragment`: the
/// rotated loop, the step `FADD.f32` before the test, the swizzle repeated
/// after the exit.
#[test]
fn fs_do_uni_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped(
        "deqp_loops2_fs_do_uni_basic_highp_float",
        &[
            CounterEdit::Fix(3, 0x0110c23d4ccccdc0), // IADD_IMM.i32 r2, 0x0, #0x3D4CCCCD (Mesa: .reconverge)
            CounterEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CounterEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: r3)
            CounterEdit::Add(8, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CounterEdit::Add(9, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CounterEdit::Add(10, 0x00b4c1011145c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r5^
            CounterEdit::Fix(12, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: r3.h1)
            CounterEdit::Fix(13, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: r3^.h0)
            CounterEdit::Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: -7)
            CounterEdit::Fix(17, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: r3.h0)
            CounterEdit::Fix(18, 0x48a1c10010058644), // MKVEC.v2i16.wait r1, r4^.h1, u3.w0.h0 (Mesa: r3^.h1)
        ],
    );
}

/// The cap's edits of a varying-bound `for` or `while` loop of a highp
/// float counter (`highp float one = v_one`, `ndx < uf_one*one; ndx +=
/// uf_third*one`, the same words for both): `v_one` loaded at the
/// pre-header's tail after `v_coords`' narrowing (nir_fs/select_highp.rs,
/// `adjust_block_for_loops`), the bound `FMA.f32 r1, u2.w1, r2, 0x0.neg`
/// in the header, the step fused, `FMA.f32 r3, u2.w0, r2, r3^`.
const FOR_DYN_EDITS: &[CounterEdit] = &[
    CounterEdit::Fix(4, 0x0110c33d4ccccdc0), // IADD_IMM.i32 r3, 0x0, #0x3D4CCCCD (Mesa: .wait1)
    CounterEdit::Add(5, 0x1110c400001000c0), // IADD_IMM.i32.wait1 r4, 0x0, #0x1000
    CounterEdit::Fix(7, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: r4)
    CounterEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CounterEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
    CounterEdit::Add(12, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
    CounterEdit::Fix(14, 0x00a1c10010050005), // MKVEC.v2i16 r1, r5.h1, r0.h0 (Mesa: r4.h1)
    CounterEdit::Fix(15, 0x00a1c00010054540), // MKVEC.v2i16 r0, r0^.h1, r5^.h0 (Mesa: r4^.h0)
    CounterEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: -8)
    CounterEdit::Fix(20, 0x48a1c10000058645), // MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0 (Mesa: r4^.h0)
];

/// `loops.for_dynamic_iterations.basic_highp_float_fragment`.
#[test]
fn fs_for_dyn_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped("deqp_hpcounter_fs_for_dyn_basic_highp_float", FOR_DYN_EDITS);
}

/// `loops.while_dynamic_iterations.basic_highp_float_fragment`: the `for`
/// form's words.
#[test]
fn fs_wh_dyn_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped("deqp_loops2_fs_wh_dyn_basic_highp_float", FOR_DYN_EDITS);
}

/// `loops.do_while_dynamic_iterations.basic_highp_float_fragment`: the
/// rotated loop, the bound and the fused step before the test.
#[test]
fn fs_do_dyn_basic_highp_float_is_mesa_with_the_loop_cap() {
    assert_counter_capped(
        "deqp_loops2_fs_do_dyn_basic_highp_float",
        &[
            CounterEdit::Fix(4, 0x0110c33d4ccccdc0), // IADD_IMM.i32 r3, 0x0, #0x3D4CCCCD (Mesa: .wait1)
            CounterEdit::Add(5, 0x1110c400001000c0), // IADD_IMM.i32.wait1 r4, 0x0, #0x1000
            CounterEdit::Fix(7, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: r4)
            CounterEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CounterEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CounterEdit::Add(13, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
            CounterEdit::Fix(15, 0x00a1c10010050005), // MKVEC.v2i16 r1, r5.h1, r0.h0 (Mesa: r4.h1)
            CounterEdit::Fix(16, 0x00a1c00010054540), // MKVEC.v2i16 r0, r0^.h1, r5^.h0 (Mesa: r4^.h0)
            CounterEdit::Fix(17, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: -8)
            CounterEdit::Fix(20, 0x00a1c00010050540), // MKVEC.v2i16 r0, r0^.h1, r5.h0 (Mesa: r4.h0)
            CounterEdit::Fix(21, 0x48a1c10010058645), // MKVEC.v2i16.wait r1, r5^.h1, u3.w0.h0 (Mesa: r4^.h1)
        ],
    );
}

/// The `IDX` references of [`OPEN_STEPS`] that compile since plan #377
/// `lower-dynwrite` folds a select with one undef arm (the first store at a
/// run-time index into a local, `nir_opt_undef`'s `opt_undef_csel`), with
/// other words than Mesa's: fp32 where Mesa narrows the mediump values to
/// fp16, and an equality select per element where Mesa bisects the index
/// with `lt` (`docs/notes/mali-deqp-varylink.md`, lower-dynwrite).
const IDX_DIFFERS: &[&str] = &["vs_idx_tmp_float_dynw_dlr", "vs_idx_tmp_vec4_dynw_dlr", "vs_idx_mat3_dynw_dlr"];

/// The vector-subscript vertex loops plan #402 `lower-vsloop4` lowers (the
/// VL4-D to G forms of `docs/notes/mali-deqp-vsloop4.md`): they compile with other words than Mesa's. `vs_idx_vec_dldl`
/// (`vs.varying` 52 words ours, 46 Mesa's) and `vs_idx_vec_w_direct` (39, 36)
/// are Mesa's instructions with the kept-loop cap's, some in another order;
/// `vs_idx_vec_w_dynsub` also lacks the empty counting loop Mesa keeps in
/// `vs.position`.
const VSLOOP4_DIFFERS: &[&str] = &["vs_idx_vec_dldl", "vs_idx_vec_w_direct", "vs_idx_vec_w_dynsub"];

/// The vertex loops Mesa keeps whose body holds an `if`, a `break` or a
/// `continue` (steps LP6 and LP8 of `docs/notes/mali-loops2-lowering.md`,
/// V3 and V4 of `mali-vsloop-lowering.md`), which plan #402 `lower-vsloop2`
/// lowers (nir.rs `Kj`, `docs/notes/mali-deqp-vsloop2.md` section 5): each
/// with the words of its `vs.varying`, ours and Mesa's. A `true` one is Mesa's instructions in
/// Mesa's order with the kept-loop cap's words, compared word by word by
/// the unit test of its name in `src/shaderc/online/mali/tests.rs`
/// (`deqp_loops2_<name>_is_mesa_26_2_1_with_the_loop_cap`, `CapEdit`). A
/// `false` one is a `while (i++ < n)` loop: it compiles to other words than
/// Mesa's, whose counter is two phis there (`i` and `i + 1`,
/// `nir_opt_loop`'s `opt_split_alu_of_phi`) where ours is one and a copy,
/// as [`COMPILED`]'s `vs_wh_con_101_iterations`. Since plan #402
/// `lower-vsloop-seq` (sched.rs `iterator_schedule`, Mesa's
/// `bi_iterator_schedule`) their `i + 1` stands after the head test and
/// shares the counter's register: one copy fewer each.
const KEPT_JUMPS: &[(&str, usize, usize, bool)] = &[
    ("vs_do_dyn_conditional_body", 37, 34, true),
    ("vs_do_dyn_conditional_continue", 37, 34, true),
    ("vs_do_uni_conditional_body", 31, 28, true),
    ("vs_do_uni_conditional_continue", 31, 28, true),
    ("vs_do_uni_infinite_with_conditional_break", 28, 24, true),
    ("vs_do_uni_unconditional_continue", 27, 24, true),
    ("vs_for_dyn_conditional_body", 36, 33, true),
    ("vs_for_dyn_conditional_break", 35, 32, true),
    ("vs_for_dyn_infinite_with_conditional_break", 33, 29, true),
    ("vs_for_uni_conditional_body", 31, 28, true),
    ("vs_for_uni_conditional_break", 29, 26, true),
    ("vs_for_uni_conditional_continue", 31, 28, true),
    ("vs_for_uni_double_continue", 31, 28, true),
    ("vs_for_uni_mixed_break_continue", 33, 30, true),
    ("vs_for_uni_unconditional_continue", 27, 24, true),
    ("vs_wh_dyn_conditional_body", 36, 36, false),
    ("vs_wh_dyn_conditional_break", 34, 31, false),
    ("vs_wh_dyn_conditional_continue", 37, 37, false),
    ("vs_wh_dyn_double_continue", 37, 37, false),
    ("vs_wh_dyn_unconditional_continue", 32, 29, true),
    ("vs_wh_uni_conditional_body", 31, 31, false),
    ("vs_wh_uni_conditional_break", 29, 26, false),
    ("vs_wh_uni_conditional_continue", 31, 31, false),
    ("vs_wh_uni_double_continue", 31, 31, false),
    ("vs_wh_uni_infinite_with_conditional_break", 28, 24, true),
    ("vs_wh_uni_mixed_break_continue", 34, 33, false),
    ("vs_wh_uni_unconditional_continue", 27, 24, false),
];

/// Each of [`KEPT_JUMPS`] compiles, and its `vs.varying` is the one region
/// that differs from Mesa's: a `true` row by the loop cap's words (the
/// pinned counts), a `false` row by other words, whose count a pass moves
/// (printed, not a failure).
#[test]
fn kept_jumps_pinned() {
    let mut moved = Vec::new();
    for &(name, ours, mesa, mesa_order) in KEPT_JUMPS {
        let full = format!("deqp_loops2_{name}");
        let r = mali_ref::Reference::load(&full);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                if cfg!(mali_snir) && !mesa_order {
                    /* a `false` row on the shader NIR path: Mesa's two
                     * phis, so Mesa's words with the loop cap's
                     * (docs/notes/mali-loop-board-failures.md), where the
                     * old walks' are other words */
                    let rest = mali_ref::differences_but_cap(&r, &p);
                    if d.is_empty() || !rest.is_empty() {
                        moved
                            .push(format!("{full}: expected Mesa's words with the loop cap's, got:\n{}", d.join("\n")));
                    }
                } else if mesa_order {
                    /* Mesa's words with the loop cap's: the counts state
                     * the cap */
                    let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                    if d.len() != 1 || !d[0].starts_with(&want) {
                        moved.push(format!("{full}: expected only `{want}`, got:\n{}", d.join("\n")));
                    }
                } else {
                    /* other words than Mesa's: vs.varying is the one region
                     * that differs; its word count is the program's total,
                     * which a pass moves (printed) */
                    let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                    if d.len() != 1 || !d[0].starts_with("vs.varying: ") {
                        moved.push(format!("{full}: expected only vs.varying to differ, got:\n{}", d.join("\n")));
                    } else if !d[0].starts_with(&want) {
                        println!("{full}: {} (was `{want}`)", d[0].lines().next().unwrap_or(""));
                    }
                }
            }
            Err(e) => moved.push(format!("{full}: refused again: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/// `loops.{do_while,for,while}_dynamic_iterations.select_iteration_count_fragment`
/// (plan #494 item fix-fs-probe-bcsel, loop cause E): the bound `ub_true ?
/// one*ui_three : 0` is an int select of a computed 32-bit lane on the bool
/// uniform's word, `IMUL.i32` then `CSEL.u32.eq`. The shader NIR path gives
/// Mesa's words but for the pass counter of the one kept loop; the old
/// walks refuse the select as Arithmetic (nir_fs/instr_int.rs) and get no
/// new shape, so `contract` holds them there as gaps. The while reference
/// is drawn as the two others, its source rebuilt from the generator.
#[cfg(mali_snir)]
#[test]
fn fs_dyn_select_iteration_count_is_mesa_with_the_loop_cap() {
    for name in
        ["fs_do_dyn_select_iteration_count", "fs_for_dyn_select_iteration_count", "fs_wh_dyn_select_iteration_count"]
    {
        mali_ref::assert_capped(&format!("deqp_loops2_{name}"), 1);
    }
}
