// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! LOOP_FP16 on the Mali (plan #367 lower-train-4, step loop-fp16): a loop
//! Mesa keeps (a run-time `int` bound) in a mediump fragment shader whose
//! one carried float is computed before the loop, glmark2 loop fs 3678
//! (`for (int i = 0; i < FragmentLoops; i++) d = fract(3.0 * d);`), against
//! the Mesa 26.2.1 drm-shim references `tools/mali/testdata/gm2_mploop_1`,
//! `gm2_cf_loop_uni_fs` and `gm2_intloop_uniform_fs`
//! (docs/notes/mali-loop-fp16.md).
//!
//! The value before the loop is the `f2f16` of the fp32 head
//! (`FADD.f32 r0.h0, r0^, 0x0.neg`); the header's phi is one 16-bit lane
//! taking it, as a constant's fp16 bits were taken before
//! (deqp_loops_fs_float_uni). A kept loop carries the pass counter every
//! kept loop of this back end has (docs/notes/mali-loop-board-failures.md,
//! a DELIBERATE deviation from Mesa): the fragment program is compared with
//! the counter's nine edits applied ([`CapEdit`], the rule of
//! `tests/mali_int_loops.rs`); every other word, the facts and the FAU words
//! are Mesa's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_loop_fp16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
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

/// The pass counter's three words, as nir_fs.rs `walk_kept_loop` makes
/// them: the pre-header's start, the header's count down and its compare
/// with 0.
fn is_cap_word(w: u64) -> bool {
    let mut s = String::new();
    yakogl::shaderc::online::mali::isa::describe_word(w, &mut s).expect("a word");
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

/// The kept loop's nine edits ([`CapEdit`]): the same in each reference
/// below, whose words up to the back edge are one program.
const EDITS: [CapEdit; 9] = [
    CapEdit::Fix(10, 0x0110c100000000c0), // IADD_IMM.i32 r1, 0x0, #0x0 (Mesa: .reconverge)
    CapEdit::Add(11, 0x5110c200001000c0), // IADD_IMM.i32.reconverge r2, 0x0, #0x1000
    CapEdit::Add(12, 0x0110c2ffffffff42), // IADD_IMM.i32 r2, r2^, #0xFFFFFFFF
    CapEdit::Add(13, 0x00f8c30480c0c002), // ICMP_OR.s32.lt.m1 r3, r2, 0x0, 0x0
    CapEdit::Fix(14, 0x00f8c30280438601), // ICMP_OR.s32.ge.m1 r3, r1, u3.w0, r3^ (Mesa: r2, .., 0x0)
    CapEdit::Fix(15, 0x501fc02000000543), // BRANCHZ.reconverge r3^.h0, offset:5 (Mesa: r2^)
    CapEdit::Fix(17, 0x0090c300800f0000), // FROUND.v2f16.rtn r3, r0.h00 (Mesa: r2)
    CapEdit::Fix(18, 0x00a5c01000004340), // FADD.v2f16 r0, r0^.h00, r3^.neg.h00 (Mesa: r2^)
    CapEdit::Fix(20, 0x501fc017fffff7c0), // BRANCHZ.eq.reconverge 0x0, offset:-9 (Mesa: -7)
];

fn assert_capped(r: Reference) {
    let name = r.name.clone();
    let r = capped(r, &EDITS);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name} (with the loop cap):\n{}", d.join("\n"));
}

/// glmark2 loop fs 3678's shape: gl_FragCoord's highp head, its `f2f16`,
/// then the kept loop: the header's `ICMP_OR.s32.ge.m1` of the counter and
/// the uniform bound (`u3.w0`), the `BRANCHZ` to the exit, the body's
/// `FMA.v2f16`, `FROUND.v2f16.rtn` and `FADD.v2f16` on `r0.h00`, the
/// counter's `IADD_IMM #0x1` and the back edge; after it the colour's
/// `IADD.v2u16 r1, r0.h00` (d, d) and `MKVEC.v2i16 r2, r0^.h0, u4.w1.h0`
/// (d, 1.0).
#[test]
fn gm2_mploop_1_is_mesa_with_the_loop_cap() {
    assert_capped(Reference::load("gm2_mploop_1"));
}

/// The control-flow study's reference of 3678 (`gm2_cf_loop_uni_fs`): the
/// same words.
#[test]
fn gm2_cf_loop_uni_fs_is_mesa_with_the_loop_cap() {
    assert_capped(Reference::load("gm2_cf_loop_uni_fs"));
}

/// The same loop with one more step after it (`gm2_intloop_uniform_fs`,
/// drawn with every uniform 0): the step after the exit is its own
/// `FMA.v2f16`, `FROUND` and `FADD` on `r0.h00`, not the body's (the body
/// does not dominate the exit: nir_fs.rs `Fs::cse_node`).
#[test]
fn gm2_intloop_uniform_fs_is_mesa_with_the_loop_cap() {
    assert_capped(Reference::load_unset("gm2_intloop_uniform_fs"));
}

const HEAD: &str = "#if defined(GL_FRAGMENT_PRECISION_HIGH)
#define P highp
#else
#define P
#endif
precision mediump float;
uniform int n;
";

const VS: &str = "attribute vec4 p; void main() { gl_Position = p; }";

/// The same loop nested in another (two kept loops' fp16 phis): no
/// reference, still refused (`intloop_loop_nested` in the unit tests pins
/// the dEQP shape).
#[test]
fn a_nested_mediump_kept_loop_stays_refused() {
    let fs = format!(
        "{HEAD}void main() {{ P vec2 fc = gl_FragCoord.xy; float d = fract(fc.x * fc.y * 0.0001); \
         for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) d = fract(3.0 * d); \
         gl_FragColor = vec4(d, d, d, 1.0); }}"
    );
    mali_ref::assert_gap_or_compiles(VS, &fs, "a loop Mesa keeps (a run-time bound) in a mediump fragment shader");
}
