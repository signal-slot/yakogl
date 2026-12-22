// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The bias of a mediump `textureCube(a, dir, exp2(c.t + float(b)))`
//! against the Mesa 26.2.1 reference `tools/mali/testdata/deqp_fs99_bias`
//! (dEQP-GLES2.functional.shaders.random.all_features.fragment.99, plan #543
//! item fs99-bias). After d57fd2a1c the case compiled but drew another
//! bias than Mesa's ("Image comparison failed" in
//! tools/cts/log/2026-12-19-t6-gles2-9eaa091b-after/): the walk made the
//! bias an fp16 tree (`c.t + b` narrowed and summed at fp16, widened for
//! `bi_fexp_32`, its result narrowed and widened again at the look-up).
//! Mesa computes it at fp32 on the loads' words: `bi_lower_bit_size` makes
//! the fp16 `fexp2` fp32, nir_opt_algebraic drops `f2f32(f2fmp(a@32))`,
//! and the sum, surrounded by conversions, is fp32
//! (nir_fs/instr_tex.rs `bias_exp2_pair`).
//!
//! The pair is verbatim from the program dump of
//! tools/cts/deqp-es2-programs.sh (da11eb6); the reference was drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/deqp_fs99_bias
//! --instrument shim`.
//!
//! `bias` pins the bias's rows and every word from the cube rows' `FRCP` to
//! the end as Mesa's, and both vertex programs and the fragment program's
//! facts equal. The whole program is not Mesa's yet: the direction
//! `vec3(h, g, f) * e * d` of two globals with constant initializers is, in
//! Mesa, GLSL's `reassociate_constant` on constants (`opt_constant_variable`
//! makes `e` and `d` constants), `(d * e) * v` with the folded constant
//! first (`FMA.v2f16 r1, 0x40000000.neg.h11, r1^`, `FMA.v2f16 r0,
//! 0x38000000.h11, r0^.h11`). The front end's IR stores the two globals
//! lane by lane, so `src/shaderc/online/glsl.rs`'s `reassociate` sees no
//! constant: the walk makes lane z `fneg(f * -0.5)`, one word more, and the
//! products' constants second. `whole` is ignored until the front end folds
//! such globals.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs99_bias
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const NAME: &str = "deqp_fs99_bias";

/// The reference's fragment words (`regions."fs.fragment".words`).
fn reference_fs_words(json: &str) -> Vec<u64> {
    let r = &json[json.find("\"fs.fragment\"").expect("fs.fragment")..];
    let r = &r[r.find("\"words\": [").expect("words") + 10..];
    let r = &r[..r.find(']').expect("the words' end")];
    r.split(',')
        .map(|w| w.trim().trim_matches('"'))
        .filter(|w| !w.is_empty())
        .map(|w| u64::from_str_radix(w, 16).expect("a hex word"))
        .collect()
}

/// The index of the first word `w` in `words`.
fn at(words: &[u64], w: u64) -> usize {
    words.iter().position(|&x| x == w).unwrap_or_else(|| panic!("{w:016x} not in the program"))
}

/// `FADD.f32 r2, r4^, r2^`: the bias's sum on the loads' fp32 words.
const BIAS_SUM: u64 = 0x00a4_c200_0000_4244;
/// `FRCP.f32 r1, r4^`: the cube rows' reciprocal, after which the words
/// (the 8.8 chain of the bias among them) are Mesa's to the end.
const CUBE_FRCP: u64 = 0x009c_c100_0000_0044;

#[test]
fn bias() {
    let r = mali_ref::Reference::load(NAME);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{NAME}: refused: {e}"));
    let theirs = reference_fs_words(&r.json);
    let ours: Vec<u64> = pair.fs.code.iter().copied().filter(|&w| w != 0).collect();
    /* the bias: `FADD.f32`, then `bi_fexp_32` (`MOV.i32`, `FMA_RSCALE.f32`,
     * `F32_TO_S32`, `FEXP.f32`), no conversion between them */
    let (o, t) = (at(&ours, BIAS_SUM), at(&theirs, BIAS_SUM));
    assert_eq!(ours[o..o + 5], theirs[t..t + 5], "{NAME}: the bias's rows differ from Mesa's");
    /* the cube rows' tail, the 8.8 chain of the bias, the look-up and the
     * blend */
    let (o, t) = (at(&ours, CUBE_FRCP), at(&theirs, CUBE_FRCP));
    assert_eq!(ours[o..], theirs[t..], "{NAME}: the words from the cube's FRCP on differ from Mesa's");
    /* no other difference than the fragment words (the direction's) */
    let d = mali_ref::differences(&r, &pair);
    for x in &d {
        assert!(x.starts_with("fs.fragment: ") && x.contains(" words ours, "), "{NAME}: {x}");
    }
}

#[test]
#[ignore = "the direction's constant products: GLSL's reassociate_constant of constant globals (see the header)"]
fn whole() {
    mali_ref::assert_matches(NAME);
}
