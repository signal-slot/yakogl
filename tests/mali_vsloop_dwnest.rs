// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex `do .. while` nests of dEQP-GLES2 (plan #494 item
//! `fix-vsloop-dw-nest`, LoopVertex cause U8a of `design-vsloop`):
//! `loops.do_while_{dynamic,uniform}_iterations.{nested,nested_sequence,
//! nested_tricky_dataflow_1,nested_tricky_dataflow_2}_vertex`. Their outer
//! loop's only jump is its trailing exit test (`while (++i < ui_N)`) and
//! its body holds jump-free kept loops, so the walk used to take it as a
//! loop to unroll with its jumps (`Step::JLoop`) and refuse the inner loop
//! ("a loop in a vertex shader is not lowered yet"). Mesa keeps both loops,
//! each with its test at the bottom: the step's `IADD_IMM.i32`, `ICMP_OR
//! .s32.ge.m1 .. u6.w0` (`u5.w1` for the outer one), `BRANCHZ`, the latch's
//! two `MKVEC.v2i16` and the back edge. The walk now keeps such an outer
//! loop (nir/kj.rs `vs_dw_nest_kept`, nir/walk.rs `dw_outer`): its test is
//! `vs_kept_head`'s where it stands, at the end of the body, the inner loops
//! walked as `outer_kept`'s.
//!
//! [`CAPPED`] are Mesa's words with the kept-loop cap's (3 words per loop,
//! the DELIBERATE deviation of every kept loop, docs/notes/mali-loop-board-failures.md),
//! compared word for word through [`CapEdit`] as
//! `src/shaderc/online/mali/tests.rs` does; every exit test is Mesa's with
//! the cap's stop OR-ed in. [`DIFFERS`] compile with other words, pinned by
//! their word counts (none now). [`REFUSED`] are still refused, with their
//! refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vsloop_dwnest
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
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start taking the
    /// pre-header's `.reconverge`, the exit test's third source `rs^`, a
    /// register the counter moved, a branch offset over the cap's words.
    Fix(usize, u64),
}

