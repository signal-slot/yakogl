// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A `return` inside a kept fragment loop, lowered as Mesa's break plus
//! flag (plan #494 fix-loop-return, design-loop-return;
//! `src/shaderc/online/mali/nir_fs/loop_return.rs`): dEQP-GLES2's
//! `shaders.return.return_in_dynamic_loop_{always,dynamic,never}_fragment`,
//! whose `getCoords` returns `coords` inside the loop and after it.
//!
//! The references are the committed Mesa 26.2.1 words of those programs:
//! `deqp_loops_limits_ret_always` and its twin
//! `deqp_loops_r2_ret_dynamic_loop_always` (no loop left, byte-equal),
//! `deqp_loops2_fs_ret_dynamic_loop_never` (a kept loop: Mesa's words with
//! the loop cap's, [`CAP_NEVER`]) and `deqp_loops2_fs_ret_dyn` (a kept loop
//! that compiles; its merged exit's compare is `FADD` then `FCMP x + y >=
//! 0` where Mesa has `FCMP x >= -y`, and an `LSHIFT_OR.i32` where Mesa has
//! `.v2i16`, besides the cap). A return side whose value is not the rest
//! of the function after the loop keeps its refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_loopret
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_deqp_loopret
//! ```
//!
//! A return side that is not the rest of the function after the loop
//! (`coords.yxzw`) is refused by the old walks; the shader NIR path
//! compiles it (no committed Mesa reference of that program, so with the
//! feature the test pins that it compiles).
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `if (true) return coords;` in the loop: the body runs once
/// (`wrapper_unroll`), no loop in the words.
#[test]
fn always_is_mesa() {
    mali_ref::assert_matches("deqp_loops_limits_ret_always");
}

/// The same program, referenced again by the loops2 round.
#[test]
fn always_twin_is_mesa() {
    mali_ref::assert_matches("deqp_loops_r2_ret_dynamic_loop_always");
}

/// `if (v_coords.x + v_coords.y >= 0.0) return coords;`: the return merged
/// into the head test as one exit.
#[test]
fn dynamic_compiles() {
    let r = mali_ref::Reference::load("deqp_loops2_fs_ret_dyn");
    if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
        panic!("deqp_loops2_fs_ret_dyn: refused: {e}");
    }
}

/// A word the loop cap adds at a place of the reference's fragment words,
/// or a reference word it rewrites (src/shaderc/online/mali/tests.rs
/// `CapEdit`), applied in order.
enum Cap {
    Add(usize, u64),
    Fix(usize, u64),
}

/// `if (false) return coords;`: the plain kept loop, Mesa's words with the
/// cap's (the counter's start `#0x1000`, its step and compare OR-ed into
/// the head test, registers and the back edge's offset moved).
const CAP_NEVER: &[Cap] = &[
    Cap::Fix(3, 0x0110c200000000c0),  // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: .reconverge)
    Cap::Add(4, 0x5110c300001000c0),  // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
    Cap::Fix(5, 0x0091c40000000041),  // MOV.i32 r4, r1^ (Mesa: r3)
    Cap::Add(6, 0x0110c3ffffffff43),  // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
    Cap::Add(7, 0x00f8c10480c0c003),  // ICMP_OR.s32.lt.m1 r1, r3, 0x0, 0x0
    Cap::Fix(8, 0x00f8c10280418402),  // ICMP_OR.s32.ge.m1 r1, r2, u2.w0, r1^ (Mesa: .., 0x0)
    Cap::Fix(11, 0x00a1c0100800c044), // IADD.v2u16 r0, r4^.h10, 0x0 (Mesa: r3^)
    Cap::Fix(13, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: -7)
    Cap::Fix(16, 0x48a1c10000058544), // MKVEC.v2i16.wait r1, r4^.h0, u2.w1.h0 (Mesa: r3^)
];

/// The fragment words of an expect.json (its `fs.fragment` region).
fn fragment_words(json: &str) -> Vec<u64> {
    let at = json.find("\"fs.fragment\"").expect("the reference has fs.fragment");
    let rest = &json[at..];
    let w = rest.find("\"words\": [").expect("fs.fragment has words") + "\"words\": [".len();
    let end = rest[w..].find(']').expect("the word list ends");
    rest[w..w + end]
        .split(',')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .map(|s| u64::from_str_radix(s, 16).unwrap_or_else(|e| panic!("word {s}: {e}")))
        .collect()
}

#[test]
fn never_is_mesa_with_the_loop_cap() {
    let name = "deqp_loops2_fs_ret_dynamic_loop_never";
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    /* everything but the fragment words is Mesa's */
    let other: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.starts_with("fs.fragment: ")).collect();
    assert!(other.is_empty(), "{name}: {}", other.join("\n"));
    let mut want = fragment_words(&r.json);
    for e in CAP_NEVER {
        match *e {
            Cap::Add(at, w) => want.insert(at, w),
            Cap::Fix(at, w) => {
                assert_ne!(want[at], w, "{name}: the reference already has word {at}");
                want[at] = w;
            }
        }
    }
    let mut ours = pair.fs.code.clone();
    while ours.last() == Some(&0) {
        ours.pop();
    }
    if let Some(d) = mali_ref::word_diff("fs.fragment", &ours, &want) {
        panic!("{name}: {d}");
    }
}

/// `getCoords` of the dEQP return tests with `ret` as the value returned
/// inside the loop under `cond`.
fn get_coords(cond: &str, ret: &str) -> String {
    format!(
        "varying mediump vec4 v_coords;\nuniform mediump int ui_one;\n\n\
         mediump vec4 getCoords (void)\n{{\n    mediump vec4 coords = v_coords;\n    \
         for (int i = 0; i < ui_one; i++)\n    {{\n        if ({cond})\n            return {ret};\n        \
         coords = coords.wzyx;\n    }}\n    return coords;\n}}\n\n\
         void main (void)\n{{\n    gl_FragColor = vec4(getCoords().xyz, 1.0);\n}}\n"
    )
}

/// The generated text is the reference's program, so the refusals below
/// differ from the lowered cases only in the returned value.
#[test]
fn the_generated_text_is_the_reference() {
    let r = mali_ref::Reference::load("deqp_loops2_fs_ret_dyn");
    assert_eq!(get_coords("v_coords.x+v_coords.y >= 0.0", "coords"), r.fs);
}

/// A return inside the loop whose value is not the one returned after it
/// (`coords.yxzw` there, `coords` here): the flag decides the result, no
/// reference; the old walks keep the loop refused, run-time or constant
/// condition; the shader NIR path compiles it.
#[test]
fn a_different_return_value_stays_refused() {
    let vs = mali_ref::Reference::load("deqp_loops2_fs_ret_dyn").vs;
    for cond in ["v_coords.x+v_coords.y >= 0.0", "true"] {
        let fs = get_coords(cond, "coords.yxzw");
        if cfg!(mali_snir) {
            if let Err(e) = mali_ref::compile_pair(&vs, &fs) {
                panic!("{cond}: refused with the shader NIR path: {e}");
            }
        } else {
            mali_ref::assert_refused(&vs, &fs, "loop");
        }
    }
}
