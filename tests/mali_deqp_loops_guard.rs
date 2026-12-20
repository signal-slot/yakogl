// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A `break` or `continue` behind a run-time condition in a mediump
//! fragment shader's `do .. while` loop (plan #494, item
//! fix-loop-guard-dowhile; step LP2 of docs/notes/mali-loops2-lowering.md,
//! the do-while part): dEQP-GLES2
//! `shaders.loops.do_while_{uniform,dynamic}_iterations.{conditional_continue,double_continue,mixed_break_continue}_fragment`,
//! which refused as `GuardMediump` (the loop taken for unrolling with a
//! run-time guard) and `ControlFlow`.
//!
//! The front end copies a do-while's tail (the step and the test) before
//! each `continue`, as Mesa's ast_to_hir does. Mesa keeps the loop: the
//! tail once, its test the one terminator, the rest of the body under the
//! continue's `!c` flattened into four `MUX.v2i16` selects
//! (`src/shaderc/online/mali/nir_fs/walk_loop.rs` `continue_before_tail`,
//! `walk_nodes.rs`' kept `continue`). `if (c0) continue; else if (c3)
//! break;` is the loop's second exit: a branch on `iand(c3, !c0)` before
//! the step, the exit's fp16 lanes copied out of the header's pairs on that
//! edge (`U16_TO_U32` of each half, in the order Mesa's parallel copy
//! takes them; `else_break`, `walk_kept_loop`'s exit phis).
//!
//! The references are Mesa 26.2.1 drm-shim ones (`tools/mali/deqp_ref.sh
//! --instrument shim`): the `deqp_loops2_fs_do_*` ones of
//! docs/notes/mali-loops2-lowering.md and
//! `deqp_loops_guard_dowhile_uni_mixed_break_continue`, the uniform
//! `mixed_break_continue` case's verbatim sources, drawn for this item. A
//! kept loop carries the pass counter every kept loop of this back end has
//! (docs/notes/mali-loop-board-failures.md, a DELIBERATE deviation from
//! Mesa), so each fragment program is compared with the counter's edits
//! applied ([`CapEdit`], the rule of `tests/mali_loop_fp16.rs`): its three
//! words, the pre-header's `.reconverge` moved to its start, the registers
//! from the counter's up one and the back edges two words longer. The
//! `while (true)` and `do { .. } while (true)` forms
//! (`infinite_with_conditional_break`) are another item's
//! (fix-loop-guard-whtrue).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_loops_guard
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use mali_ref::Reference;

/// One change the kept-loop cap makes to a Mesa fragment program, at a
/// position of the result, the edits applied in order.
#[derive(Clone, Copy, Debug)]
enum CapEdit {
    /// A word of the cap, inserted.
    Add(usize, u64),
    /// The reference's word, rewritten.
    Fix(usize, u64),
}

/// The span of the words of `fs.fragment` in the reference's JSON.
fn fragment_words(json: &str) -> (usize, usize, Vec<u64>) {
    let at = json.find("\"fs.fragment\"").expect("fs.fragment");
    let start = at + json[at..].find("\"words\": [").expect("words") + "\"words\": [".len();
    let end = start + json[start..].find(']').expect("the words' end");
    let words =
        json[start..end].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect();
    (start, end, words)
}

fn describe(w: u64) -> String {
    let mut s = String::new();
    yakogl::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a word");
    s
}

/// The pass counter's three words, as `walk_kept_loop` makes them: the
/// pre-header's start, the header's count down and its compare with 0.
fn is_cap_word(w: u64) -> bool {
    let s = describe(w);
    (s.starts_with("IADD_IMM.i32.reconverge ") && s.ends_with(", 0x0, #0x1000"))
        || (s.starts_with("IADD_IMM.i32 ") && s.ends_with("^, #0xFFFFFFFF"))
        || (s.starts_with("ICMP_OR.s32.lt.m1 ") && s.ends_with(", 0x0, 0x0"))
}

/// Reference `r` with the cap's `edits` applied to its fragment program.
fn capped(mut r: Reference, edits: &[CapEdit]) -> Reference {
    let (start, end, mut words) = fragment_words(&r.json);
    for &e in edits {
        match e {
            CapEdit::Add(at, w) => {
                assert!(is_cap_word(w), "{e:?}: not a word of the loop cap");
                words.insert(at, w);
            }
            CapEdit::Fix(at, w) => {
                assert_ne!(words[at], w, "{e:?}: the reference already has the word");
                words[at] = w;
            }
        }
    }
    let list: Vec<String> = words.iter().map(|w| format!("\n    \"{w:016x}\"")).collect();
    r.json = format!("{}{}\n   {}", &r.json[..start], list.join(","), &r.json[end..]);
    r
}

