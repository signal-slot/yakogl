// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex `do .. while` loops of dEQP-GLES2 with a `break` and a
//! bottom test (plan #494 item `fix-vsloop-dwexits`, S3b contract
//! C-S3B-VSLOOP-DWEXITS), which refused as LoopVertex in
//! src/shaderc/online/mali/nir/walk.rs:
//!
//! - `loops.do_while_{uniform,dynamic}_iterations.conditional_break_vertex`,
//!   `do { res = res.yzwx; if (i == n) break; } while (++i < m);`:
//!   compile. Mesa 26.2.1's `opt_loop_merge_terminators` makes the two
//!   tests one terminator (`ICMP_OR.u32.eq.m1`, the `++i`, `ICMP_OR.s32.ge.m1`,
//!   `LSHIFT_OR.i32`, one `BRANCHZ`): only the counter, which nothing
//!   after the loop reads, changes between them. nir/kept_dwexits.rs lets
//!   the walk keep the first test pending over that store and join the
//!   second to it.
//! - `loops.do_while_{uniform,dynamic}_iterations.mixed_break_continue_vertex`,
//!   `do { if (i == 0) continue; else if (i == 3) break; res = res.yzwx; }
//!   while (++i < m);`: still refused. Mesa keeps the loop with two exits
//!   whose `res` differ (the `break`'s unrotated, the bottom test's after
//!   the `continue`'s selects), so a phi stands after the loop and the
//!   terminators are not merged: the break block copies the phi's halves
//!   (`U16_TO_U32`), the bottom exit its `MUX.v2i16` results (`MOV.i32`),
//!   before one join. The walk has one exit per kept loop, and it unrolls
//!   this one because its first jump (`i == 0`) folds in the first pass.
//!   [`mixed_is_mesa_26_2_1`] is their byte compare, `#[ignore]`d.
//!
//! The references `tools/mali/testdata/deqp_s3b_vsloop_dwexits_*` were made
//! for this item by `tools/mali/deqp_ref.sh --instrument shim` from the dEQP
//! programs (deqp-es2-programs da11eb6b); they are equal to the committed
//! deqp_loops2_vs_do_{uni,dyn}_conditional_break,
//! deqp_loops2_vs_do_dyn_mixed_break_continue and
//! deqp_vsloop_do_uni_mixed_break_continue but for the trace name. A kept
//! loop is Mesa's words with the kept-loop cap's (4 words for a loop with
//! jumps: its start, step, stop and the `LSHIFT_OR` that ORs the stop in,
//! the DELIBERATE deviation of docs/notes/mali-loop-board-failures.md),
//! compared word for word through [`CapEdit`] as
//! tests/mali_s3b_vsloop_whnest.rs does.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_vsloop_dwexits
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One change the kept-loop cap makes to Mesa 26.2.1's `vs.varying`
/// program, as `src/shaderc/online/mali/tests.rs` `CapEdit`: positions are
/// of the result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the test's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF`, `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0` and the
    /// `LSHIFT_OR.i32 .., 0x0.b00, ..` that ORs `rs` into the exit mask.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start giving
    /// the pre-header's `.reconverge` to the cap's, a register the cap
    /// moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    /* `LSHIFT_OR.i32 rd, ra^, 0x0.b00, rb^` */
    let or = w & 0xffff_00ff_ff00_ff00 == 0x00b4_0001_1100_c000;
    start || step || stop || or
}

