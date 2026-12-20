// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The nested vertex loops of dEQP-GLES2 whose inner loop steps its
//! counter in the header, `while (j++ < N)` (plan #494 item
//! `fix-vsloop-whnest`, S3b contract C-S3B-VSLOOP-WHNEST): the six cases
//! `loops.while_{uniform,dynamic}_iterations.{nested,nested_sequence}_vertex`
//! and `loops.do_while_{uniform,dynamic}_iterations.nested_tricky_dataflow_2_vertex`,
//! which refused as LoopVertex at nir/liveness.rs (a nested kept loop with
//! a header step, "no reference of ours yet").
//!
//! Mesa 26.2.1 keeps every loop and every step in its header: the latch
//! holds no work (`nir_block_contains_work`), so `opt_split_alu_of_phi`
//! splits nothing; the header compares the old counter, then steps it,
//! before the exit branch (`ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0`,
//! `IADD_IMM.i32 r2, r2^, #0x1`, `BRANCHZ.reconverge r3^.h0`). That is the
//! walk's unsplit form; nir/kept_whnest.rs keeps the refusal only for a
//! latch that holds work, which no reference of ours has.
//!
//! The references are the committed Mesa 26.2.1 drm-shim ones whose
//! sources are byte-identical to the dEQP programs (design-vsloop's
//! shapes); `tools/mali/deqp_ref.sh --instrument shim` made each again
//! for this item, equal to the committed expect.json but for its `trace`
//! name. Each is Mesa's words with the kept-loop cap's (3 words per
//! loop, the DELIBERATE deviation of every kept loop,
//! docs/notes/mali-loop-board-failures.md), compared word for word through
//! [`CapEdit`] as tests/mali_vsloop_tricky.rs does; every exit test is
//! Mesa's with the cap's stop OR-ed in.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_s3b_vsloop_whnest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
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
    assert_capped_ref(mali_ref::Reference::load(name), edits);
}

