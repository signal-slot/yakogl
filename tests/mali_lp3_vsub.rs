// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `shaders.indexing.vector_subscript.{vec2,vec4}_dynamic_loop_subscript_write_dynamic_loop_subscript_read_fragment`
//! shape of dEQP-GLES2 (plan #494, cause U9b): a `vec2` / `vec4` local
//! written in one kept loop (`tmp[i] = coords...`) and read in a second one
//! (`res += tmp[j]`), two kept loops in sequence. Since fix-lp3-seq lifted the
//! sequence gate (`nir_fs/walk_loop.rs`) both compile; no walk change was
//! needed. The references are Mesa 26.2.1's words of the same programs:
//! `deqp_loops_limits_vec2_dynamic_loop` (31 words) and
//! `deqp_loops_fs_vec_dyn` (the `vec4`, 44 words).
//!
//! Mesa keeps the loops, so our programs carry the pass counter the walk adds
//! (a DELIBERATE deviation from Mesa, as `tests/mali_deqp_loopundef.rs`): each
//! program is Mesa's words plus the cap's edits ([`CapEdit`]), every other
//! word, region and fact byte for byte. The cap moves every register after
//! the counter's up by one; the `vec4`'s write ladder also builds the
//! `z`/`w` pair's masks and `MUX.v2i16` after the `x`/`y` pair's where Mesa
//! builds them first (the `Fix` words 11-18 of [`VEC4`], the same order
//! difference `tests/mali_deqp_loopundef.rs` lists as `DIFFERS`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_lp3_vsub
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One change the kept-loop cap makes to a Mesa 26.2.1 fragment program, as
/// `src/shaderc/online/mali/tests.rs` `CapEdit`: positions are of the
/// result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start taking the
    /// pre-header's `.reconverge`, the head test's third source `rs^`, a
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