/// Reference `name` compiles to its words with the cap's `edits`.
fn assert_capped(name: &str, edits: &[CapEdit]) {
    let r = capped(Reference::load(name), edits);
    /* the shader NIR path's kept loop: Mesa's words, no cap (issue #11251) */
    let r = if cfg!(feature = "mali-shader-nir") { Reference::load(name) } else { r };
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} (with the loop cap):\n{}", d.join("\n"));
}

/// `do { if (i == ui_two) continue; res = res.yzwx; } while (++i <
/// ui_three);`: `ICMP_OR.u32.eq` of the continue, four `MUX.v2i16` keeping
/// or rotating each lane, the step, the test and its `BRANCHZ`, the pairs'
/// `MKVEC.v2i16` on the back edge. `double_continue`'s trailing `continue`
/// ends the body: the same words.
const UNI_CONTINUE: &[CapEdit] = &[
    CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: .reconverge)
    CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    CapEdit::Fix(5, 0x00f0c40080c08402), // ICMP_OR.u32.eq.m1 r4, r2, u2.w0, 0x0 (Mesa: r3)
    CapEdit::Fix(6, 0x00b9c5010c040100), // MUX.v2i16 r5, r0.h00, r1.h11, r4.h00 (Mesa: r4, .., r3)
    CapEdit::Fix(7, 0x00b9c60130040101), // MUX.v2i16 r6, r1.h11, r1.h00, r4.h00 (Mesa: r5, .., r3)
    CapEdit::Fix(8, 0x00b9c7010c040041), // MUX.v2i16 r7, r1^.h00, r0.h11, r4.h00 (Mesa: r6, .., r3)
    CapEdit::Fix(9, 0x00b9c00130444040), // MUX.v2i16 r0, r0^.h11, r0^.h00, r4^.h00 (Mesa: r3^)
    CapEdit::Add(11, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    CapEdit::Add(12, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    CapEdit::Fix(13, 0x00f8c10280418502), // ICMP_OR.s32.ge.m1 r1, r2, u2.w1, r1^ (Mesa: 0x0)
    CapEdit::Fix(15, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: r5, r4)
    CapEdit::Fix(16, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: r6)
    CapEdit::Fix(17, 0x501fc017fffff3c0), // BRANCHZ.eq.reconverge 0x0, offset:-13 (Mesa: -11)
    CapEdit::Fix(20, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: r6)
    CapEdit::Fix(21, 0x48a1c10000058646), // MKVEC.v2i16.wait r1, r6^.h0, u3.w0.h0 (Mesa: r5)
];

/// The dynamic twin, `i == one*ui_two` and `++i < one*ui_three`: the two
/// `IMUL.i32` by `one`, the four `MUX.v2i16` after the test's compare.
const DYN_CONTINUE: &[CapEdit] = &[
    CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: .reconverge)
    CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
    CapEdit::Fix(9, 0x00a0c500000a8400), // IMUL.i32 r5, r0, u2.w0 (Mesa: r4)
    CapEdit::Fix(10, 0x00f0c50080c04503), // ICMP_OR.u32.eq.m1 r5, r3, r5^, 0x0 (Mesa: r4)
    CapEdit::Fix(12, 0x00a0c600000a8500), // IMUL.i32 r6, r0, u2.w1 (Mesa: r5)
    CapEdit::Add(13, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
    CapEdit::Add(14, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
    CapEdit::Fix(15, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: r5, .., 0x0)
    CapEdit::Fix(16, 0x00b9c7010c050201), // MUX.v2i16 r7, r1.h00, r2.h11, r5.h00 (Mesa: r6, .., r4)
    CapEdit::Fix(17, 0x00b9c80130050202), // MUX.v2i16 r8, r2.h11, r2.h00, r5.h00 (Mesa: r7, .., r4)
    CapEdit::Fix(18, 0x00b9c9010c050142), // MUX.v2i16 r9, r2^.h00, r1.h11, r5.h00 (Mesa: r8, .., r4)
    CapEdit::Fix(19, 0x00b9c10130454141), // MUX.v2i16 r1, r1^.h11, r1^.h00, r5^.h00 (Mesa: r4^)
    CapEdit::Fix(20, 0x501fc02000000346), // BRANCHZ.reconverge r6^.h0, offset:3 (Mesa: r5^)
    CapEdit::Fix(21, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: r7, r6)
    CapEdit::Fix(22, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: r8)
    CapEdit::Fix(23, 0x501fc017fffff1c0), // BRANCHZ.eq.reconverge 0x0, offset:-15 (Mesa: -13)
    CapEdit::Fix(26, 0x00a1c00000054941), // MKVEC.v2i16 r0, r1^.h0, r9^.h0 (Mesa: r8)
    CapEdit::Fix(27, 0x48a1c10000058648), // MKVEC.v2i16.wait r1, r8^.h0, u3.w0.h0 (Mesa: r7)
];

#[test]
fn uni_conditional_continue_is_mesa_with_the_loop_cap() {
    assert_capped("deqp_loops2_fs_do_uni_conditional_continue", UNI_CONTINUE);
}

#[test]
fn uni_double_continue_is_mesa_with_the_loop_cap() {
    assert_capped("deqp_loops2_fs_do_uni_double_continue", UNI_CONTINUE);
}

#[test]
fn dyn_conditional_continue_is_mesa_with_the_loop_cap() {
    assert_capped("deqp_loops2_fs_do_dyn_conditional_continue", DYN_CONTINUE);
}

#[test]
fn dyn_double_continue_is_mesa_with_the_loop_cap() {
    assert_capped("deqp_loops2_fs_do_dyn_double_continue", DYN_CONTINUE);
}

/// `do { if (i == 0) continue; else if (i == 3) break; res = res.yzwx; }
/// while (++i < one*ui_five);`: `ICMP_OR.u32.ne` (`!c0`), `ICMP_AND.u32.eq`
/// of `i == 3` with it and the second exit's `BRANCHZ` over the edge's
/// three `U16_TO_U32` copies of `res.y`, `res.z`, `res.x`; then the step,
/// the test, the four `MUX.v2i16` on `!c0`, the first exit's `MOV.i32`
/// copies and the back edge.
#[test]
fn dyn_mixed_break_continue_is_mesa_with_the_loop_cap() {
    assert_capped(
        "deqp_loops2_fs_do_dyn_mixed_break_continue",
        &[
            CapEdit::Fix(7, 0x0110c300000000c0), // IADD_IMM.i32 r3, 0x0, #0x0 (Mesa: .reconverge)
            CapEdit::Add(8, 0x5110c400001000c0), // IADD_IMM.i32.reconverge r4, 0x0, #0x1000
            CapEdit::Fix(9, 0x00f0c50380c0c003), // ICMP_OR.u32.ne.m1 r5, r3, 0x0, 0x0 (Mesa: r4)
            CapEdit::Fix(10, 0x00f0c6009d05c803), // ICMP_AND.u32.eq.m1 r6, r3, 0x3020100.b3, r5 (Mesa: r5, .., r4)
            CapEdit::Fix(11, 0x501fc03000000446), // BRANCHZ.eq.reconverge r6^.h0, offset:4 (Mesa: r5^)
            CapEdit::Fix(15, 0x501fc010000010c0), // BRANCHZ.eq.reconverge 0x0, offset:16 (Mesa: 14)
            CapEdit::Fix(17, 0x00a0c600000a8400), // IMUL.i32 r6, r0, u2.w0 (Mesa: r5)
            CapEdit::Add(18, 0x0110c4ffffffff44), // IADD_IMM.i32 r4, r4^, #0xFFFFFFFF
            CapEdit::Add(19, 0x00f8c70480c0c004), // ICMP_OR.s32.lt.m1 r7, r4, 0x0, 0x0
            CapEdit::Fix(20, 0x00f8c60280474603), // ICMP_OR.s32.ge.m1 r6, r3, r6^, r7^ (Mesa: r5, .., 0x0)
            CapEdit::Fix(21, 0x00b9c70130050102), // MUX.v2i16 r7, r2.h11, r1.h00, r5.h00 (Mesa: r6, .., r4)
            CapEdit::Fix(22, 0x00b9c8010c050202), // MUX.v2i16 r8, r2.h00, r2.h11, r5.h00 (Mesa: r7, .., r4)
            CapEdit::Fix(23, 0x00b9c90130054201), // MUX.v2i16 r9, r1.h11, r2^.h00, r5.h00 (Mesa: r8, .., r4)
            CapEdit::Fix(24, 0x00b9c1010c454141), // MUX.v2i16 r1, r1^.h00, r1^.h11, r5^.h00 (Mesa: r4^)
            CapEdit::Fix(25, 0x501fc03000000346), // BRANCHZ.eq.reconverge r6^.h0, offset:3 (Mesa: r5^)
            CapEdit::Fix(26, 0x0091c00000000049), // MOV.i32 r0, r9^ (Mesa: r8^)
            CapEdit::Fix(27, 0x0091c20000000048), // MOV.i32 r2, r8^ (Mesa: r7^)
            CapEdit::Fix(29, 0x00a1c20000054748), // MKVEC.v2i16 r2, r8^.h0, r7^.h0 (Mesa: r7, r6)
            CapEdit::Fix(30, 0x00a1c10000054941), // MKVEC.v2i16 r1, r1^.h0, r9^.h0 (Mesa: r8)
            CapEdit::Fix(31, 0x501fc017ffffe9c0), // BRANCHZ.eq.reconverge 0x0, offset:-23 (Mesa: -21)
        ],
    );
}

/// The uniform twin, `while (++i < ui_five)`: the same exits, the test's
/// bound a uniform word, the second exit's copies before the step.
#[test]
fn uni_mixed_break_continue_is_mesa_with_the_loop_cap() {
    assert_capped(
        "deqp_loops_guard_dowhile_uni_mixed_break_continue",
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: .reconverge)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Fix(5, 0x00f0c40380c0c002), // ICMP_OR.u32.ne.m1 r4, r2, 0x0, 0x0 (Mesa: r3)
            CapEdit::Fix(6, 0x00f0c5009d04c802), // ICMP_AND.u32.eq.m1 r5, r2, 0x3020100.b3, r4 (Mesa: r4, .., r3)
            CapEdit::Fix(7, 0x501fc03000000445), // BRANCHZ.eq.reconverge r5^.h0, offset:4 (Mesa: r4^)
            CapEdit::Fix(11, 0x501fc01000000fc0), // BRANCHZ.eq.reconverge 0x0, offset:15 (Mesa: 13)
            CapEdit::Fix(12, 0x00b9c50130040001), // MUX.v2i16 r5, r1.h11, r0.h00, r4.h00 (Mesa: r4, .., r3)
            CapEdit::Fix(13, 0x00b9c6010c040101), // MUX.v2i16 r6, r1.h00, r1.h11, r4.h00 (Mesa: r5, .., r3)
            CapEdit::Fix(14, 0x00b9c70130044100), // MUX.v2i16 r7, r0.h11, r1^.h00, r4.h00 (Mesa: r6, .., r3)
            CapEdit::Fix(15, 0x00b9c0010c444040), // MUX.v2i16 r0, r0^.h00, r0^.h11, r4^.h00 (Mesa: r3^)
            CapEdit::Add(17, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(18, 0x00f8c10480c0c003), // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
            CapEdit::Fix(19, 0x00f8c10280418402), // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: 0x0)
            CapEdit::Fix(21, 0x0091c20000000047), // MOV.i32 r2, r7^ (Mesa: r6^)
            CapEdit::Fix(22, 0x0091c10000000046), // MOV.i32 r1, r6^ (Mesa: r5^)
            CapEdit::Fix(24, 0x00a1c10000054546), // MKVEC.v2i16 r1, r6^.h0, r5^.h0 (Mesa: r5, r4)
            CapEdit::Fix(25, 0x00a1c00000054740), // MKVEC.v2i16 r0, r0^.h0, r7^.h0 (Mesa: r6)
            CapEdit::Fix(26, 0x501fc017ffffeac0), // BRANCHZ.eq.reconverge 0x0, offset:-22 (Mesa: -20)
        ],
    );
}

/// Mesa's words leave the loop with `res.y` taken from the high half of
/// the header's pair on the second exit: the copy is a `U16_TO_U32` of
/// that half, not the pair's word (which would give the exit `res.x` in
/// both lanes). Checked on Mesa's own words, so the edits above cannot
/// hide it.
#[test]
fn the_second_exit_copies_the_high_half() {
    for name in ["deqp_loops2_fs_do_dyn_mixed_break_continue", "deqp_loops_guard_dowhile_uni_mixed_break_continue"] {
        let r = Reference::load(name);
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
        let (_, _, mesa) = fragment_words(&r.json);
        let halves = |ws: &[u64]| {
            ws.iter().map(|&w| describe(w)).filter(|s| s.starts_with("U16_TO_U32 ")).collect::<Vec<String>>()
        };
        assert_eq!(halves(&pair.fs.code), halves(&mesa), "{name}");
        assert!(halves(&mesa).iter().any(|s| s.ends_with(".h1")), "{name}: {:?}", halves(&mesa));
    }
}
