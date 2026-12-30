// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The kept-loop shapes of the CONTROL_FLOW family (plan #435, item
//! cflow2-lower; docs/notes/mali-cflow2-lowering.md) against their Mesa
//! 26.2.1 references `tools/mali/testdata/deqp_cflow2_*`, the fragment
//! program's words with the kept-loop cap's edits (`CapEdit`, a DELIBERATE
//! deviation: nir_fs.rs `loop_cap_limit`). `tests/mali_deqp_nir/mali_deqp_cflow2.rs`
//! checks the same pairs through the GL entry points and pins the shapes
//! still refused. The other families' references the same lowerings reach
//! are at the end.

use super::tests::{check_deqp_loop, CapEdit};

macro_rules! cflow2 {
    ($n:literal) => {
        (
            include_str!(concat!("../../../../tools/mali/testdata/deqp_cflow2_", $n, ".vert")),
            include_str!(concat!("../../../../tools/mali/testdata/deqp_cflow2_", $n, ".frag")),
            include_str!(concat!("../../../../tools/mali/testdata/deqp_cflow2_", $n, ".expect.json")),
        )
    };
}

/// Another family's reference the same lowerings reach.
macro_rules! reference {
    ($n:literal) => {
        (
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".vert")),
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".frag")),
            include_str!(concat!("../../../../tools/mali/testdata/", $n, ".expect.json")),
        )
    };
}

fn check((vs, fs, json): (&str, &str, &str), edits: &[CapEdit]) {
    check_deqp_loop(vs, fs, json, edits);
}

/// A: `do { res = res.yzwx; continue; } while (++i < one*ui_three);`, the
/// body's `continue` and the dead test after it dropped (nir_fs.rs
/// `live_body`): one kept do-while, the words of deqp_loops_fs_dowhile_uni
/// with the bound `IMUL.i32` of `one` and `ui_three`.
#[test]
fn dw_uncont_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("dw_uncont"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: .., 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: r4.h1)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: offset:-8)
            CapEdit::Fix(21, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: r4.h0)
            CapEdit::Fix(22, 0x48a1c10010058545), // MKVEC.v2i16.wait r1, r5^.h1, u2.w1.h0 (Mesa: r4^.h1)
        ],
    );
}

/// B: `do { res = res.yzwx; if (i == one*ui_one) break; } while (++i <
/// one*ui_three);`, kept, its two exits one terminator (nir_fs.rs
/// `break_before_tail`): `ICMP_OR.u32.eq`, the step, `ICMP_OR.s32.ge`, the
/// `LSHIFT_OR.i32` of the two (the later test first), one `BRANCHZ`. The cap
/// ORs its stop into the `eq` mask with a `LSHIFT_OR` of its own.
#[test]
fn ubreak_dw_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("ubreak_dw"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Fix(11, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: r5)
            CapEdit::Fix(14, 0x00f8c60280c04603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, 0x0 (Mesa: r5, r3, r5^)
            CapEdit::Add(15, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(16, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Add(17, 0x00b4c2011147c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r7^
            CapEdit::Fix(18, 0x00b4c2011142c046), // LSHIFT_OR.i32 r2, r6^, 0x0.b00, r2^ (Mesa: r5^)
            CapEdit::Fix(20, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: r4.h1)
            CapEdit::Fix(21, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: r4^.h0)
            CapEdit::Fix(22, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: offset:-11)
            CapEdit::Fix(25, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: r4.h0)
            CapEdit::Fix(26, 0x48a1c10010058645), // MKVEC.v2i16.wait r1, r5^.h1, u3.w0.h0 (Mesa: r4^.h1)
        ],
    );
}

/// H: `for (i < one*ui_two) for (j < one*ui_three) res = res.yzwx;`, two
/// kept loops, the inner one the outer body's only loop (nir_fs.rs
/// `walk_kept_loop`'s `nested`): the tests at the top, the inner counter's
/// start and the `MOV.i32` copy of `res.zw` in the outer header, the copy
/// back on the outer back edge. Each loop has its own cap.
#[test]
fn kept_for_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("kept_for_nested"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000f45), // BRANCHZ.reconverge r5^.h0, offset:15 (Mesa: BRANCHZ.reconverge r4^.h0, offset:12)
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
            CapEdit::Fix(27, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(28, 0x501fc017ffffecc0), // BRANCHZ.eq.reconverge 0x0, offset:-20 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-15)
        ],
    );
}

/// I: H as `while (i++ < ..)` loops: each counter's step before its
/// `BRANCHZ` (the post-increment in the test).
#[test]
fn kept_while_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("kept_while_nested"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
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
        ],
    );
}