/// The words of the cap ([`CapEdit::Add`]), whatever their registers.
fn cap_word(w: u64) -> bool {
    let start = w & 0xffff_00ff_ffff_ffff == 0x5110_0000_0010_00c0;
    let step = w & 0xffff_00ff_ffff_ff00 == 0x0110_00ff_ffff_ff00;
    let stop = w & 0xffff_00ff_ffff_ff00 == 0x00f8_0004_80c0_c000;
    start || step || stop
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
    assert_eq!(adds % 3, 0, "{name}: the cap is 3 words per kept loop");
    let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// deqp_loops2_vs_do_uni_nested (`loops.do_while_uniform_iterations.nested_vertex`):
/// Mesa's 31 words, two kept loops; the inner loop's start (`j = 0`) is the
/// first word of the outer header, the outer step and test after the inner
/// loop's exit.
const DO_UNI_NESTED: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(7, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Fix(8, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Add(9, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(10, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(11, 0x00f8c10280418c04), // ICMP_OR.s32.ge.m1 r1, r4, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u6.w0, 0x0)
    CapEdit::Fix(13, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(14, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    CapEdit::Fix(19, 0x00f8c10280418b02), // ICMP_OR.s32.ge.m1 r1, r2, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u5.w1, 0x0)
    CapEdit::Fix(21, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(22, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
    CapEdit::Fix(25, 0x0090c100000b0006), // F16_TO_F32 r1, r6.h0 (Mesa: F16_TO_F32 r1, r4.h0)
    CapEdit::Fix(26, 0x0090c200100b0046), // F16_TO_F32 r2, r6^.h1 (Mesa: F16_TO_F32 r2, r4^.h1)
];

/// deqp_loops2_vs_do_dyn_nested (`loops.do_while_dynamic_iterations.nested_vertex`):
/// the `one * ui_N` bound twin, each bound's `IMUL.i32` in its loop's
/// header; Mesa's 37 words.
const DO_DYN_NESTED: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(11, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
    CapEdit::Fix(13, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Add(14, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(15, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(16, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
    CapEdit::Fix(18, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(19, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(20, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Add(23, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(24, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(25, 0x00f8c20280454203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r5^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
    CapEdit::Fix(27, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(28, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
    CapEdit::Fix(31, 0x0090c100000b0007), // F16_TO_F32 r1, r7.h0 (Mesa: F16_TO_F32 r1, r5.h0)
    CapEdit::Fix(32, 0x0090c200100b0047), // F16_TO_F32 r2, r7^.h1 (Mesa: F16_TO_F32 r2, r5^.h1)
];

/// deqp_vsloop_do_uni_nested_sequence (`loops.do_while_uniform_iterations.nested_sequence_vertex`):
/// two kept loops in sequence in the kept outer one, the second inner
/// loop's phis the first one's exit pairs; Mesa's 39 words, three caps.
const DO_UNI_NESTED_SEQUENCE: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(7, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Fix(8, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Add(9, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(10, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(11, 0x00f8c10280418b04), // ICMP_OR.s32.ge.m1 r1, r4, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
    CapEdit::Fix(13, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(14, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(16, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32.reconverge r1, r4^)
    CapEdit::Add(17, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(18, 0x0091c60000000040), // MOV.i32 r6, r0^ (Mesa: MOV.i32 r4, r0^)
    CapEdit::Fix(19, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Add(20, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(21, 0x00f8c00480c0c005), // ICMP_OR.s32.lt.m1 r0, r5, 0x0, 0x0
    CapEdit::Fix(22, 0x00f8c00280408c04), // ICMP_OR.s32.ge.m1 r0, r4, u6.w0, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r3, u6.w0, 0x0)
    CapEdit::Fix(24, 0x00a1c00010050106), // MKVEC.v2i16 r0, r6.h1, r1.h0 (Mesa: MKVEC.v2i16 r0, r4.h1, r1.h0)
    CapEdit::Fix(25, 0x00a1c10010054641), // MKVEC.v2i16 r1, r1^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
    CapEdit::Fix(26, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Add(28, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(29, 0x00f8c00480c0c003), // ICMP_OR.s32.lt.m1 r0, r3, 0x0, 0x0
    CapEdit::Fix(30, 0x00f8c00280408c02), // ICMP_OR.s32.ge.m1 r0, r2, u6.w0, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r2, u6.w0, 0x0)
    CapEdit::Fix(33, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
    CapEdit::Fix(34, 0x501fc017ffffe2c0), // BRANCHZ.eq.reconverge 0x0, offset:-30 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-22)
    CapEdit::Fix(37, 0x0090c200000b0046), // F16_TO_F32 r2, r6^.h0 (Mesa: F16_TO_F32 r2, r4^.h0)
];

/// deqp_loops2_vs_do_dyn_nested_sequence (`loops.do_while_dynamic_iterations.nested_sequence_vertex`):
/// the `one * ui_N` twin; Mesa's 45 words, three caps.
const DO_DYN_NESTED_SEQUENCE: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(11, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
    CapEdit::Fix(13, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Add(14, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(15, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(16, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
    CapEdit::Fix(18, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(19, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(20, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(21, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32.reconverge r2, r5^)
    CapEdit::Add(22, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(23, 0x0091c70000000041), // MOV.i32 r7, r1^ (Mesa: MOV.i32 r5, r1^)
    CapEdit::Fix(25, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Add(26, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(27, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(28, 0x00f8c80280480105), // ICMP_OR.s32.ge.m1 r8, r5, r1, r8^ (Mesa: ICMP_OR.s32.ge.m1 r6, r4, r1, 0x0)
    CapEdit::Fix(29, 0x501fc02000000348), // BRANCHZ.reconverge r8^.h0, offset:3 (Mesa: BRANCHZ.reconverge r6^.h0, offset:3)
    CapEdit::Fix(30, 0x00a1c10010050207), // MKVEC.v2i16 r1, r7.h1, r2.h0 (Mesa: MKVEC.v2i16 r1, r5.h1, r2.h0)
    CapEdit::Fix(31, 0x00a1c20010054742), // MKVEC.v2i16 r2, r2^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r5^.h0)
    CapEdit::Fix(32, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Add(34, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(35, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(36, 0x00f8c10280454103), // ICMP_OR.s32.ge.m1 r1, r3, r1^, r5^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, r1^, 0x0)
    CapEdit::Fix(39, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
    CapEdit::Fix(40, 0x501fc017ffffe0c0), // BRANCHZ.eq.reconverge 0x0, offset:-32 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-24)
    CapEdit::Fix(43, 0x0090c200000b0047), // F16_TO_F32 r2, r7^.h0 (Mesa: F16_TO_F32 r2, r5^.h0)
];

/// deqp_loops2_vs_do_uni_nested_tricky_dataflow_1
/// (`loops.do_while_uniform_iterations.nested_tricky_dataflow_1_vertex`):
/// `res = coords;` at the top of the outer body; Mesa narrows `coords` once
/// before the outer loop (`V2F32_TO_V2F16`) and copies the pairs in the
/// outer header (`MOV.i32`), the `f2f16` that `vs_kept_begin` reuses since
/// plan #494 `fix-vsloop-tricky` (tests/mali_vsloop_tricky.rs); Mesa's 31
/// words. Its outer loop has no `MKVEC.v2i16`, the stored vector being dead
/// at its latch.
const DO_UNI_TRICKY_1: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x0091c40000000000), // MOV.i32 r4, r0 (Mesa: MOV.i32 r3, r0)
    CapEdit::Fix(6, 0x0091c50000000001), // MOV.i32 r5, r1 (Mesa: MOV.i32 r4, r1)
    CapEdit::Fix(7, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(9, 0x0091c80000000045), // MOV.i32 r8, r5^ (Mesa: MOV.i32 r6, r4^)
    CapEdit::Fix(10, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Add(11, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(12, 0x00f8c50480c0c007), // ICMP_OR.s32.lt.m1 r5, r7, 0x0, 0x0
    CapEdit::Fix(13, 0x00f8c50280458b06), // ICMP_OR.s32.ge.m1 r5, r6, u5.w1, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r5, u5.w1, 0x0)
    CapEdit::Fix(14, 0x501fc02000000345), // BRANCHZ.reconverge r5^.h0, offset:3 (Mesa: BRANCHZ.reconverge r4^.h0, offset:3)
    CapEdit::Fix(15, 0x00a1c50010050408), // MKVEC.v2i16 r5, r8.h1, r4.h0 (Mesa: MKVEC.v2i16 r4, r6.h1, r3.h0)
    CapEdit::Fix(16, 0x00a1c40010054844), // MKVEC.v2i16 r4, r4^.h1, r8^.h0 (Mesa: MKVEC.v2i16 r3, r3^.h1, r6^.h0)
    CapEdit::Fix(17, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Add(19, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(20, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
    CapEdit::Fix(21, 0x00f8c50280458c02), // ICMP_OR.s32.ge.m1 r5, r2, u6.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u6.w0, 0x0)
    CapEdit::Fix(22, 0x501fc02000000145), // BRANCHZ.reconverge r5^.h0, offset:1 (Mesa: BRANCHZ.reconverge r4^.h0, offset:1)
    CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
    CapEdit::Fix(24, 0x0090c000100b0044), // F16_TO_F32 r0, r4^.h1 (Mesa: F16_TO_F32 r0, r3^.h1)
    CapEdit::Fix(25, 0x0090c100000b0008), // F16_TO_F32 r1, r8.h0 (Mesa: F16_TO_F32 r1, r6.h0)
    CapEdit::Fix(26, 0x0090c200100b0048), // F16_TO_F32 r2, r8^.h1 (Mesa: F16_TO_F32 r2, r6^.h1)
];

/// deqp_vsloop2_do_dyn_nested_tricky_dataflow_1 (the `one * ui_N` bound
/// twin): Mesa's 37 words.
const DO_DYN_TRICKY_1: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x0091c50000000001), // MOV.i32 r5, r1 (Mesa: MOV.i32 r4, r1)
    CapEdit::Fix(10, 0x0091c60000000002), // MOV.i32 r6, r2 (Mesa: MOV.i32 r5, r2)
    CapEdit::Fix(11, 0x0110c700000000c0), // IADD_IMM.i32 r7, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r6, 0x0, #0x0)
    CapEdit::Add(12, 0x5110c800001000c0), // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
    CapEdit::Fix(13, 0x0091c90000000046), // MOV.i32 r9, r6^ (Mesa: MOV.i32 r7, r5^)
    CapEdit::Fix(14, 0x00a0c600000a8b00), // IMUL.i32 r6, r0, u5.w1 (Mesa: IMUL.i32 r5, r0, u5.w1)
    CapEdit::Fix(15, 0x0110c70000000147), // IADD_IMM.i32 r7, r7^, #0x1 (Mesa: IADD_IMM.i32 r6, r6^, #0x1)
    CapEdit::Add(16, 0x0110c8ffffffff48), // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
    CapEdit::Add(17, 0x00f8ca0480c0c008), // ICMP_OR.s32.lt.m1 r10, r8, 0x0, 0x0
    CapEdit::Fix(18, 0x00f8c602804a4607), // ICMP_OR.s32.ge.m1 r6, r7, r6^, r10^ (Mesa: ICMP_OR.s32.ge.m1 r5, r6, r5^, 0x0)
    CapEdit::Fix(19, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
    CapEdit::Fix(20, 0x00a1c60010050509), // MKVEC.v2i16 r6, r9.h1, r5.h0 (Mesa: MKVEC.v2i16 r5, r7.h1, r4.h0)
    CapEdit::Fix(21, 0x00a1c50010054945), // MKVEC.v2i16 r5, r5^.h1, r9^.h0 (Mesa: MKVEC.v2i16 r4, r4^.h1, r7^.h0)
    CapEdit::Fix(22, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(23, 0x00a0c600000a8c00), // IMUL.i32 r6, r0, u6.w0 (Mesa: IMUL.i32 r5, r0, u6.w0)
    CapEdit::Add(25, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(26, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
    CapEdit::Fix(27, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
    CapEdit::Fix(28, 0x501fc02000000146), // BRANCHZ.reconverge r6^.h0, offset:1 (Mesa: BRANCHZ.reconverge r5^.h0, offset:1)
    CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
    CapEdit::Fix(30, 0x0090c000100b0045), // F16_TO_F32 r0, r5^.h1 (Mesa: F16_TO_F32 r0, r4^.h1)
    CapEdit::Fix(31, 0x0090c100000b0009), // F16_TO_F32 r1, r9.h0 (Mesa: F16_TO_F32 r1, r7.h0)
    CapEdit::Fix(32, 0x0090c200100b0049), // F16_TO_F32 r2, r9^.h1 (Mesa: F16_TO_F32 r2, r7^.h1)
];

/// The references that are Mesa's words with the cap's.
const CAPPED: &[(&str, &[CapEdit])] = &[
    ("deqp_loops2_vs_do_uni_nested", DO_UNI_NESTED),
    ("deqp_loops2_vs_do_dyn_nested", DO_DYN_NESTED),
    ("deqp_vsloop_do_uni_nested_sequence", DO_UNI_NESTED_SEQUENCE),
    ("deqp_loops2_vs_do_dyn_nested_sequence", DO_DYN_NESTED_SEQUENCE),
    ("deqp_loops2_vs_do_uni_nested_tricky_dataflow_1", DO_UNI_TRICKY_1),
    ("deqp_vsloop2_do_dyn_nested_tricky_dataflow_1", DO_DYN_TRICKY_1),
];

/// The references that compile with other words: each with the words of
/// its `vs.varying`, ours and Mesa's, the one region that differs. None
/// since plan #494 `fix-vsloop-tricky` made the `nested_tricky_dataflow_1`
/// shape's ([`DO_UNI_TRICKY_1`], [`DO_DYN_TRICKY_1`]) Mesa's.
const DIFFERS: &[(&str, usize, usize)] = &[];

/// The references still refused, with their refusal. The
/// `nested_tricky_dataflow_2` shape's inner loop is a `while (j++ < N)`,
/// whose step Mesa keeps in a nested loop's header (nir/liveness.rs
/// `vs_split_alu_of_phi`'s nested refusal, the while nests of
/// deqp_loops2_vs_wh_uni_nested), and its outer body stores the carried
/// vector back (`coords = res;`): later items (LoopVertex U8c and the while
/// nests).
const REFUSED: &[(&str, &str)] = &[
    ("deqp_vsloop_do_dyn_nested_tricky_dataflow_2", VS_LOOP),
    ("deqp_loopvs_do_uni_nested_tricky_dataflow_2", VS_LOOP),
];

const VS_LOOP: &str = "Valhall: a loop in a vertex shader is not lowered yet";

#[test]
fn capped() {
    for &(name, edits) in CAPPED {
        assert_capped(name, edits);
    }
}

#[test]
fn differences_pinned() {
    let mut moved = Vec::new();
    for &(name, ours, mesa) in DIFFERS {
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(p) => {
                let d = mali_ref::differences(&r, &p);
                let want = format!("vs.varying: {ours} words ours, {mesa} reference");
                if d.len() != 1 || !d[0].starts_with(&want) {
                    moved.push(format!("{name}: expected only `{want}`, got:\n{}", d.join("\n")));
                }
            }
            Err(e) => moved.push(format!("{name}: refused with: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

#[test]
fn refusals_pinned() {
    for &(name, text) in REFUSED {
        mali_ref::assert_gap_or_compiles_ref(name, text);
    }
}
