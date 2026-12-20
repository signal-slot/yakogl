// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex `nested_tricky_dataflow` nests of dEQP-GLES2 (plan #494 item
//! `fix-vsloop-tricky`, LoopVertex cause U8c of `design-vsloop`):
//! `loops.{for,while}_{dynamic,uniform}_iterations.nested_tricky_dataflow_{1,2}_vertex`.
//! Their outer body stores the vector the inner loop carries (`_1`: `res =
//! coords;` before the inner loop; `_2`: `res = coords.wxyz;` before it and
//! `coords = res;` after it), which the walk refused (nir/walk.rs, "the
//! outer body storing a float local besides the inner loop"). Mesa keeps
//! both loops and:
//!
//! - narrows `coords` once, before the outer loop: the inner loop's entry
//!   pairs are those `V2F32_TO_V2F16`s, copied in the outer header (`MOV.i32
//!   r2, r0`, `MOV.i32 r3, r1`; nir/kept.rs `vs_kept_begin`'s CSE);
//! - `_1`: carries `res.xy` and `res.z` alone over the outer loop, `w` being
//!   set again before any read and not read after the loop (`U16_TO_U32 r2,
//!   r1.h0` before it, `U16_TO_U32 r2, r2^.h0` in its latch;
//!   nir/kept_end.rs `vs_shrink_pair_phis`);
//! - `_2`: carries one pair of phis for `res` and `coords`, equal at entry and
//!   at each latch (nir/kept_end.rs `vs_merge_pair_phis`), the inner pairs
//!   grouped as `coords.wxyz` makes them (`(y, z)`, `(w, x)`), and the outer
//!   latch's two `MKVEC.v2i16` after the inner loop;
//! - in the `while (j++ < n)` forms, keeps each step in its header: the
//!   latch holds no work, so `opt_split_alu_of_phi` splits nothing.
//!
//! Every reference is Mesa's words with the kept-loop cap's (3 words per
//! loop, the DELIBERATE deviation of every kept loop,
//! docs/notes/mali-loop-board-failures.md), compared word for word through
//! [`CapEdit`] as `src/shaderc/online/mali/tests.rs` does; every exit test is
//! Mesa's with the cap's stop OR-ed in.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vsloop_tricky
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

