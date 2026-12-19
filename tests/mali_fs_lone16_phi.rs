// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lone fp16 lane carried around a kept loop of a mediump fragment
//! shader whose value on entry is 32-bit (plan #494, item
//! fix-fs-lone16-phi; `src/shaderc/online/mali/nir_fs/walk_loop.rs`
//! `walk_kept_loop`): `mediump vec3 coords = vec3(v_coords)` carried by a
//! loop on a run-time bound, the shape of dEQP-GLES2
//! `shaders.indexing.vector_subscript.vec3_dynamic_loop_subscript_write_*_fragment`.
//! The varying's third lane has no partner, so its phi is one 16-bit lane;
//! Mesa narrows the lane before the loop (`FADD.f32 rN.h0, rM^, 0x0.neg`,
//! the `f2f16` of lower_precision's `f2fmp`) and the phi takes that.
//!
//! The references are Mesa 26.2.1 drm-shim ones (`tools/mali/deqp_ref.sh
//! --instrument shim`) of two reductions of the dEQP case. A kept loop
//! carries the pass counter every kept loop of this back end has
//! (docs/notes/mali-loop-board-failures.md, a DELIBERATE deviation from
//! Mesa), so the fragment program is compared with the counter's edits
//! applied ([`CapEdit`], the rule of `tests/mali_loop_fp16.rs`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_lone16_phi
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) both programs are Mesa's words unedited: that path
//! gives a kept loop no pass counter yet (`snir/` has no counterpart of
//! `walk_kept_loop`'s), so both tests compare the references as drawn.
//! When the path gets the counter, these pins take the cap's edits again.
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

/// `for (i < ui_three) { res += coords.z; coords = coords * 0.5; }`: the
/// third lane alone is live. Mesa's words: the varying's load, the lane's
/// `f2f16` before the loop (`FADD.f32 r0.h0, r2^, 0x0.neg`), `res` and the
/// counter's zeros, the header's `ICMP_OR.s32.ge.m1` and `BRANCHZ`, the
/// step, `FADD.v2f16 r1, r1^.h00, r0.h00`, `FMA.v2f16 r0, r0^.h00,
/// 0x38000000.h11, 0x0.neg` and the back edge. Byte-equal with the cap's
/// seven edits.
#[test]
fn half_is_mesa_with_the_loop_cap() {
    if cfg!(feature = "mali-shader-nir") {
        /* the shader NIR path: Mesa's words, no pass counter */
        mali_ref::assert_matches("deqp_lone16phi_half");
        return;
    }
    let r = capped(
        Reference::load("deqp_lone16phi_half"),
        &[
            CapEdit::Fix(3, 0x0110c200000000c0), // IADD_IMM.i32 r2, 0x0, #0x0 (Mesa: .reconverge)
            CapEdit::Add(4, 0x5110c300001000c0), // IADD_IMM.i32.reconverge r3, 0x0, #0x1000
            CapEdit::Add(5, 0x0110c3ffffffff43), // IADD_IMM.i32 r3, r3^, #0xFFFFFFFF
            CapEdit::Add(6, 0x00f8c40480c0c003), // ICMP_OR.s32.lt.m1 r4, r3, 0x0, 0x0
            CapEdit::Fix(7, 0x00f8c40280448402), // ICMP_OR.s32.ge.m1 r4, r2, u2.w0, r4^ (Mesa: r3, .., 0x0)
            CapEdit::Fix(8, 0x501fc02000000444), // BRANCHZ.reconverge r4^.h0, offset:4 (Mesa: r3^)
            CapEdit::Fix(12, 0x501fc017fffff8c0), // BRANCHZ.eq.reconverge 0x0, offset:-8 (Mesa: -6)
        ],
    );
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "deqp_lone16phi_half (with the loop cap):\n{}", d.join("\n"));
}

/// `for (i < ui_three) { res += coords.x; coords = coords.yzx * 0.5; }`,
/// the dEQP case's rotation: the lone lane's next value is `x * 0.5`, the
/// high half of the `FMA.v2f16` of `coords.yx`. A phi reads no swizzle, so
/// Mesa copies that half out (`U16_TO_U32 r1, r4^.h1`) after the pair's
/// `MKVEC.v2i16`. The program compiles to Mesa's instructions and the
/// cap's three; it is not compared word for word, because the counter's
/// step stands before the `MKVEC` here and after the `U16_TO_U32` in Mesa
/// (the report of fix-fs-lone16-phi names the site).
#[test]
fn rot_copies_the_high_half_to_the_lone_phi() {
    if cfg!(feature = "mali-shader-nir") {
        /* the shader NIR path: Mesa's words, no pass counter */
        mali_ref::assert_matches("deqp_lone16phi_rot");
        return;
    }
    let r = Reference::load("deqp_lone16phi_rot");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("refused: {e}"));
    let (_, _, mesa) = fragment_words(&r.json);
    /* without the padding after the program's last word */
    let end = pair.fs.code.iter().rposition(|&w| w != 0).map_or(0, |k| k + 1);
    let ours = &pair.fs.code[..end];
    assert_eq!(ours.len(), mesa.len() + 3, "Mesa's words and the cap's three");
    let ops = |ws: &[u64]| {
        let mut v: Vec<String> = ws
            .iter()
            .filter(|&&w| !is_cap_word(w))
            .map(|&w| describe(w).split([' ', '.']).next().unwrap_or_default().to_string())
            .collect();
        v.sort();
        v
    };
    assert_eq!(ops(ours), ops(&mesa), "the same instructions as Mesa's");
    let copy = |ws: &[u64]| ws.iter().filter(|&&w| describe(w).starts_with("U16_TO_U32 ")).count();
    assert_eq!((copy(ours), copy(&mesa)), (1, 1));
    let half = ours.iter().map(|&w| describe(w)).find(|s| s.starts_with("U16_TO_U32 ")).unwrap_or_default();
    assert!(half.ends_with("^.h1"), "the pair's high half: {half}");
}
