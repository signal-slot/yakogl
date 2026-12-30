// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The mediump sum a kept vertex loop carries over a local written at
//! run-time lanes before the loop (plan #494 item `fix-vs-loopcarry16`, the
//! follow-up of `fix-varydup-loopphi`): dEQP's
//! `indexing.vector_subscript.vec{2,3,4}_dynamic_subscript_write_dynamic_loop_subscript_read_vertex`,
//!
//! ```text
//! tmp[ui_zero] = coords.x; tmp[ui_one] = coords.y * 0.5; ..
//! for (int i = 0; i < ui_N; i++) res += tmp[i];
//! v_color = vec3(res);
//! ```
//!
//! Mesa builds `tmp` at fp16 before the loop (lower_precision, then
//! `nir_opt_vectorize`): the load narrowed per pair, one two-lane select per
//! write and pair of `tmp` on the compares' `MKVEC.v2i16`; the loop reads
//! `tmp[i]` as `nir_vector_extract`'s `MUX.v2i16` tree on `ilt`, carries
//! `res` in a 16-bit header phi (`FADD.v2f16`) and converts it once at the
//! varying store (`F16_TO_F32`). The walk used to build `tmp` at fp32 (a
//! `CSEL.u32` per lane and write), so the read and the sum were fp32 too;
//! nir/kept.rs `vs_ladder16` now rebuilds the ladder at fp16 when the loop
//! starts.
//!
//! Each reference is compared word for word with Mesa's words and the
//! kept-loop cap's ([`CapEdit`]: the pass counter, 3 words per loop, the
//! DELIBERATE deviation of every kept loop, docs/notes/mali-loop-board-failures.md,
//! as `tests/mali_vsloop_dwnest.rs`); every other region and fact is
//! Mesa's. `deqp_varylink2_loop_bcast` (the same loop over a `tmp` written
//! whole) is `tests/mali_deqp_e/mali_deqp_varylink2.rs`'s `loop_bcast`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_loopcarry16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One change the kept-loop cap makes to Mesa 26.2.1's `vs.varying`
/// program: positions are of the result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap inserted here: the pre-header's `IADD_IMM.i32
    /// .reconverge rc, 0x0, #0x1000`, the test's `IADD_IMM.i32 rc, rc^,
    /// #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`.
    Add(usize, u64),
    /// The reference's word here, rewritten: the counter's start giving
    /// the pre-header's `.reconverge` to the cap's, the head test taking
    /// the cap's stop as its third source, a register the counter moved, the
    /// back edge's offset over the cap's words.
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
    assert_eq!(adds, 3, "{name}: the cap is 3 words of one kept loop");
    let r = mali_ref::Reference { json: capped_json(&r.json, edits), ..r };
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from Mesa's words with the cap's:\n{}", d.join("\n"));
}