/// K: `do { res = coords; j = 0; do res = res.yzwx; while (++j <
/// one*ui_two); } while (++i < one*ui_three);`, two kept do-whiles, the
/// outer one opening with the inner (nir_fs.rs `kept_loop`), its
/// `res = coords` before the inner loop. Each loop has its own cap.
#[test]
fn dw_tricky1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("dw_tricky1"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000001), // MOV.i32 r5, r1 (Mesa: MOV.i32 r4, r1)
            CapEdit::Fix(10, 0x0091c60000000002), // MOV.i32 r6, r2 (Mesa: MOV.i32 r5, r2)
            CapEdit::Fix(11, 0x0110c700000000c0), // IADD_IMM.i32 r7, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r6, 0x0, #0x0)
            CapEdit::Add(12, 0x5110c800001000c0), // IADD_IMM.i32.reconverge r8, 0x0, #0x1000
            CapEdit::Fix(13, 0x0091c90000000046), // MOV.i32 r9, r6^ (Mesa: MOV.i32 r7, r5^)
            CapEdit::Fix(14, 0x00a0c600000a8400), // IMUL.i32 r6, r0, u2.w0 (Mesa: IMUL.i32 r5, r0, u2.w0)
            CapEdit::Fix(15, 0x0110c70000000147), // IADD_IMM.i32 r7, r7^, #0x1 (Mesa: IADD_IMM.i32 r6, r6^, #0x1)
            CapEdit::Add(16, 0x0110c8ffffffff48), // IADD_IMM.i32 r8, r8^, #0xFFFFFFFF
            CapEdit::Add(17, 0x00f8ca0480c0c008), // ICMP_OR.s32.lt.m1 r10, r8, 0x0, 0x0
            CapEdit::Fix(18, 0x00f8c602804a4607), // ICMP_OR.s32.ge.m1 r6, r7, r6^, r10^ (Mesa: ICMP_OR.s32.ge.m1 r5, r6, r5^, 0x0)
            CapEdit::Fix(19, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            CapEdit::Fix(20, 0x00a1c60010050509), // MKVEC.v2i16 r6, r9.h1, r5.h0 (Mesa: MKVEC.v2i16 r5, r7.h1, r4.h0)
            CapEdit::Fix(21, 0x00a1c50010054945), // MKVEC.v2i16 r5, r5^.h1, r9^.h0 (Mesa: MKVEC.v2i16 r4, r4^.h1, r7^.h0)
            CapEdit::Fix(22, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(23, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: IMUL.i32 r5, r0, u2.w1)
            CapEdit::Add(25, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(26, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(27, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Fix(28, 0x501fc02000000146), // BRANCHZ.reconverge r6^.h0, offset:1 (Mesa: BRANCHZ.reconverge r5^.h0, offset:1)
            CapEdit::Fix(29, 0x501fc017ffffebc0), // BRANCHZ.eq.reconverge 0x0, offset:-21 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-16)
            CapEdit::Fix(32, 0x00a1c00010050945), // MKVEC.v2i16 r0, r5^.h1, r9.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r7.h0)
            CapEdit::Fix(33, 0x48a1c10010058649), // MKVEC.v2i16.wait r1, r9^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r7^.h1, u3.w0.h0)
        ],
    );
}

/* ---- the other families' references the same lowerings reach --------
 * Each Mesa's words with the cap's: the dEQP `shaders.loops` LP1
 * `unconditional_continue` shapes of docs/notes/mali-loops2-lowering.md
 * (step A's `live_body`), its `conditional_break` do-whiles and
 * deqp_res_fs_unrolled_break (step B's `break_before_tail`), its plain
 * `nested` ones (step H) and the `do_while` nests that open with the inner
 * loop (step K). They left the pins of tests/mali_deqp_nir/mali_deqp_loops2.rs
 * for its `COMPILED` table. */

#[test]
fn loops2_fs_do_dyn_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_dyn_conditional_break"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Fix(11, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: IMUL.i32 r5, r0, u2.w1)
            CapEdit::Fix(14, 0x00f8c60280c04603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, 0x0 (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            CapEdit::Add(15, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(16, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Add(17, 0x00b4c2011147c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r7^
            CapEdit::Fix(18, 0x00b4c2011142c046), // LSHIFT_OR.i32 r2, r6^, 0x0.b00, r2^ (Mesa: LSHIFT_OR.i32 r2, r5^, 0x0.b00, r2^)
            CapEdit::Fix(20, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(21, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(22, 0x501fc017fffff2c0), // BRANCHZ.eq.reconverge 0x0, offset:-14 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            CapEdit::Fix(25, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: MKVEC.v2i16 r0, r1^.h1, r4.h0)
            CapEdit::Fix(26, 0x48a1c10010058645), // MKVEC.v2i16.wait r1, r5^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h1, u3.w0.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_dyn_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_dyn_unconditional_continue"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(21, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: MKVEC.v2i16 r0, r1^.h1, r4.h0)
            CapEdit::Fix(22, 0x48a1c10010058545), // MKVEC.v2i16.wait r1, r5^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_uni_conditional_break_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_conditional_break"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Fix(8, 0x00f8c50280c08502), // ICMP_OR.s32.ge.m1 r5, r2, u2.w1, 0x0 (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u2.w1, 0x0)
            CapEdit::Add(9, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c003), // ICMP_OR.s32.lt.m1 r6, r3, 0x0, 0x0
            CapEdit::Add(11, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
            CapEdit::Fix(12, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^ (Mesa: LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^)
            CapEdit::Fix(14, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(15, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(16, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(19, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            CapEdit::Fix(20, 0x48a1c10010058644), // MKVEC.v2i16.wait r1, r4^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u3.w0.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_uni_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_unconditional_continue"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            CapEdit::Fix(17, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u2.w1.h0)
        ],
    );
}

#[test]
fn loops2_fs_for_dyn_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_dyn_nested"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000000f45), // BRANCHZ.reconverge r5^.h0, offset:15 (Mesa: BRANCHZ.reconverge r4^.h0, offset:12)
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
            CapEdit::Fix(27, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(28, 0x501fc017ffffecc0), // BRANCHZ.eq.reconverge 0x0, offset:-20 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-15)
        ],
    );
}

#[test]
fn loops2_fs_for_dyn_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_dyn_unconditional_continue"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(15, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(16, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(22, 0x48a1c10000058545), // MKVEC.v2i16.wait r1, r5^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0)
        ],
    );
}

#[test]
fn loops2_fs_for_uni_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_nested"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w0, 0x0)
            CapEdit::Fix(8, 0x501fc02000000e44), // BRANCHZ.reconverge r4^.h0, offset:14 (Mesa: BRANCHZ.reconverge r3^.h0, offset:11)
            CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c10280418504), // ICMP_OR.s32.ge.m1 r1, r4, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w1, 0x0)
            CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(22, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

#[test]
fn loops2_fs_for_uni_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_unconditional_continue"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x48a1c10000058544), // MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u2.w1.h0)
        ],
    );
}

#[test]
fn loops2_fs_wh_dyn_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_dyn_nested"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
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
        ],
    );
}

#[test]
fn loops2_fs_wh_dyn_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_dyn_unconditional_continue"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(22, 0x48a1c10000058545), // MKVEC.v2i16.wait r1, r5^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0)
        ],
    );
}