/// The words of `json`'s `vs.varying` region with `edits` applied, written
/// back into a copy of `json`.
fn capped_json(json: &str, edits: &[CapEdit]) -> String {
    let region = json.find("\"vs.varying\"").expect("a vs.varying region");
    let open = region + json[region..].find("\"words\": [").expect("its words") + "\"words\": [".len();
    let close = open + json[open..].find(']').expect("the end of its words");
    let mut words: Vec<u64> =
        json[open..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                assert!(cap_word(w), "{e:?}: {w:016x} is not a word of the loop cap");
                words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    format!("{}{}\n   {}", &json[..open], list.join(","), &json[close..])
}

/// Reference `name`'s pair is byte-equal to its expect.json with the cap's
/// `edits` on the `vs.varying` words, every other region and fact Mesa's.
fn assert_capped(name: &str, edits: &[CapEdit]) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let adds = edits.iter().filter(|e| matches!(e, CapEdit::Add(..))).count();
    assert_eq!(adds, 4, "{name}: the cap of one kept loop with jumps is 4 words");
    let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// deqp_s3b_vsloop_dwexits_condbreak_uni
/// (`loops.do_while_uniform_iterations.conditional_break_vertex`): Mesa's
/// 26 words.
const CONDBREAK_UNI: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
    CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    CapEdit::Fix(8, 0x00f0c50080c08b02), // ICMP_OR.u32.eq.m1 r5, r2, u5.w1, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r1, r2, u5.w1, 0x0)
    CapEdit::Add(9, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^
    CapEdit::Fix(11, 0x00f8c50280c08c02), // ICMP_OR.s32.ge.m1 r5, r2, u6.w0, 0x0 (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u6.w0, 0x0)
    CapEdit::Fix(12, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^ (Mesa: LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^)
    CapEdit::Fix(14, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
    CapEdit::Fix(15, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
    CapEdit::Fix(16, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
    CapEdit::Fix(18, 0x0090c100000b0004), // F16_TO_F32 r1, r4.h0 (Mesa: F16_TO_F32 r1, r3.h0)
    CapEdit::Fix(19, 0x0090c200100b0044), // F16_TO_F32 r2, r4^.h1 (Mesa: F16_TO_F32 r2, r3^.h1)
];

/// deqp_s3b_vsloop_dwexits_condbreak_dyn
/// (`loops.do_while_dynamic_iterations.conditional_break_vertex`): the
/// `one * ui_N` bound twin of [`CONDBREAK_UNI`]; Mesa's 32 words.
const CONDBREAK_DYN: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
    CapEdit::Fix(11, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
    CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(13, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
    CapEdit::Add(15, 0x00b4c2011147c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r7^
    CapEdit::Fix(17, 0x00f8c60280c04603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, 0x0 (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
    CapEdit::Fix(18, 0x00b4c2011142c046), // LSHIFT_OR.i32 r2, r6^, 0x0.b00, r2^ (Mesa: LSHIFT_OR.i32 r2, r5^, 0x0.b00, r2^)
    CapEdit::Fix(20, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
    CapEdit::Fix(21, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
    CapEdit::Fix(22, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
    CapEdit::Fix(24, 0x0090c100000b0005), // F16_TO_F32 r1, r5.h0 (Mesa: F16_TO_F32 r1, r4.h0)
    CapEdit::Fix(25, 0x0090c200100b0045), // F16_TO_F32 r2, r5^.h1 (Mesa: F16_TO_F32 r2, r4^.h1)
];

/// The two `mixed_break_continue` references, still refused: Mesa's two
/// exits of different values (see the module's text).
const MIXED: &[&str] = &["deqp_s3b_vsloop_dwexits_mixed_uni", "deqp_s3b_vsloop_dwexits_mixed_dyn"];

#[test]
fn condbreak_uni_is_mesa_26_2_1_with_the_loop_cap() {
    assert_capped("deqp_s3b_vsloop_dwexits_condbreak_uni", CONDBREAK_UNI);
}

#[test]
fn condbreak_dyn_is_mesa_26_2_1_with_the_loop_cap() {
    assert_capped("deqp_s3b_vsloop_dwexits_condbreak_dyn", CONDBREAK_DYN);
}

/// The `mixed_break_continue` pair is refused as a gap (the vertex loop's),
/// never a defect; the change that lifts it prints here and moves it to a
/// byte compare.
#[test]
fn mixed_is_a_gap() {
    for name in MIXED {
        mali_ref::assert_gap_or_compiles_ref(name, "a loop in a vertex shader");
    }
}

/// The byte compare of [`MIXED`] (`--ignored`): each is refused at the tip;
/// a loop Mesa keeps also needs a [`CapEdit`] list once it compiles.
#[test]
#[ignore = "refused: a kept vertex loop with two exits of different values (fix-vsloop-dwexits handoff)"]
fn mixed_is_mesa_26_2_1() {
    for name in MIXED {
        mali_ref::assert_matches(name);
    }
}

/// The two tests merge only when nothing after the loop reads what changed
/// between them: a counter read after the loop keeps them apart (Mesa
/// then has a phi after the loop, `opt_loop_merge_terminators` gives up),
/// which the walk still refuses rather than merging.
#[test]
fn a_counter_read_after_the_loop_is_not_merged() {
    let r = mali_ref::Reference::load("deqp_s3b_vsloop_dwexits_condbreak_uni");
    let vs = r.vs.replace("v_color = res.rgb;", "v_color = res.rgb + vec3(float(i));");
    assert_ne!(vs, r.vs);
    mali_ref::assert_gap_or_compiles(&vs, &r.fs, "a loop in a vertex shader");
    assert!(mali_ref::compile_pair(&vs, &r.fs).is_err(), "a counter read after the loop must not merge the exits");
}