/// deqp_vlx_vec_vec2_dynsubw_dlr: `V2F32_TO_V2F16`, the masks' `MKVEC`, the
/// product `FMA.v2f16 r2, r0.h11, 0x38000000.h11` and one `MUX.v2i16 r0,
/// r0^.h00, r2^.h00, r1^` before the loop; Mesa's 28 words.
const VEC2: &[CapEdit] = &[
    CapEdit::Fix(9, 0x0110_c200_0000_00c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
    CapEdit::Add(10, 0x5110_c300_0010_00c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Add(11, 0x0110_c3ff_ffff_ff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(12, 0x00f8_c404_80c0_c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
    CapEdit::Fix(13, 0x00f8_c402_8044_8c02), // ICMP_OR.s32.ge.m1 r4, r2, u6.w0, r4^ (Mesa: r3, r2, u6.w0, 0x0)
    CapEdit::Fix(14, 0x501f_c020_0000_0544), // BRANCHZ.reconverge r4^.h0, offset:5 (Mesa: r3^.h0)
    CapEdit::Fix(15, 0x00f8_c404_9cc0_c402), // ICMP_OR.s32.lt.m1 r4, r2, 0x1000000.b3, 0x0 (Mesa: r3)
    CapEdit::Fix(16, 0x00b9_c401_3044_0000), // MUX.v2i16 r4, r0.h11, r0.h00, r4^.h00 (Mesa: r3, .., r3^.h00)
    CapEdit::Fix(17, 0x00a5_c100_0000_4441), // FADD.v2f16 r1, r1^.h00, r4^.h00 (Mesa: r3^.h00)
    CapEdit::Fix(19, 0x501f_c017_ffff_f7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: offset:-7)
];

/// deqp_vlx_vec_vec4_dynsubw_dlr: both pairs narrowed, `z * 0.25` and `w *
/// 0.125` one `FMA.v2f16 r1, r1^, u7.w1` after the first write's selects,
/// two selects per write; the read is the `ilt` bisection of the four
/// lanes. Mesa's 54 words.
const VEC4: &[CapEdit] = &[
    CapEdit::Fix(31, 0x0110_c300_0000_00c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(32, 0x5110_c400_0010_00c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(33, 0x0110_c4ff_ffff_ff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(34, 0x00f8_c504_80c0_c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(35, 0x00f8_c502_8045_8e03), // ICMP_OR.s32.ge.m1 r5, r3, u7.w0, r5^ (Mesa: r4, r3, u7.w0, 0x0)
    CapEdit::Fix(36, 0x501f_c020_0000_0945), // BRANCHZ.reconverge r5^.h0, offset:9 (Mesa: r4^.h0)
    CapEdit::Fix(37, 0x00f8_c504_9cc0_c803), // ICMP_OR.s32.lt.m1 r5, r3, 0x3020100.b3, 0x0 (Mesa: r4)
    CapEdit::Fix(38, 0x00b9_c501_3045_0000), // MUX.v2i16 r5, r0.h11, r0.h00, r5^.h00 (Mesa: r4, .., r4^.h00)
    CapEdit::Fix(39, 0x00f8_c604_9cc0_c403), // ICMP_OR.s32.lt.m1 r6, r3, 0x1000000.b3, 0x0 (Mesa: r5)
    CapEdit::Fix(40, 0x00b9_c601_3046_0202), // MUX.v2i16 r6, r2.h11, r2.h00, r6^.h00 (Mesa: r5, .., r5^.h00)
    CapEdit::Fix(41, 0x00f8_c704_98c0_c803), // ICMP_OR.s32.lt.m1 r7, r3, 0x3020100.b2, 0x0 (Mesa: r6)
    CapEdit::Fix(42, 0x00b9_c501_0047_4645), // MUX.v2i16 r5, r5^.h00, r6^.h00, r7^.h00 (Mesa: r4, r4^.h00, r5^.h00, r6^.h00)
    CapEdit::Fix(43, 0x00a5_c100_0000_4541), // FADD.v2f16 r1, r1^.h00, r5^.h00 (Mesa: r4^.h00)
    CapEdit::Fix(45, 0x501f_c017_ffff_f3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: offset:-11)
];

/// deqp_loops2_vs_idx_vec3_dynsubw_dlr: the load cut at `z`
/// (`LD_ATTR_IMM.v3`), `z` narrowed alone (`FADD.f32 r1.h0, r2^, 0x0.neg`),
/// a pair select and a one-lane select per write. Mesa's 40 words.
const VEC3: &[CapEdit] = &[
    CapEdit::Fix(19, 0x0110_c300_0000_00c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
    CapEdit::Add(20, 0x5110_c400_0010_00c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Add(21, 0x0110_c4ff_ffff_ff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(22, 0x00f8_c504_80c0_c004), // ICMP_OR.s32.lt.m1 r5, r4, 0x0, 0x0
    CapEdit::Fix(23, 0x00f8_c502_8045_8d03), // ICMP_OR.s32.ge.m1 r5, r3, u6.w1, r5^ (Mesa: r4, r3, u6.w1, 0x0)
    CapEdit::Fix(24, 0x501f_c020_0000_0745), // BRANCHZ.reconverge r5^.h0, offset:7 (Mesa: r4^.h0)
    CapEdit::Fix(25, 0x00f8_c504_98c0_c803), // ICMP_OR.s32.lt.m1 r5, r3, 0x3020100.b2, 0x0 (Mesa: r4)
    CapEdit::Fix(26, 0x00b9_c501_0c45_0200), // MUX.v2i16 r5, r0.h00, r2.h11, r5^.h00 (Mesa: r4, .., r4^.h00)
    CapEdit::Fix(27, 0x00f8_c604_9cc0_c403), // ICMP_OR.s32.lt.m1 r6, r3, 0x1000000.b3, 0x0 (Mesa: r5)
    CapEdit::Fix(28, 0x00b9_c501_0046_0245), // MUX.v2i16 r5, r5^.h00, r2.h00, r6^.h00 (Mesa: r4, r4^.h00, r2.h00, r5^.h00)
    CapEdit::Fix(29, 0x00a5_c100_0000_4541), // FADD.v2f16 r1, r1^.h00, r5^.h00 (Mesa: r4^.h00)
    CapEdit::Fix(31, 0x501f_c017_ffff_f5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: offset:-9)
];

#[test]
fn vlx_vec_vec2_dynsubw_dlr() {
    assert_capped("deqp_vlx_vec_vec2_dynsubw_dlr", VEC2);
}

#[test]
fn vlx_vec_vec4_dynsubw_dlr() {
    assert_capped("deqp_vlx_vec_vec4_dynsubw_dlr", VEC4);
}

#[test]
fn loops2_vs_idx_vec3_dynsubw_dlr() {
    assert_capped("deqp_loops2_vs_idx_vec3_dynsubw_dlr", VEC3);
}
