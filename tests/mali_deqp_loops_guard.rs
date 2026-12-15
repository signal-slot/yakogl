// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! LP2 of `docs/notes/mali-loops2-lowering.md`: a `break` or `continue`
//! behind a run-time condition in a `do`-`while` or `while (true)` loop of a
//! mediump fragment shader, which the Mali online compiler refused as
//! `GuardMediump` (the loop taken for unrolling). The dEQP cases are
//! `dEQP-GLES2.functional.shaders.loops.do_while_{dynamic,uniform}_iterations.{conditional_continue,double_continue,infinite_with_conditional_break}_fragment`
//! and `while_{dynamic,uniform}_iterations.infinite_with_conditional_break_fragment`.
//!
//! Both forms are normalised in the front end's IR before the walk
//! (`src/shaderc/online/mali/cfdead.rs`, "A loop's guards"): a loop's test on
//! the literal `true` is removed, which leaves the `for (;;)` form the kept
//! walk takes, and a `do`-`while` body's `if (c) continue;` becomes `if (c)
//! {} else { rest }` before the body's one test, a kept `do`-`while` with a
//! plain `if`. Mesa 26.2.1 keeps one loop in each.
//!
//! The references `tools/mali/testdata/deqp_loops_guard_*` are the dEQP
//! shaders (those of the `deqp_loops2_*` references of the same shapes),
//! drawn on Mesa's drm-shim with `tools/mali/deqp_ref.sh --instrument shim`.
//! `do_while_uniform_iterations.conditional_continue_fragment` was pinned
//! before, as `deqp_loops2_fs_do_uni_conditional_continue`, and is compared
//! here from there.
//!
//! A kept loop carries the pass counter the walk adds (`loop_cap_limit`, a
//! DELIBERATE deviation from Mesa, which has none), so no pair is
//! byte-equal: [`CAPPED`] lists, per reference, the cap's edits to Mesa's
//! fragment words ([`Cap`]), and `guards_are_mesa_26_2_1_with_the_loop_cap`
//! compares every word; every other region and fact is the reference's
//! (`mali_ref::differences`). `contract` checks every `deqp_loops_guard_*`
//! reference on disk (`mali_ref::assert_contract`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_loops_guard
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

/// One change the kept-loop cap makes to Mesa's fragment words (as
/// `CapEdit` of `src/shaderc/online/mali/tests.rs`). Positions are of the
/// result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum Cap {
    /// A word of the cap, inserted here: the pre-header's
    /// `IADD_IMM.i32.reconverge rc, 0x0, #0x1000`, the header's `IADD_IMM.i32
    /// rc, rc^, #0xFFFFFFFF` and `ICMP_OR.s32.lt.m1 rs, rc, 0x0, 0x0`, and
    /// where the loop's test is an equality (the infinite ones' `i == n`)
    /// the `LSHIFT_OR.i32 .., 0x0.b00, rs^` that ORs `rs` into its mask.
    Add(usize, u64),
    /// Mesa's word here, rewritten: a register the counter's moved, a
    /// branch offset over the cap's words, the pre-header word whose
    /// `.reconverge` the counter's start takes, the test whose third source
    /// is `rs^` in place of `0x0`.
    Fix(usize, u64),
}
use Cap::{Add, Fix};