/// [`assert_capped`] of a loaded reference.
fn assert_capped_ref(r: mali_ref::Reference, edits: &[CapEdit]) {
    let name = r.name.clone();
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let adds = edits.iter().filter(|e| matches!(e, CapEdit::Add(..))).count();
    assert_eq!(adds % 3, 0, "{name}: the cap is 3 words per kept loop");
    /* the shader NIR path's kept loop: Mesa's words, no cap (issue #11251) */
    let r = if cfg!(feature = "mali-shader-nir") {
        r
    } else {
        mali_ref::Reference { json: capped_json(&r.json, edits), ..r }
    };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// deqp_loops2_vs_wh_uni_nested
/// (`loops.while_uniform_iterations.nested_vertex`): `while (i++ < ui_two)` around `while (j++ < ui_three)`; Mesa's
/// 30 words.
const WH_UNI_NESTED: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448b02), // ICMP_OR.s32.ge.m1 r4, r2, u5.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u5.w1, 0x0)
    CapEdit::Fix(9, 0x501fc02000000d44), // BRANCHZ.reconverge r4^.h0, offset:13 (Mesa: BRANCHZ.reconverge r3^.h0, offset:10)
    CapEdit::Fix(10, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(11, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(12, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(14, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(15, 0x00f8c10280418c04), // ICMP_OR.s32.ge.m1 r1, r4, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u6.w0, 0x0)
    CapEdit::Fix(16, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Fix(18, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(19, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
    CapEdit::Fix(22, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
];

/// deqp_loops2_vs_wh_dyn_nested
/// (`loops.while_dynamic_iterations.nested_vertex`): the `one * ui_N` bound twin of [`WH_UNI_NESTED`]; Mesa's
/// 36 words.
const WH_DYN_NESTED: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x00a0c500000a8b00), // IMUL.i32 r5, r0, u5.w1 (Mesa: IMUL.i32 r4, r0, u5.w1)
    CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
    CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
    CapEdit::Fix(14, 0x501fc02000000e45), // BRANCHZ.reconverge r5^.h0, offset:14 (Mesa: BRANCHZ.reconverge r4^.h0, offset:11)
    CapEdit::Fix(15, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(16, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(17, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
    CapEdit::Add(19, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(20, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(21, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
    CapEdit::Fix(22, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Fix(24, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(25, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(26, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(27, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
    CapEdit::Fix(28, 0x501fc017ffffecc0), // BRANCHZ.eq.reconverge 0x0, offset:-20 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-15)
];

/// deqp_loops2_vs_wh_uni_nested_sequence
/// (`loops.while_uniform_iterations.nested_sequence_vertex`): two inner `while (j++ < N)` loops in sequence in the outer one, three caps; Mesa's
/// 38 words.
const WH_UNI_NESTED_SEQUENCE: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w0, 0x0)
    CapEdit::Fix(9, 0x501fc02000001844), // BRANCHZ.reconverge r4^.h0, offset:24 (Mesa: BRANCHZ.reconverge r3^.h0, offset:18)
    CapEdit::Fix(10, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(11, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(12, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(14, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(15, 0x00f8c10280418b04), // ICMP_OR.s32.ge.m1 r1, r4, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
    CapEdit::Fix(16, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Fix(18, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(19, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32.reconverge r1, r4^)
    CapEdit::Add(22, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(23, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Add(24, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(25, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(26, 0x00f8c10280418c04), // ICMP_OR.s32.ge.m1 r1, r4, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u6.w0, 0x0)
    CapEdit::Fix(27, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Fix(29, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(30, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(31, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(32, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
    CapEdit::Fix(33, 0x501fc017ffffe3c0), // BRANCHZ.eq.reconverge 0x0, offset:-29 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-21)
];

/// deqp_loops2_vs_wh_dyn_nested_sequence
/// (`loops.while_dynamic_iterations.nested_sequence_vertex`): the `one * ui_N` bound twin of [`WH_UNI_NESTED_SEQUENCE`]; Mesa's
/// 44 words.
const WH_DYN_NESTED_SEQUENCE: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x00a0c500000a8c00), // IMUL.i32 r5, r0, u6.w0 (Mesa: IMUL.i32 r4, r0, u6.w0)
    CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
    CapEdit::Fix(12, 0x00f8c60280460503), // ICMP_OR.s32.ge.m1 r6, r3, r5, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r4, 0x0)
    CapEdit::Fix(14, 0x501fc02000001946), // BRANCHZ.reconverge r6^.h0, offset:25 (Mesa: BRANCHZ.reconverge r5^.h0, offset:19)
    CapEdit::Fix(15, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(16, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(17, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
    CapEdit::Add(19, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(20, 0x00f8c90480c0c007), // ICMP_OR.s32.lt.m1 r9, r7, 0x0, 0x0
    CapEdit::Fix(21, 0x00f8c20280494206), // ICMP_OR.s32.ge.m1 r2, r6, r2^, r9^ (Mesa: ICMP_OR.s32.ge.m1 r2, r5, r2^, 0x0)
    CapEdit::Fix(22, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Fix(24, 0x00a1c20010050108), // MKVEC.v2i16 r2, r8.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r6.h1, r1.h0)
    CapEdit::Fix(25, 0x00a1c10010054841), // MKVEC.v2i16 r1, r1^.h1, r8^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r6^.h0)
    CapEdit::Fix(26, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(27, 0x0091c20000000048), // MOV.i32 r2, r8^ (Mesa: MOV.i32.reconverge r2, r6^)
    CapEdit::Add(28, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(29, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
    CapEdit::Add(30, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(31, 0x00f8c20480c0c007), // ICMP_OR.s32.lt.m1 r2, r7, 0x0, 0x0
    CapEdit::Fix(32, 0x00f8c20280420506), // ICMP_OR.s32.ge.m1 r2, r6, r5, r2^ (Mesa: ICMP_OR.s32.ge.m1 r2, r5, r4, 0x0)
    CapEdit::Fix(33, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Fix(35, 0x00a1c20010050108), // MKVEC.v2i16 r2, r8.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r6.h1, r1.h0)
    CapEdit::Fix(36, 0x00a1c10010054841), // MKVEC.v2i16 r1, r1^.h1, r8^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r6^.h0)
    CapEdit::Fix(37, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(38, 0x0091c20000000048), // MOV.i32 r2, r8^ (Mesa: MOV.i32 r2, r6^)
    CapEdit::Fix(39, 0x501fc017ffffe1c0), // BRANCHZ.eq.reconverge 0x0, offset:-31 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-23)
];

/// deqp_loopvs_do_uni_nested_tricky_dataflow_2
/// (`loops.do_while_uniform_iterations.nested_tricky_dataflow_2_vertex`): a `do .. while (++i < ui_three)` around `while (j++ < ui_two)`, its body storing `res = coords.wxyz;` before the inner loop and `coords = res;` after it; Mesa's
/// 31 words.
const DO_UNI_TRICKY_2: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(7, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Add(8, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(9, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(10, 0x00f8c10280418b04), // ICMP_OR.s32.ge.m1 r1, r4, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
    CapEdit::Fix(11, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Fix(13, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(14, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    CapEdit::Fix(19, 0x00f8c10280418c02), // ICMP_OR.s32.ge.m1 r1, r2, u6.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u6.w0, 0x0)
    CapEdit::Fix(21, 0x00a1c10010050600), // MKVEC.v2i16 r1, r0.h1, r6.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r4.h0)
    CapEdit::Fix(22, 0x00a1c00010054046), // MKVEC.v2i16 r0, r6^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r0^.h0)
    CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
    CapEdit::Fix(24, 0x0090c100100b0046), // F16_TO_F32 r1, r6^.h1 (Mesa: F16_TO_F32 r1, r4^.h1)
];

/// deqp_vsloop_do_dyn_nested_tricky_dataflow_2
/// (`loops.do_while_dynamic_iterations.nested_tricky_dataflow_2_vertex`): the `one * ui_N` bound twin of [`DO_UNI_TRICKY_2`]; Mesa's
/// 37 words.
const DO_DYN_TRICKY_2: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(11, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
    CapEdit::Add(13, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(14, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(15, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
    CapEdit::Fix(16, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Fix(18, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(19, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(20, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Add(23, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(24, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(25, 0x00f8c20280454203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r5^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
    CapEdit::Fix(27, 0x00a1c20010050701), // MKVEC.v2i16 r2, r1.h1, r7.h0 (Mesa: MKVEC.v2i16 r2, r1.h1, r5.h0)
    CapEdit::Fix(28, 0x00a1c10010054147), // MKVEC.v2i16 r1, r7^.h1, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h1, r1^.h0)
    CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
    CapEdit::Fix(30, 0x0090c000100b0047), // F16_TO_F32 r0, r7^.h1 (Mesa: F16_TO_F32 r0, r5^.h1)
];
/// The six references and their edits.
const CAPPED: &[(&str, &[CapEdit])] = &[
    ("deqp_loops2_vs_wh_uni_nested", WH_UNI_NESTED),
    ("deqp_loops2_vs_wh_dyn_nested", WH_DYN_NESTED),
    ("deqp_loops2_vs_wh_uni_nested_sequence", WH_UNI_NESTED_SEQUENCE),
    ("deqp_loops2_vs_wh_dyn_nested_sequence", WH_DYN_NESTED_SEQUENCE),
    ("deqp_loopvs_do_uni_nested_tricky_dataflow_2", DO_UNI_TRICKY_2),
    ("deqp_vsloop_do_dyn_nested_tricky_dataflow_2", DO_DYN_TRICKY_2),
];

#[test]
fn while_nests_and_do_while_tricky_2() {
    for &(name, edits) in CAPPED {
        assert_capped(name, edits);
    }
}

/// An inner `while (j++ < N)` loop whose latch holds work (`res =
/// res.yzwx * 0.5;`, a product besides the swizzle copy) would have its
/// step split by `opt_split_alu_of_phi`; no reference of ours has that
/// form, so it stays refused (nir/kept_whnest.rs): a gap, never a defect;
/// compiling later is the progress that brings its reference.
#[test]
fn a_latch_of_work_is_a_gap() {
    let r = mali_ref::Reference::load("deqp_loops2_vs_wh_uni_nested");
    let vs = r.vs.replace("res = res.yzwx;", "res = res.yzwx * 0.5;");
    assert_ne!(vs, r.vs);
    mali_ref::assert_gap_or_compiles(&vs, &r.fs, VS_LOOP);
}

const VS_LOOP: &str = "Valhall: a loop in a vertex shader is not lowered yet";