/// The words of `json`'s `fs.fragment` region with `edits` applied, written
/// back into a copy of `json`.
fn capped_json(json: &str, edits: &[CapEdit]) -> String {
    let region = json.find("\"fs.fragment\"").expect("an fs.fragment region");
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
/// `edits` on the fragment words.
fn assert_capped(name: &str, edits: &[CapEdit]) {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// `vec2_dynamic_loop_subscript_write_dynamic_loop_subscript_read_fragment`: two loops, the cap's three words after each start.
const VEC2: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(7, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w0, 0x0)
    CapEdit::Fix(8, 0x501fc02000000744), // BRANCHZ.reconverge r4^.h0, offset:7 (Mesa: BRANCHZ.reconverge r3^.h0, offset:7)
    CapEdit::Fix(9, 0x00f0c40080c0c002), // ICMP_OR.u32.eq.m1 r4, r2, 0x0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, 0x0, 0x0)
    CapEdit::Fix(10, 0x00f0c5009cc0c402), // ICMP_OR.u32.eq.m1 r5, r2, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r2, 0x1000000.b3, 0x0)
    CapEdit::Fix(11, 0x00a1c40000054544), // MKVEC.v2i16 r4, r4^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r3, r3^.h0, r4^.h0)
    CapEdit::Fix(12, 0x00b9c10122440041), // MUX.v2i16 r1, r1^, r0.h00, r4^ (Mesa: MUX.v2i16 r1, r1^, r0.h00, r3^)
    CapEdit::Fix(15, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
    CapEdit::Fix(17, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(18, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(19, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(20, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(21, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w0, 0x0)
    CapEdit::Fix(22, 0x501fc02000000544), // BRANCHZ.reconverge r4^.h0, offset:5 (Mesa: BRANCHZ.reconverge r3^.h0, offset:5)
    CapEdit::Fix(23, 0x00f8c4049cc0c402), // ICMP_OR.s32.lt.m1 r4, r2, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r3, r2, 0x1000000.b3, 0x0)
    CapEdit::Fix(24, 0x00b9c40130440101), // MUX.v2i16 r4, r1.h11, r1.h00, r4^.h00 (Mesa: MUX.v2i16 r3, r1.h11, r1.h00, r3^.h00)
    CapEdit::Fix(25, 0x00a5c00000004440), // FADD.v2f16 r0, r0^.h00, r4^.h00 (Mesa: FADD.v2f16 r0, r0^.h00, r3^.h00)
    CapEdit::Fix(27, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
];

/// `vec4_dynamic_loop_subscript_write_dynamic_loop_subscript_read_fragment`.
const VEC4: &[CapEdit] = &[
    CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
    CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
    CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
    CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
    CapEdit::Fix(9, 0x00f8c60280468404), // ICMP_OR.s32.ge.m1 r6, r4, u2.w0, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u2.w0, 0x0)
    CapEdit::Fix(10, 0x501fc02000000e46), // BRANCHZ.reconverge r6^.h0, offset:14 (Mesa: BRANCHZ.reconverge r5^.h0, offset:14)
    CapEdit::Fix(11, 0x00f0c6009cc0c404), // ICMP_OR.u32.eq.m1 r6, r4, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r5, r4, 0x3020100.b3, 0x0)
    CapEdit::Fix(12, 0x00f0c70080c0c004), // ICMP_OR.u32.eq.m1 r7, r4, 0x0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r6, r4, 0x3020100.b2, 0x0)
    CapEdit::Fix(13, 0x00a1c60000054647), // MKVEC.v2i16 r6, r7^.h0, r6^.h0 (Mesa: MKVEC.v2i16 r5, r6^.h0, r5^.h0)
    CapEdit::Fix(14, 0x00f0c7009cc0c804), // ICMP_OR.u32.eq.m1 r7, r4, 0x3020100.b3, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r6, r4, 0x1000000.b3, 0x0)
    CapEdit::Fix(15, 0x00f0c80098c0c804), // ICMP_OR.u32.eq.m1 r8, r4, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r7, r4, 0x0, 0x0)
    CapEdit::Fix(16, 0x00a1c70000054748), // MKVEC.v2i16 r7, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r6, r7^.h0, r6^.h0)
    CapEdit::Fix(17, 0x00b9c20122460042), // MUX.v2i16 r2, r2^, r0.h00, r6^ (Mesa: MUX.v2i16 r3, r3^, r0.h00, r5^)
    CapEdit::Fix(18, 0x00b9c30122470043), // MUX.v2i16 r3, r3^, r0.h00, r7^ (Mesa: MUX.v2i16 r2, r2^, r0.h00, r6^)
    CapEdit::Fix(20, 0x00b3c6041ec0da40), // FMA.v2f16 r6, r0^.h10, 0x38000000.h11, 0x0.neg (Mesa: FMA.v2f16 r5, r0^.h10, 0x38000000.h11, 0x0.neg)
    CapEdit::Fix(21, 0x00a1c00000050106), // MKVEC.v2i16 r0, r6.h0, r1.h0 (Mesa: MKVEC.v2i16 r0, r5.h0, r1.h0)
    CapEdit::Fix(22, 0x00a1c10014054641), // MKVEC.v2i16 r1, r1^.h1, r6^.h1 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h1)
    CapEdit::Fix(24, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
    CapEdit::Fix(26, 0x0110c100000000c0), // IADD_IMM.i32 r1, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r1, 0x0, #0x0)
    CapEdit::Add(27, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(28, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(29, 0x00f8c50480c0c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(30, 0x00f8c50280458401), // ICMP_OR.s32.ge.m1 r5, r1, u2.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r1, u2.w0, 0x0)
    CapEdit::Fix(31, 0x501fc02000000945), // BRANCHZ.reconverge r5^.h0, offset:9 (Mesa: BRANCHZ.reconverge r4^.h0, offset:9)
    CapEdit::Fix(32, 0x00f8c5049cc0c801), // ICMP_OR.s32.lt.m1 r5, r1, 0x3020100.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r4, r1, 0x3020100.b3, 0x0)
    CapEdit::Fix(33, 0x00b9c50130450303), // MUX.v2i16 r5, r3.h11, r3.h00, r5^.h00 (Mesa: MUX.v2i16 r4, r3.h11, r3.h00, r4^.h00)
    CapEdit::Fix(34, 0x00f8c6049cc0c401), // ICMP_OR.s32.lt.m1 r6, r1, 0x1000000.b3, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r5, r1, 0x1000000.b3, 0x0)
    CapEdit::Fix(35, 0x00b9c60130460202), // MUX.v2i16 r6, r2.h11, r2.h00, r6^.h00 (Mesa: MUX.v2i16 r5, r2.h11, r2.h00, r5^.h00)
    CapEdit::Fix(36, 0x00f8c70498c0c801), // ICMP_OR.s32.lt.m1 r7, r1, 0x3020100.b2, 0x0 (Mesa: ICMP_OR.s32.lt.m1 r6, r1, 0x3020100.b2, 0x0)
    CapEdit::Fix(37, 0x00b9c50100474645), // MUX.v2i16 r5, r5^.h00, r6^.h00, r7^.h00 (Mesa: MUX.v2i16 r4, r4^.h00, r5^.h00, r6^.h00)
    CapEdit::Fix(38, 0x00a5c00000004540), // FADD.v2f16 r0, r0^.h00, r5^.h00 (Mesa: FADD.v2f16 r0, r0^.h00, r4^.h00)
    CapEdit::Fix(40, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
];

#[test]
fn vec2_dynamic_loop_write_read() {
    assert_capped("deqp_loops_limits_vec2_dynamic_loop", VEC2);
}

#[test]
fn vec4_dynamic_loop_write_read() {
    assert_capped("deqp_loops_fs_vec_dyn", VEC4);
}