#[test]
fn loops2_fs_wh_uni_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_nested"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w0, 0x0)
            CapEdit::Fix(9, 0x501fc02000000d44), // BRANCHZ.reconverge r4^.h0, offset:13 (Mesa: BRANCHZ.reconverge r3^.h0, offset:10)
            CapEdit::Fix(10, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(11, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(12, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c10280418504), // ICMP_OR.s32.ge.m1 r1, r4, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w1, 0x0)
            CapEdit::Fix(16, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(18, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(19, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(22, 0x501fc017ffffeec0), // BRANCHZ.eq.reconverge 0x0, offset:-18 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
        ],
    );
}

#[test]
fn loops2_fs_wh_uni_unconditional_continue_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_unconditional_continue"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x48a1c10000058544), // MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u2.w1.h0)
        ],
    );
}

#[test]
fn res_fs_unrolled_break_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_res_fs_unrolled_break"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Fix(8, 0x00f8c50280c08502), // ICMP_OR.s32.ge.m1 r5, r2, u2.w1, 0x0 (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u2.w1, 0x0)
            CapEdit::Add(9, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c60480c0c003), // ICMP_OR.s32.lt.m1 r6, r3, 0x0, 0x0
            CapEdit::Add(11, 0x00b4c1011146c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r6^
            CapEdit::Fix(12, 0x00b4c1011141c045), // LSHIFT_OR.i32 r1, r5^, 0x0.b00, r1^ (Mesa: LSHIFT_OR.i32 r1, r4^, 0x0.b00, r1^)
            CapEdit::Fix(14, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(15, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(16, 0x501fc017fffff4c0), // BRANCHZ.eq.reconverge 0x0, offset:-12 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-9)
            CapEdit::Fix(19, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            CapEdit::Fix(20, 0x48a1c10010058644), // MKVEC.v2i16.wait r1, r4^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u3.w0.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_dyn_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_dyn_nested"),
        &[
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
            CapEdit::Fix(32, 0x00a1c00010050741), // MKVEC.v2i16 r0, r1^.h1, r7.h0 (Mesa: MKVEC.v2i16 r0, r1^.h1, r5.h0)
            CapEdit::Fix(33, 0x48a1c10010058647), // MKVEC.v2i16.wait r1, r7^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r5^.h1, u3.w0.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_uni_nested_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_nested"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Fix(8, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Add(9, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(11, 0x00f8c10280418504), // ICMP_OR.s32.ge.m1 r1, r4, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w1, 0x0)
            CapEdit::Fix(13, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(14, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(19, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(21, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(22, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
            CapEdit::Fix(26, 0x00a1c00010050640), // MKVEC.v2i16 r0, r0^.h1, r6.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4.h0)
            CapEdit::Fix(27, 0x48a1c10010058646), // MKVEC.v2i16.wait r1, r6^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h1, u3.w0.h0)
        ],
    );
}

#[test]
fn loops2_fs_do_uni_nested_tricky_dataflow_1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_nested_tricky_dataflow_1"),
        &[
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
            CapEdit::Fix(13, 0x00f8c50280458406), // ICMP_OR.s32.ge.m1 r5, r6, u2.w0, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r5, u2.w0, 0x0)
            CapEdit::Fix(14, 0x501fc02000000345), // BRANCHZ.reconverge r5^.h0, offset:3 (Mesa: BRANCHZ.reconverge r4^.h0, offset:3)
            CapEdit::Fix(15, 0x00a1c50010050408), // MKVEC.v2i16 r5, r8.h1, r4.h0 (Mesa: MKVEC.v2i16 r4, r6.h1, r3.h0)
            CapEdit::Fix(16, 0x00a1c40010054844), // MKVEC.v2i16 r4, r4^.h1, r8^.h0 (Mesa: MKVEC.v2i16 r3, r3^.h1, r6^.h0)
            CapEdit::Fix(17, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Add(19, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(20, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            CapEdit::Fix(21, 0x00f8c50280458502), // ICMP_OR.s32.ge.m1 r5, r2, u2.w1, r5^ (Mesa: ICMP_OR.s32.ge.m1 r4, r2, u2.w1, 0x0)
            CapEdit::Fix(22, 0x501fc02000000145), // BRANCHZ.reconverge r5^.h0, offset:1 (Mesa: BRANCHZ.reconverge r4^.h0, offset:1)
            CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
            CapEdit::Fix(26, 0x00a1c00010050844), // MKVEC.v2i16 r0, r4^.h1, r8.h0 (Mesa: MKVEC.v2i16 r0, r3^.h1, r6.h0)
            CapEdit::Fix(27, 0x48a1c10010058648), // MKVEC.v2i16.wait r1, r8^.h1, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r6^.h1, u3.w0.h0)
        ],
    );
}

/* LP3 G1 (plan #494 fix-lp3-seq; docs/notes/mali-loops2-lowering.md):
 * `for`/`while` kept loops in sequence, at the top level or nested in a
 * kept loop (nir_fs/walk_loop.rs `walk_kept_loop`'s gate) */

/// `for (i = 0; i < ui_two; i++) ..; for (; i < ui_five; i++) ..;`: two
/// kept loops in sequence, the second entering on the first one's counter
/// and pair (the out-of-SSA copies between them), each with its cap.
#[test]
fn loops2_fs_for_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(10, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(11, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(15, 0x0091c20000000044), // MOV.i32 r2, r4^ (Mesa: MOV.i32.reconverge r2, r3^)
            CapEdit::Add(16, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(17, 0x0091c40000000042), // MOV.i32 r4, r2^ (Mesa: MOV.i32 r3, r2^)
            CapEdit::Add(18, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c20480c0c003), // ICMP_OR.s32.lt.m1 r2, r3, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c20280428501), // ICMP_OR.s32.ge.m1 r2, r1, u2.w1, r2^ (Mesa: ICMP_OR.s32.ge.m1 r2, r1, u2.w1, 0x0)
            CapEdit::Fix(22, 0x00a1c20010050004), // MKVEC.v2i16 r2, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r2, r3.h1, r0.h0)
            CapEdit::Fix(23, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(25, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(28, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// The run-time-bound twin of `fs_for_uni_sequence` (the bounds' `IMUL.i32`
/// of `one` and the uniform in the header).
#[test]
fn loops2_fs_for_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_dyn_sequence"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(11, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(12, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(13, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(15, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(16, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(20, 0x0091c30000000045), // MOV.i32 r3, r5^ (Mesa: MOV.i32.reconverge r3, r4^)
            CapEdit::Add(21, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(22, 0x0091c50000000043), // MOV.i32 r5, r3^ (Mesa: MOV.i32 r4, r3^)
            CapEdit::Add(24, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c30280464302), // ICMP_OR.s32.ge.m1 r3, r2, r3^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, r3^, 0x0)
            CapEdit::Fix(28, 0x00a1c30010050105), // MKVEC.v2i16 r3, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r3, r4.h1, r1.h0)
            CapEdit::Fix(29, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(31, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(35, 0x48a1c10000058645), // MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0)
        ],
    );
}

/// `while (i++ < ui_two) ..; while (i++ < ui_six) ..;`: two kept loops in
/// sequence on one counter, each with its cap.
#[test]
fn loops2_fs_wh_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(6, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(7, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(8, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(14, 0x0091c10000000044), // MOV.i32 r1, r4^ (Mesa: MOV.i32.reconverge r1, r3^)
            CapEdit::Add(15, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(19, 0x00f8c10280418502), // ICMP_OR.s32.ge.m1 r1, r2, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w1, 0x0)
            CapEdit::Fix(22, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(23, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(24, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(27, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// Two kept loops in sequence nested in a kept loop: the inner counter
/// re-initialised before each inner loop, one cap per loop.
#[test]
fn loops2_fs_for_uni_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_nested_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448602), // ICMP_OR.s32.ge.m1 r4, r2, u3.w0, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u3.w0, 0x0)
            CapEdit::Fix(8, 0x501fc02000001a44), // BRANCHZ.reconverge r4^.h0, offset:26 (Mesa: BRANCHZ.reconverge r3^.h0, offset:20)
            CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c10280418504), // ICMP_OR.s32.ge.m1 r1, r4, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w1, 0x0)
            CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(20, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(21, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(22, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(23, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(24, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c10280418404), // ICMP_OR.s32.ge.m1 r1, r4, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w0, 0x0)
            CapEdit::Fix(28, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(29, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(30, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(31, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(33, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(34, 0x501fc017ffffe2c0), // BRANCHZ.eq.reconverge 0x0, offset:-30 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-22)
        ],
    );
}

/// The run-time-bound twin of `fs_for_uni_nested_sequence`.
#[test]
fn loops2_fs_for_dyn_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_dyn_nested_sequence"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8600), // IMUL.i32 r5, r0, u3.w0 (Mesa: IMUL.i32 r4, r0, u3.w0)
            CapEdit::Add(10, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(11, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(12, 0x00f8c50280464503), // ICMP_OR.s32.ge.m1 r5, r3, r5^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r4, r3, r4^, 0x0)
            CapEdit::Fix(13, 0x501fc02000001c45), // BRANCHZ.reconverge r5^.h0, offset:28 (Mesa: BRANCHZ.reconverge r4^.h0, offset:22)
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
            CapEdit::Fix(26, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(27, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(28, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(29, 0x0091c70000000042), // MOV.i32 r7, r2^ (Mesa: MOV.i32 r5, r2^)
            CapEdit::Add(31, 0x0110c6ffffffff46), // IADD_IMM.i32 r6, r6^, #0xFFFFFFFF
            CapEdit::Add(32, 0x00f8c80480c0c006), // ICMP_OR.s32.lt.m1 r8, r6, 0x0, 0x0
            CapEdit::Fix(33, 0x00f8c20280484205), // ICMP_OR.s32.ge.m1 r2, r5, r2^, r8^ (Mesa: ICMP_OR.s32.ge.m1 r2, r4, r2^, 0x0)
            CapEdit::Fix(35, 0x00a1c20010050107), // MKVEC.v2i16 r2, r7.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r5.h1, r1.h0)
            CapEdit::Fix(36, 0x00a1c10010054741), // MKVEC.v2i16 r1, r1^.h1, r7^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r5^.h0)
            CapEdit::Fix(37, 0x0110c50000000145), // IADD_IMM.i32 r5, r5^, #0x1 (Mesa: IADD_IMM.i32 r4, r4^, #0x1)
            CapEdit::Fix(38, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(40, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: MOV.i32 r2, r5^)
            CapEdit::Fix(41, 0x501fc017ffffdfc0), // BRANCHZ.eq.reconverge 0x0, offset:-33 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-25)
        ],
    );
}

/// The `while (i++ < n)` form of `fs_for_uni_nested_sequence`.
#[test]
fn loops2_fs_wh_uni_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_nested_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448502), // ICMP_OR.s32.ge.m1 r4, r2, u2.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w1, 0x0)
            CapEdit::Fix(9, 0x501fc02000001844), // BRANCHZ.reconverge r4^.h0, offset:24 (Mesa: BRANCHZ.reconverge r3^.h0, offset:18)
            CapEdit::Fix(10, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(11, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(12, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c10280418404), // ICMP_OR.s32.ge.m1 r1, r4, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w0, 0x0)
            CapEdit::Fix(16, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(18, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(19, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(21, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32.reconverge r1, r4^)
            CapEdit::Add(22, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(23, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(24, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c10280418504), // ICMP_OR.s32.ge.m1 r1, r4, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w1, 0x0)
            CapEdit::Fix(27, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(29, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(30, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(31, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(32, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(33, 0x501fc017ffffe3c0), // BRANCHZ.eq.reconverge 0x0, offset:-29 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-21)
        ],
    );
}

/* LP3 G2 (plan #494 fix-lp3-tricky1; docs/notes/mali-loops2-lowering.md):
 * `nested_tricky_dataflow_1`, a `for`/`while` outer body resetting the
 * pair (`res = coords`) before its only inner loop (nir_fs/walk_loop.rs
 * `walk_kept_loop`'s gate and its `dead_high`). The outer phi of `res.zw`
 * carries `res.z` alone (`res.rgb` read after the loop): the copies into
 * the outer header are `U16_TO_U32` of the live half, `res.xy`'s a whole
 * `MOV.i32` */

/// `for (i < ui_three) { res = coords; for (j < ui_two) res = res.yzwx; }`:
/// `U16_TO_U32 r2, r1.h0` and `MOV.i32 r3, r0` before the outer loop,
/// `MOV.i32 r2, r0`, `MOV.i32 r3, r1` for `res = coords`, the inner
/// header's two copies, `U16_TO_U32 r2, r2^.h0` and `MOV.i32 r3, r6^` on the
/// outer back edge. Each loop has its own cap.
#[test]
fn loops2_fs_for_uni_nested_tricky_dataflow_1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_nested_tricky_dataflow_1"),
        &[
            CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c60280468504), // ICMP_OR.s32.ge.m1 r6, r4, u2.w1, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u2.w1, 0x0)
            CapEdit::Fix(10, 0x501fc02000001246), // BRANCHZ.reconverge r6^.h0, offset:18 (Mesa: BRANCHZ.reconverge r5^.h0, offset:15)
            CapEdit::Fix(13, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
            CapEdit::Add(14, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
            CapEdit::Fix(15, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
            CapEdit::Add(17, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
            CapEdit::Add(18, 0x00f8c30480c0c007), // ICMP_OR.s32.lt.m1 r3, r7, 0x0, 0x0
            CapEdit::Fix(19, 0x00f8c30280438406), // ICMP_OR.s32.ge.m1 r3, r6, u2.w0, r3^ (Mesa: ICMP_OR.s32.ge.m1 r3, r5, u2.w0, 0x0)
            CapEdit::Fix(21, 0x00a1c30010050802), // MKVEC.v2i16 r3, r2.h1, r8.h0 (Mesa: MKVEC.v2i16 r3, r2.h1, r6.h0)
            CapEdit::Fix(22, 0x00a1c20010054248), // MKVEC.v2i16 r2, r8^.h1, r2^.h0 (Mesa: MKVEC.v2i16 r2, r6^.h1, r2^.h0)
            CapEdit::Fix(23, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
            CapEdit::Fix(24, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(27, 0x0091c30000000048), // MOV.i32 r3, r8^ (Mesa: MOV.i32 r3, r6^)
            CapEdit::Fix(28, 0x501fc017ffffeac0), // BRANCHZ.eq.reconverge 0x0, offset:-22 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-17)
        ],
    );
}

/// The run-time-bound twin of `fs_for_uni_nested_tricky_dataflow_1` (the
/// bounds' `IMUL.i32` of `one` and the uniform in each header).
#[test]
fn loops2_fs_for_dyn_nested_tricky_dataflow_1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_dyn_nested_tricky_dataflow_1"),
        &[
            CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(11, 0x00a0c700000a8500), // IMUL.i32 r7, r0, u2.w1 (Mesa: IMUL.i32 r6, r0, u2.w1)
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
        ],
    );
}

/// The `while (i++ < n)` form of `fs_for_uni_nested_tricky_dataflow_1`.
#[test]
fn loops2_fs_wh_uni_nested_tricky_dataflow_1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_nested_tricky_dataflow_1"),
        &[
            CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r4, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Add(7, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c60480c0c005), // ICMP_OR.s32.lt.m1 r6, r5, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c60280468504), // ICMP_OR.s32.ge.m1 r6, r4, u2.w1, r6^ (Mesa: ICMP_OR.s32.ge.m1 r5, r4, u2.w1, 0x0)
            CapEdit::Fix(11, 0x501fc02000001146), // BRANCHZ.reconverge r6^.h0, offset:17 (Mesa: BRANCHZ.reconverge r5^.h0, offset:14)
            CapEdit::Fix(14, 0x0110c600000000c0), // IADD_IMM.i32 r6, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
            CapEdit::Add(15, 0x5110c700001000c0), // IADD_IMM.i32.reconverge r7, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c80000000042), // MOV.i32 r8, r2^ (Mesa: MOV.i32 r6, r2^)
            CapEdit::Add(18, 0x0110c7ffffffff47), // IADD_IMM.i32 r7, r7^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c30480c0c007), // ICMP_OR.s32.lt.m1 r3, r7, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c30280438406), // ICMP_OR.s32.ge.m1 r3, r6, u2.w0, r3^ (Mesa: ICMP_OR.s32.ge.m1 r3, r5, u2.w0, 0x0)
            CapEdit::Fix(21, 0x0110c60000000146), // IADD_IMM.i32 r6, r6^, #0x1 (Mesa: IADD_IMM.i32 r5, r5^, #0x1)
            CapEdit::Fix(23, 0x00a1c30010050802), // MKVEC.v2i16 r3, r2.h1, r8.h0 (Mesa: MKVEC.v2i16 r3, r2.h1, r6.h0)
            CapEdit::Fix(24, 0x00a1c20010054248), // MKVEC.v2i16 r2, r8^.h1, r2^.h0 (Mesa: MKVEC.v2i16 r2, r6^.h1, r2^.h0)
            CapEdit::Fix(25, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(27, 0x0091c30000000048), // MOV.i32 r3, r8^ (Mesa: MOV.i32 r3, r6^)
            CapEdit::Fix(28, 0x501fc017ffffeac0), // BRANCHZ.eq.reconverge 0x0, offset:-22 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-17)
        ],
    );
}

/// The run-time-bound `while` form (`loops.while_dynamic_iterations.
/// nested_tricky_dataflow_1_fragment`, the reference of the deqp_loops_l2
/// family).
#[test]
fn loops_l2_wh_dyn_nested_tricky_dataflow_1_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops_l2_wh_dyn_nested_tricky_dataflow_1"),
        &[
            CapEdit::Fix(9, 0x0110c500000000c0), // IADD_IMM.i32 r5, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r5, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c600001000c0), // IADD_IMM.i32.reconverge r6, 0x0, #0x1000
            CapEdit::Fix(11, 0x00a0c700000a8500), // IMUL.i32 r7, r0, u2.w1 (Mesa: IMUL.i32 r6, r0, u2.w1)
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
        ],
    );
}

/* LP3 G3 (plan #494 fix-lp3-tricky2; docs/notes/mali-loops2-lowering.md):
 * `nested_tricky_dataflow_2`, a `for`/`while` outer body entering its only
 * inner loop on a swizzle of the value it carries (`res = coords.wxyz`) and
 * carrying the inner loop's result (`coords = res`; nir_fs/walk_loop.rs
 * `walk_kept_loop`'s gate, its regrouped pairs and its merged pair phis).
 * `res` and `coords` are one pair of phis around the outer loop; the inner
 * loop's phis are `res.wx` and `res.yz`, which enter as the outer `zw` and
 * `xy` with no `MKVEC` before the inner loop */

/// `while (i++ < one*ui_three) { res = coords.wxyz; while (j++ <
/// one*ui_two) res = res.yzwx; coords = res; }`
/// (`loops.while_dynamic_iterations.nested_tricky_dataflow_2_fragment`):
/// the inner header's `MOV.i32` of the outer `zw`, the inner body's
/// `MKVEC.v2i16` of `res.wx` then `res.yz`, the outer latch's of `coords.zw`
/// then `coords.xy`. Each loop has its own cap.
#[test]
fn loops2_fs_wh_dyn_nested_tricky_dataflow_2_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_dyn_nested_tricky_dataflow_2"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8500), // IMUL.i32 r5, r0, u2.w1 (Mesa: IMUL.i32 r4, r0, u2.w1)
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
        ],
    );
}

/// The uniform-bound twin of `fs_wh_dyn_nested_tricky_dataflow_2`.
#[test]
fn loops2_fs_wh_uni_nested_tricky_dataflow_2_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_wh_uni_nested_tricky_dataflow_2"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448502), // ICMP_OR.s32.ge.m1 r4, r2, u2.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w1, 0x0)
            CapEdit::Fix(9, 0x501fc02000000e44), // BRANCHZ.reconverge r4^.h0, offset:14 (Mesa: BRANCHZ.reconverge r3^.h0, offset:11)
            CapEdit::Fix(10, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(11, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(12, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(13, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(14, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(15, 0x00f8c10280418404), // ICMP_OR.s32.ge.m1 r1, r4, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w0, 0x0)
            CapEdit::Fix(16, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(18, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(19, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(21, 0x00a1c10010050600), // MKVEC.v2i16 r1, r0.h1, r6.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r4.h0)
            CapEdit::Fix(22, 0x00a1c00010054046), // MKVEC.v2i16 r0, r6^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r0^.h0)
            CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
        ],
    );
}

/// The `for` form of `fs_wh_uni_nested_tricky_dataflow_2` (each counter's
/// step on its back edge).
#[test]
fn loops2_fs_for_uni_nested_tricky_dataflow_2_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_for_uni_nested_tricky_dataflow_2"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448502), // ICMP_OR.s32.ge.m1 r4, r2, u2.w1, r4^ (Mesa: ICMP_OR.s32.ge.m1 r3, r2, u2.w1, 0x0)
            CapEdit::Fix(8, 0x501fc02000000f44), // BRANCHZ.reconverge r4^.h0, offset:15 (Mesa: BRANCHZ.reconverge r3^.h0, offset:12)
            CapEdit::Fix(9, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(10, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(11, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(12, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c10280418404), // ICMP_OR.s32.ge.m1 r1, r4, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w0, 0x0)
            CapEdit::Fix(16, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(17, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(18, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Fix(19, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(20, 0x00a1c10010050600), // MKVEC.v2i16 r1, r0.h1, r6.h0 (Mesa: MKVEC.v2i16 r1, r0.h1, r4.h0)
            CapEdit::Fix(21, 0x00a1c00010054046), // MKVEC.v2i16 r0, r6^.h1, r0^.h0 (Mesa: MKVEC.v2i16 r0, r4^.h1, r0^.h0)
            CapEdit::Fix(23, 0x501fc017ffffedc0), // BRANCHZ.eq.reconverge 0x0, offset:-19 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-14)
        ],
    );
}

/// The run-time-bound `for` form (`loops.for_dynamic_iterations.
/// nested_tricky_dataflow_2_fragment`, the reference of the deqp_loops_l2
/// family).
#[test]
fn loops_l2_for_dyn_nested_tricky_dataflow_2_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops_l2_for_dyn_nested_tricky_dataflow_2"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00a0c500000a8500), // IMUL.i32 r5, r0, u2.w1 (Mesa: IMUL.i32 r4, r0, u2.w1)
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
        ],
    );
}

/* LP3 G4, G5 (plan #494 fix-lp3-dowhile; docs/notes/mali-loops2-lowering.md):
 * do-while kept loops in sequence, at the top level or nested in a kept
 * do-while (nir_fs/walk_loop.rs `kept_loop` keeps the outer loop,
 * `walk_kept_loop`'s gate takes the sequence) */

/// `do { res = res.yzwx; } while (++i < ui_two); do { .. } while (++i <
/// ui_five);`: two kept do-whiles in sequence on one counter, the second
/// header's two `MOV.i32` of the pair, each loop with its cap.
#[test]
fn loops2_fs_do_uni_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            CapEdit::Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(8, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(9, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w0, 0x0)
            CapEdit::Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            CapEdit::Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            CapEdit::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(14, 0x0091c10000000044), // MOV.i32 r1, r4^ (Mesa: MOV.i32.reconverge r1, r3^)
            CapEdit::Add(15, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(16, 0x0091c40000000040), // MOV.i32 r4, r0^ (Mesa: MOV.i32 r3, r0^)
            CapEdit::Add(18, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c00480c0c003), // ICMP_OR.s32.lt.m1 r0, r3, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c00280408502), // ICMP_OR.s32.ge.m1 r0, r2, u2.w1, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r2, u2.w1, 0x0)
            CapEdit::Fix(22, 0x00a1c00010050104), // MKVEC.v2i16 r0, r4.h1, r1.h0 (Mesa: MKVEC.v2i16 r0, r3.h1, r1.h0)
            CapEdit::Fix(23, 0x00a1c10010054441), // MKVEC.v2i16 r1, r1^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r3^.h0)
            CapEdit::Fix(24, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(28, 0x48a1c10000058644), // MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h0, u3.w0.h0)
        ],
    );
}

/// Two kept do-whiles in sequence in a kept do-while: three loops, the
/// inner counter's start in the outer header, the outer latch's two
/// `MOV.i32` of the pair before its back edge, one cap per loop.
#[test]
fn loops2_fs_do_uni_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_uni_nested_sequence"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x0110c400000000c0), // IADD_IMM.i32 r4, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(6, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(7, 0x0091c60000000041), // MOV.i32 r6, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Fix(8, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Add(9, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(10, 0x00f8c10480c0c005), // ICMP_OR.s32.lt.m1 r1, r5, 0x0, 0x0
            CapEdit::Fix(11, 0x00f8c10280418404), // ICMP_OR.s32.ge.m1 r1, r4, u2.w0, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, u2.w0, 0x0)
            CapEdit::Fix(13, 0x00a1c10010050006), // MKVEC.v2i16 r1, r6.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r0.h0)
            CapEdit::Fix(14, 0x00a1c00010054640), // MKVEC.v2i16 r0, r0^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r4^.h0)
            CapEdit::Fix(15, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Fix(16, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32.reconverge r1, r4^)
            CapEdit::Add(17, 0x5110c500001000c0), // IADD_IMM.i32.reconverge r5, 0x0, #0x1000
            CapEdit::Fix(18, 0x0091c60000000040), // MOV.i32 r6, r0^ (Mesa: MOV.i32 r4, r0^)
            CapEdit::Fix(19, 0x0110c40000000144), // IADD_IMM.i32 r4, r4^, #0x1 (Mesa: IADD_IMM.i32 r3, r3^, #0x1)
            CapEdit::Add(20, 0x0110c5ffffffff45), // IADD_IMM.i32 r5, r5^, #0xFFFFFFFF
            CapEdit::Add(21, 0x00f8c00480c0c005), // ICMP_OR.s32.lt.m1 r0, r5, 0x0, 0x0
            CapEdit::Fix(22, 0x00f8c00280408504), // ICMP_OR.s32.ge.m1 r0, r4, u2.w1, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r3, u2.w1, 0x0)
            CapEdit::Fix(24, 0x00a1c00010050106), // MKVEC.v2i16 r0, r6.h1, r1.h0 (Mesa: MKVEC.v2i16 r0, r4.h1, r1.h0)
            CapEdit::Fix(25, 0x00a1c10010054641), // MKVEC.v2i16 r1, r1^.h1, r6^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(26, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            CapEdit::Add(28, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(29, 0x00f8c00480c0c003), // ICMP_OR.s32.lt.m1 r0, r3, 0x0, 0x0
            CapEdit::Fix(30, 0x00f8c00280408502), // ICMP_OR.s32.ge.m1 r0, r2, u2.w1, r0^ (Mesa: ICMP_OR.s32.ge.m1 r0, r2, u2.w1, 0x0)
            CapEdit::Fix(33, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: MOV.i32 r1, r4^)
            CapEdit::Fix(34, 0x501fc017ffffe2c0), // BRANCHZ.eq.reconverge 0x0, offset:-30 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-22)
            CapEdit::Fix(38, 0x48a1c10000058646), // MKVEC.v2i16.wait r1, r6^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0)
        ],
    );
}

/// J: the run-time-bound twin of `fs_do_uni_nested_sequence` (the bounds'
/// `IMUL.i32` of `one` and the uniform in each header; the second inner
/// bound's product is the outer test's too).
#[test]
fn kept_dw_seq_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        cflow2!("kept_dw_seq"),
        &[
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
            CapEdit::Fix(44, 0x48a1c10000058647), // MKVEC.v2i16.wait r1, r7^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0)
        ],
    );
}

/// The run-time-bound twin of `fs_do_uni_sequence`
/// (`loops.do_while_dynamic_iterations.sequence_fragment`: the bounds'
/// `IMUL.i32` of `one` and the uniform in each header).
#[test]
fn loops2_fs_do_dyn_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_dyn_sequence"),
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            CapEdit::Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(14, 0x00f8c20280464203), // ICMP_OR.s32.ge.m1 r2, r3, r2^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r2, r3, r2^, 0x0)
            CapEdit::Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            CapEdit::Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            CapEdit::Fix(18, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(19, 0x0091c20000000045), // MOV.i32 r2, r5^ (Mesa: MOV.i32.reconverge r2, r4^)
            CapEdit::Add(20, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(21, 0x0091c50000000041), // MOV.i32 r5, r1^ (Mesa: MOV.i32 r4, r1^)
            CapEdit::Add(24, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(25, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            CapEdit::Fix(26, 0x00f8c10280464103), // ICMP_OR.s32.ge.m1 r1, r3, r1^, r6^ (Mesa: ICMP_OR.s32.ge.m1 r1, r3, r1^, 0x0)
            CapEdit::Fix(28, 0x00a1c10010050205), // MKVEC.v2i16 r1, r5.h1, r2.h0 (Mesa: MKVEC.v2i16 r1, r4.h1, r2.h0)
            CapEdit::Fix(29, 0x00a1c20010054542), // MKVEC.v2i16 r2, r2^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r2, r2^.h1, r4^.h0)
            CapEdit::Fix(30, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            CapEdit::Fix(34, 0x48a1c10000058645), // MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h0, u3.w0.h0)
        ],
    );
}

/// `loops.do_while_dynamic_iterations.nested_sequence_fragment`: the pair of
/// deqp_cflow2_kept_dw_seq, whose words and edits it repeats.
#[test]
fn loops2_fs_do_dyn_nested_sequence_is_mesa_26_2_1_with_the_loop_cap() {
    check(
        reference!("deqp_loops2_fs_do_dyn_nested_sequence"),
        &[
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
            CapEdit::Fix(44, 0x48a1c10000058647), // MKVEC.v2i16.wait r1, r7^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0)
        ],
    );
}