/// Each reference with the cap's edits to its `fs.fragment` words.
const CAPPED: &[(&str, &[Cap])] = &[
    (
        "deqp_loops_guard_fs_do_dyn_conditional_continue",
        &[
            Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
            Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            Fix(12, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: IMUL.i32 r5, r0, u2.w1)
            Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            Fix(18, 0x00b9c9010c050142), // MUX.v2i16 r9, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            Fix(22, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            Fix(26, 0x00a1c00000054941), // MKVEC.v2i16 r0, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r0, r1^.h0, r8^.h0)
            Fix(27, 0x48a1c10000058648), // MKVEC.v2i16.wait r1, r8^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r7^.h0, u3.w0.h0)
        ],
    ),
    (
        "deqp_loops2_fs_do_uni_conditional_continue",
        &[
            Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            Fix(5, 0x00f0c40080c08402), // ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u2.w0, 0x0)
            Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            Fix(8, 0x00b9c7010c040041), // MUX.v2i16 r7, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            Fix(13, 0x00f8c10280418502), // ICMP_OR.s32.ge.m1 r1, r2, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w1, 0x0)
            Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            Fix(20, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            Fix(21, 0x48a1c10000058646), // MKVEC.v2i16.wait r1, r6^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_do_dyn_double_continue",
        &[
            Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: IMUL.i32 r4, r0, u2.w0)
            Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r4, r3, r4^, 0x0)
            Fix(12, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: IMUL.i32 r5, r0, u2.w1)
            Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: ICMP_OR.s32.ge.m1 r5, r3, r5^, 0x0)
            Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: MUX.v2i16 r6, r1.h00, r2.h11, r4.h00)
            Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: MUX.v2i16 r7, r2.h11, r2.h00, r4.h00)
            Fix(18, 0x00b9c9010c050142), // MUX.v2i16 r9, r2^.h00, r1.h11, r5.h00 (Mesa: MUX.v2i16 r8, r2^.h00, r1.h11, r4.h00)
            Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: MUX.v2i16 r1, r1^.h11, r1^.h00, r4^.h00)
            Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: BRANCHZ.reconverge r5^.h0, offset:3)
            Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r2, r7^.h0, r6^.h0)
            Fix(22, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h0, r8^.h0)
            Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-13)
            Fix(26, 0x00a1c00000054941), // MKVEC.v2i16 r0, r1^.h0, r9^.h0 (Mesa: MKVEC.v2i16 r0, r1^.h0, r8^.h0)
            Fix(27, 0x48a1c10000058648), // MKVEC.v2i16.wait r1, r8^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r7^.h0, u3.w0.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_do_uni_double_continue",
        &[
            Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            Fix(5, 0x00f0c40080c08402), // ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0 (Mesa: ICMP_OR.u32.eq.m1 r3, r2, u2.w0, 0x0)
            Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: MUX.v2i16 r4, r0.h00, r1.h11, r3.h00)
            Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: MUX.v2i16 r5, r1.h11, r1.h00, r3.h00)
            Fix(8, 0x00b9c7010c040041), // MUX.v2i16 r7, r1^.h00, r0.h11, r4.h00 (Mesa: MUX.v2i16 r6, r1^.h00, r0.h11, r3.h00)
            Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: MUX.v2i16 r0, r0^.h11, r0^.h00, r3^.h00)
            Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            Fix(13, 0x00f8c10280418502), // ICMP_OR.s32.ge.m1 r1, r2, u2.w1, r1^ (Mesa: ICMP_OR.s32.ge.m1 r1, r2, u2.w1, 0x0)
            Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: MKVEC.v2i16 r1, r5^.h0, r4^.h0)
            Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-11)
            Fix(20, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h0, r6^.h0)
            Fix(21, 0x48a1c10000058646), // MKVEC.v2i16.wait r1, r6^.h0, u3.w0.h0 (Mesa: MKVEC.v2i16.wait r1, r5^.h0, u3.w0.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_do_dyn_infinite_with_conditional_break",
        &[
            Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            Add(14, 0x00b4c2011146c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r6^
            Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            Fix(19, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            Fix(22, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: MKVEC.v2i16 r0, r1^.h1, r4.h0)
            Fix(23, 0x48a1c10010058545), // MKVEC.v2i16.wait r1, r5^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_do_uni_infinite_with_conditional_break",
        &[
            Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            Add(9, 0x00b4c1011145c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r5^
            Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            Fix(17, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            Fix(18, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u2.w1.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_wh_dyn_infinite_with_conditional_break",
        &[
            Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r3, 0x0, #0x0)
            Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            Fix(9, 0x0091c50000000042), // MOV.i32 r5, r2^ (Mesa: MOV.i32 r4, r2^)
            Add(12, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            Add(13, 0x00f8c60480c0c004), // ICMP_OR.s32.lt.m1 r6, r4, 0x0, 0x0
            Add(14, 0x00b4c2011146c042), // LSHIFT_OR.i32 r2, r2^, 0x0.b00, r6^
            Fix(16, 0x00a1c20010050105), // MKVEC.v2i16 r2, r5.h1, r1.h0 (Mesa: MKVEC.v2i16 r2, r4.h1, r1.h0)
            Fix(17, 0x00a1c10010054541), // MKVEC.v2i16 r1, r1^.h1, r5^.h0 (Mesa: MKVEC.v2i16 r1, r1^.h1, r4^.h0)
            Fix(19, 0x501fc017fffff5c0), // BRANCHZ.eq.reconverge 0x0, offset:-11 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-8)
            Fix(22, 0x00a1c00010050541), // MKVEC.v2i16 r0, r1^.h1, r5.h0 (Mesa: MKVEC.v2i16 r0, r1^.h1, r4.h0)
            Fix(23, 0x48a1c10010058545), // MKVEC.v2i16.wait r1, r5^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0)
        ],
    ),
    (
        "deqp_loops_guard_fs_wh_uni_infinite_with_conditional_break",
        &[
            Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: IADD_IMM.i32.reconverge r2, 0x0, #0x0)
            Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            Fix(5, 0x0091c40000000041), // MOV.i32 r4, r1^ (Mesa: MOV.i32 r3, r1^)
            Add(7, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            Add(8, 0x00f8c50480c0c003), // ICMP_OR.s32.lt.m1 r5, r3, 0x0, 0x0
            Add(9, 0x00b4c1011145c041), // LSHIFT_OR.i32 r1, r1^, 0x0.b00, r5^
            Fix(11, 0x00a1c10010050004), // MKVEC.v2i16 r1, r4.h1, r0.h0 (Mesa: MKVEC.v2i16 r1, r3.h1, r0.h0)
            Fix(12, 0x00a1c00010054440), // MKVEC.v2i16 r0, r0^.h1, r4^.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3^.h0)
            Fix(14, 0x501fc017fffff6c0), // BRANCHZ.eq.reconverge 0x0, offset:-10 (Mesa: BRANCHZ.eq.reconverge 0x0, offset:-7)
            Fix(17, 0x00a1c00010050440), // MKVEC.v2i16 r0, r0^.h1, r4.h0 (Mesa: MKVEC.v2i16 r0, r0^.h1, r3.h0)
            Fix(18, 0x48a1c10010058544), // MKVEC.v2i16.wait r1, r4^.h1, u2.w1.h0 (Mesa: MKVEC.v2i16.wait r1, r3^.h1, u2.w1.h0)
        ],
    ),
];

fn text(w: u64) -> String {
    let mut s = String::new();
    match isa::describe_word(w, &mut s) {
        Ok(()) => s,
        Err(e) => format!("{e:?}"),
    }
}

/// The `fs.fragment` words of an expect.json.
fn fragment_words(json: &str) -> Vec<u64> {
    let region = &json[json.find("\"fs.fragment\"").expect("the reference has fs.fragment")..];
    let first = region.find("\"words\": [").expect("the region has words") + "\"words\": [".len();
    let end = first + region[first..].find(']').expect("the words end");
    region[first..end]
        .split(',')
        .map(|w| u64::from_str_radix(w.trim().trim_matches('"'), 16).expect("a word is 16 hex digits"))
        .collect()
}

/// Mesa's `words` with the cap's `edits`. An added word is one of the cap's.
fn capped(mut words: Vec<u64>, edits: &[Cap]) -> Vec<u64> {
    for &e in edits {
        match e {
            Add(at, w) => {
                let t = text(w);
                let cap = (t.starts_with("IADD_IMM.i32.reconverge ") && t.contains(", 0x0, #0x"))
                    || (t.starts_with("IADD_IMM.i32 ") && t.ends_with("^, #0xFFFFFFFF"))
                    || (t.starts_with("ICMP_OR.s32.lt.m1 ") && t.ends_with(", 0x0, 0x0"))
                    || (t.starts_with("LSHIFT_OR.i32 ") && t.contains(", 0x0.b00, "));
                assert!(cap, "{e:?}: `{t}` is not a word of the loop cap");
                words.insert(at, w);
            }
            Fix(at, w) => words[at] = w,
        }
    }
    words
}

/// Each pair compiles to Mesa 26.2.1's words with the kept-loop cap's: one
/// loop, the continue mask before the step (the `do`-`while`s), the head
/// `break` the loop's only test (the infinite ones).
#[test]
fn guards_are_mesa_26_2_1_with_the_loop_cap() {
    for (name, edits) in CAPPED {
        let r = mali_ref::Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name} is refused: {e}"));
        let other: Vec<String> =
            mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.starts_with("fs.fragment: ")).collect();
        assert!(other.is_empty(), "{name}: more than the fragment words differ:\n{}", other.join("\n"));
        let want = capped(fragment_words(&r.json), edits);
        let mut ours = pair.fs.code.clone();
        while ours.last() == Some(&0) {
            ours.pop();
        }
        assert!(
            ours == want,
            "{name}: not Mesa's words with the cap's:\n{}",
            mali_ref::word_diff("fs.fragment", &ours, &want).unwrap_or_default()
        );
    }
}

/// The contract of every `deqp_loops_guard_*` reference
/// (`mali_ref::assert_contract`): each of [`CAPPED`] keeps compiling.
#[test]
fn contract() {
    let compiles: Vec<&str> = CAPPED.iter().map(|c| c.0).filter(|n| n.starts_with("deqp_loops_guard_")).collect();
    mali_ref::assert_contract("deqp_loops_guard_", &[], &compiles);
}