/// deqp_loops2_vs_for_uni_nested_tricky_dataflow_1
/// (`loops.for_uniform_iterations.nested_tricky_dataflow_1_vertex`): Mesa's
/// 36 words, the outer phis `res.xy` and `res.z`.
const FOR_UNI_1: &[CapEdit] = &[
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
    CapEdit::Fix(9, 0x00f8c60280468c04), // ICMP_OR.s32.ge.m1 r6, r4, u6.w0, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u6.w0, 0x0)
    CapEdit::Fix(10, 0x501fc02000001246), // BRANCHZ.reconverge r6^.h0, offset:18 (Mesa: BRANCHZ.reconverge r5^.h0, offset:15)
    CapEdit::Fix(13, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(14, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(15, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
    CapEdit::Add(17, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(18, 0x00f8c30480c0c007), // ICMP_OR.s32.lt.m1 r3, r7, 0x0, 0x0
    CapEdit::Fix(19, 0x00f8c30280438b06), // ICMP_OR.s32.ge.m1 r3, r6, u5.w1, r3^ (Mesa: ICMP_OR.s32.ge.m1 r3, r5, u5.w1, 0x0)
    CapEdit::Fix(21, 0x00a1c30010050802), // MKVEC.v2i16 r3, r2.h1, r8.h0 (Mesa: MKVEC.v2i16 r3, r2.h1, r6.h0)
    CapEdit::Fix(22, 0x00a1c20010054248), // MKVEC.v2i16 r2, r8^.h1, r2^.h0 (Mesa: MKVEC.v2i16 r2, r6^.h1, r2^.h0)
    CapEdit::Fix(23, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Fix(24, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(27, 0x0091c30000000048), // MOV.i32 r3, r8^ (Mesa: MOV.i32 r3, r6^)
    CapEdit::Fix(28, 0x501fc017ffffeac0), // BRANCHZ.eq.reconverge 0x0, offset:-22 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-17)
];

/// deqp_loops2_vs_for_uni_nested_tricky_dataflow_2
/// (`loops.for_uniform_iterations.nested_tricky_dataflow_2_vertex`): Mesa's
/// 31 words, one pair of outer phis for `res` and `coords`.
const FOR_UNI_2: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w0, 0x0)
    CapEdit::Fix(8, 0x501fc02000000f44), // BRANCHZ.reconverge r4^.h0, offset:15 (Mesa: BRANCHZ.reconverge r3^.h0, offset:12)
    CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
    CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
    CapEdit::Fix(14, 0x00f8c10280418b04), // ICMP_OR.s32.ge.m1 r1, r4, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
    CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
    CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
    CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
    CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(20, 0x00a1c10010050600), // MKVEC.v2i16 r1, r0.h1, r6.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r4.h0)
    CapEdit::Fix(21, 0x00a1c00010054046), // MKVEC.v2i16 r0, r6^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r0^.h0)
    CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
];

/// deqp_vsloop_for_dyn_nested_tricky_dataflow_1 (the `one * ui_N` bound
/// twin of [`FOR_UNI_1`]): Mesa's 42 words.
const FOR_DYN_1: &[CapEdit] = &[
    CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(11, 0x00a0c700000a8c00), // IMUL.i32 r7, r0, u6.w0 (Mesa: IMUL.i32 r6, r0, u6.w0)
    CapEdit::Add(12, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(13, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(14, 0x00f8c70280484705), // ICMP_OR.s32.ge.m1 r7, r5, r7^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r6, r5, r6^, 0x0)
    CapEdit::Fix(15, 0x501fc02000001347), // BRANCHZ.reconverge r7^.h0, offset:19 (Mesa: BRANCHZ.reconverge r6^.h0, offset:16)
    CapEdit::Fix(18, 0x0110c700000000c0), // IADD_IMM.i32 r7, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r6, 0x0, #0x0)
    CapEdit::Add(19, 0x5110c800001000c0), // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
    CapEdit::Fix(20, 0x0091c90000000043), // MOV.i32 r9, r3^ (Mesa: MOV.i32 r7, r3^)
    CapEdit::Add(23, 0x0110c8ffffffff48), // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
    CapEdit::Add(24, 0x00f8ca0480c0c008), // ICMP_OR.s32.lt.m1 r10, r8, 0x0, 0x0
    CapEdit::Fix(25, 0x00f8c402804a4407), // ICMP_OR.s32.ge.m1 r4, r7, r4^, r10^ (Mesa: ICMP_OR.s32.ge.m1 r4, r6, r4^, 0x0)
    CapEdit::Fix(27, 0x00a1c40010050903), // MKVEC.v2i16 r4, r3.h1, r9.h0 (Mesa: MKVEC.v2i16 r4, r3.h1, r7.h0)
    CapEdit::Fix(28, 0x00a1c30010054349), // MKVEC.v2i16 r3, r9^.h1, r3^.h0 (Mesa: MKVEC.v2i16 r3, r7^.h1, r3^.h0)
    CapEdit::Fix(29, 0x0110c70000000147), // IADD_IMM.i32 r7, r7^, #0x1 (Mesa: IADD_IMM.i32 r6, r6^, #0x1)
    CapEdit::Fix(30, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
    CapEdit::Fix(33, 0x0091c40000000049), // MOV.i32 r4, r9^ (Mesa: MOV.i32 r4, r7^)
    CapEdit::Fix(34, 0x501fc017ffffe8c0), // BRANCHZ.eq.reconverge 0x0, offset:-24 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-19)
];

/// deqp_loops2_vs_for_dyn_nested_tricky_dataflow_2 (the `one * ui_N` bound
/// twin of [`FOR_UNI_2`]): Mesa's 37 words.
const FOR_DYN_2: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x00a0c500000a8c00), // IMUL.i32 r5, r0, u6.w0 (Mesa: IMUL.i32 r4, r0, u6.w0)
    CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
    CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
    CapEdit::Fix(13, 0x501fc02000001045), // BRANCHZ.reconverge r5^.h0, offset:16 (Mesa: BRANCHZ.reconverge r4^.h0, offset:13)
    CapEdit::Fix(14, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(15, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(16, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
    CapEdit::Add(18, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(19, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(20, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
    CapEdit::Fix(22, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
    CapEdit::Fix(23, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
    CapEdit::Fix(24, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
    CapEdit::Fix(25, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(26, 0x00a1c20010050701), // MKVEC.v2i16 r2, r1.h1, r7.h0 (Mesa: MKVEC.v2i16 r2, r1.h1, r5.h0)
    CapEdit::Fix(27, 0x00a1c10010054147), // MKVEC.v2i16 r1, r7^.h1, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h1, r1^.h0)
    CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
];

/// deqp_vsloop_wh_uni_nested_tricky_dataflow_1 (`while (i++ < ui_three)`
/// around `while (j++ < ui_two)`): Mesa's 36 words, each step in its header.
const WH_UNI_1: &[CapEdit] = &[
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
    CapEdit::Fix(9, 0x00f8c60280468c04), // ICMP_OR.s32.ge.m1 r6, r4, u6.w0, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u6.w0, 0x0)
    CapEdit::Fix(11, 0x501fc02000001146), // BRANCHZ.reconverge r6^.h0, offset:17 (Mesa: BRANCHZ.reconverge r5^.h0, offset:14)
    CapEdit::Fix(14, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(15, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(16, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
    CapEdit::Add(18, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(19, 0x00f8c30480c0c007), // ICMP_OR.s32.lt.m1 r3, r7, 0x0, 0x0
    CapEdit::Fix(20, 0x00f8c30280438b06), // ICMP_OR.s32.ge.m1 r3, r6, u5.w1, r3^ (Mesa: ICMP_OR.s32.ge.m1 r3, r5, u5.w1, 0x0)
    CapEdit::Fix(21, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Fix(23, 0x00a1c30010050802), // MKVEC.v2i16 r3, r2.h1, r8.h0 (Mesa: MKVEC.v2i16 r3, r2.h1, r6.h0)
    CapEdit::Fix(24, 0x00a1c20010054248), // MKVEC.v2i16 r2, r8^.h1, r2^.h0 (Mesa: MKVEC.v2i16 r2, r6^.h1, r2^.h0)
    CapEdit::Fix(25, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
    CapEdit::Fix(27, 0x0091c30000000048), // MOV.i32 r3, r8^ (Mesa: MOV.i32 r3, r6^)
    CapEdit::Fix(28, 0x501fc017ffffeac0), // BRANCHZ.eq.reconverge 0x0, offset:-22 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-17)
];

/// deqp_loopvs_wh_uni_nested_tricky_dataflow_2: Mesa's 31 words.
const WH_UNI_2: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u6.w0, 0x0)
    CapEdit::Fix(9, 0x501fc02000000e44), // BRANCHZ.reconverge r4^.h0, offset:14 (Mesa: BRANCHZ.reconverge r3^.h0, offset:11)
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
    CapEdit::Fix(21, 0x00a1c10010050600), // MKVEC.v2i16 r1, r0.h1, r6.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r4.h0)
    CapEdit::Fix(22, 0x00a1c00010054046), // MKVEC.v2i16 r0, r6^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r0^.h0)
    CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
];

/// deqp_loops2_vs_wh_dyn_nested_tricky_dataflow_1: Mesa's 42 words.
const WH_DYN_1: &[CapEdit] = &[
    CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(11, 0x00a0c700000a8c00), // IMUL.i32 r7, r0, u6.w0 (Mesa: IMUL.i32 r6, r0, u6.w0)
    CapEdit::Add(12, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(13, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
    CapEdit::Fix(14, 0x00f8c70280484705), // ICMP_OR.s32.ge.m1 r7, r5, r7^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r6, r5, r6^, 0x0)
    CapEdit::Fix(16, 0x501fc02000001247), // BRANCHZ.reconverge r7^.h0, offset:18 (Mesa: BRANCHZ.reconverge r6^.h0, offset:15)
    CapEdit::Fix(19, 0x0110c700000000c0), // IADD_IMM.i32 r7, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r6, 0x0, #0x0)
    CapEdit::Add(20, 0x5110c800001000c0), // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
    CapEdit::Fix(21, 0x0091c90000000043), // MOV.i32 r9, r3^ (Mesa: MOV.i32 r7, r3^)
    CapEdit::Add(24, 0x0110c8ffffffff48), // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
    CapEdit::Add(25, 0x00f8ca0480c0c008), // ICMP_OR.s32.lt.m1 r10, r8, 0x0, 0x0
    CapEdit::Fix(26, 0x00f8c402804a4407), // ICMP_OR.s32.ge.m1 r4, r7, r4^, r10^ (Mesa: ICMP_OR.s32.ge.m1 r4, r6, r4^, 0x0)
    CapEdit::Fix(27, 0x0110c70000000147), // IADD_IMM.i32 r7, r7^, #0x1 (Mesa: IADD_IMM.i32 r6, r6^, #0x1)
    CapEdit::Fix(29, 0x00a1c40010050903), // MKVEC.v2i16 r4, r3.h1, r9.h0 (Mesa: MKVEC.v2i16 r4, r3.h1, r7.h0)
    CapEdit::Fix(30, 0x00a1c30010054349), // MKVEC.v2i16 r3, r9^.h1, r3^.h0 (Mesa: MKVEC.v2i16 r3, r7^.h1, r3^.h0)
    CapEdit::Fix(31, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
    CapEdit::Fix(33, 0x0091c40000000049), // MOV.i32 r4, r9^ (Mesa: MOV.i32 r4, r7^)
    CapEdit::Fix(34, 0x501fc017ffffe8c0), // BRANCHZ.eq.reconverge 0x0, offset:-24 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-19)
];

/// deqp_vsloop2_wh_dyn_nested_tricky_dataflow_2: Mesa's 37 words.
const WH_DYN_2: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x00a0c500000a8c00), // IMUL.i32 r5, r0, u6.w0 (Mesa: IMUL.i32 r4, r0, u6.w0)
    CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
    CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
    CapEdit::Fix(14, 0x501fc02000000f45), // BRANCHZ.reconverge r5^.h0, offset:15 (Mesa: BRANCHZ.reconverge r4^.h0, offset:12)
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
    CapEdit::Fix(27, 0x00a1c20010050701), // MKVEC.v2i16 r2, r1.h1, r7.h0 (Mesa: MKVEC.v2i16 r2, r1.h1, r5.h0)
    CapEdit::Fix(28, 0x00a1c10010054147), // MKVEC.v2i16 r1, r7^.h1, r1^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h1, r1^.h0)
    CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
];

/// intloop_loop_nested_vs (drawn without uniform values): a `for` nest
/// without stores, then the `nested_tricky_dataflow_2` nest, `res` entering
/// the second as the first one left it; Mesa's 53 words, four caps.
const INTLOOP_NESTED: &[CapEdit] = &[
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
    CapEdit::Fix(9, 0x00f8c60280468b04), // ICMP_OR.s32.ge.m1 r6, r4, u5.w1, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u5.w1, 0x0)
    CapEdit::Fix(10, 0x501fc02000000e46), // BRANCHZ.reconverge r6^.h0, offset:14 (Mesa: BRANCHZ.reconverge r5^.h0, offset:11)
    CapEdit::Fix(11, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
    CapEdit::Add(12, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
    CapEdit::Fix(13, 0x0091c80000000043), // MOV.i32 r8, r3^ (Mesa: MOV.i32 r6, r3^)
    CapEdit::Add(14, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
    CapEdit::Add(15, 0x00f8c30480c0c007), // ICMP_OR.s32.lt.m1 r3, r7, 0x0, 0x0
    CapEdit::Fix(16, 0x00f8c30280438c06), // ICMP_OR.s32.ge.m1 r3, r6, u6.w0, r3^ (Mesa: ICMP_OR.s32.ge.m1 r3, r5, u6.w0, 0x0)
    CapEdit::Fix(18, 0x00a1c30010050208), // MKVEC.v2i16 r3, r8.h1, r2.h0 (Mesa: MKVEC.v2i16 r3, r6.h1, r2.h0)
    CapEdit::Fix(19, 0x00a1c20010054842), // MKVEC.v2i16 r2, r2^.h1, r8^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r6^.h0)
    CapEdit::Fix(20, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
    CapEdit::Fix(21, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(23, 0x0091c30000000048), // MOV.i32 r3, r8^ (Mesa: MOV.i32 r3, r6^)
    CapEdit::Fix(24, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
    CapEdit::Fix(25, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(26, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Add(27, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(28, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
    CapEdit::Fix(29, 0x00f8c60280468c04), // ICMP_OR.s32.ge.m1 r6, r4, u6.w0, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u6.w0, 0x0)
    CapEdit::Fix(30, 0x501fc02000001046), // BRANCHZ.reconverge r6^.h0, offset:16 (Mesa: BRANCHZ.reconverge r5^.h0, offset:13)
    CapEdit::Fix(31, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(32, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
    CapEdit::Fix(33, 0x0091c70000000041), // MOV.i32 r7, r1^ (Mesa: MOV.i32 r5, r1^)
    CapEdit::Add(34, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
    CapEdit::Add(35, 0x00f8c10480c0c006), // ICMP_OR.s32.lt.m1 r1, r6, 0x0, 0x0
    CapEdit::Fix(36, 0x00f8c10280418b03), // ICMP_OR.s32.ge.m1 r1, r3, u5.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u5.w1, 0x0)
    CapEdit::Fix(38, 0x00a1c10010050007), // MKVEC.v2i16 r1, r7.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r5.h1, r0.h0)
    CapEdit::Fix(39, 0x00a1c00010054740), // MKVEC.v2i16 r0, r0^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r5^.h0)
    CapEdit::Fix(41, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
    CapEdit::Fix(42, 0x00a1c10010050700), // MKVEC.v2i16 r1, r0.h1, r7.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r5.h0)
    CapEdit::Fix(43, 0x00a1c00010054047), // MKVEC.v2i16 r0, r7^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r5^.h1, r0^.h0)
    CapEdit::Fix(46, 0x501fc017ffffecc0), // BRANCHZ.eq.reconverge 0x0, offset:-20 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-15)
];

/// The `nested_tricky_dataflow` references of dEQP-GLES2 and their edits.
const CAPPED: &[(&str, &[CapEdit])] = &[
    ("deqp_loops2_vs_for_dyn_nested_tricky_dataflow_2", FOR_DYN_2),
    ("deqp_vsloop_for_dyn_nested_tricky_dataflow_1", FOR_DYN_1),
    ("deqp_vsloop_wh_uni_nested_tricky_dataflow_1", WH_UNI_1),
    ("deqp_loopvs_wh_uni_nested_tricky_dataflow_2", WH_UNI_2),
    ("deqp_loops2_vs_wh_dyn_nested_tricky_dataflow_1", WH_DYN_1),
    ("deqp_vsloop2_wh_dyn_nested_tricky_dataflow_2", WH_DYN_2),
];

#[test]
fn for_uniform_nested_tricky_dataflow_1() {
    assert_capped("deqp_loops2_vs_for_uni_nested_tricky_dataflow_1", FOR_UNI_1);
}

#[test]
fn for_uniform_nested_tricky_dataflow_2() {
    assert_capped("deqp_loops2_vs_for_uni_nested_tricky_dataflow_2", FOR_UNI_2);
}

#[test]
fn the_dynamic_and_while_twins() {
    for &(name, edits) in CAPPED {
        assert_capped(name, edits);
    }
}

#[test]
fn a_nest_after_a_nest() {
    assert_capped_ref(mali_ref::Reference::load_unset("intloop_loop_nested_vs"), INTLOOP_NESTED);
}
