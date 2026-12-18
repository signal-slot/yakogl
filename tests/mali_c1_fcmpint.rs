// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector `==` of floats that one constant lane decides, in a mediump
//! fragment shader (plan #494 item `fix-c1-fcmpint`, tipmeasure-c1's
//! contract F-CMPINT; `src/shaderc/online/mali/nir_fs/cmp_int.rs`).
//!
//! `dEQP-GLES2.functional.fragment_ops.interaction.basic_shader.91`
//! (`tools/mali/testdata/deqp_fsint3_basic91`, Mesa 26.2.1) has `if
//! (vec4(c, o, c, n) == vec4(m, l, a, k))` with `o == l` the constants
//! `4 == 0`. It was refused as `MaliError::IntValue` at the lane `c ==
//! float(a)`: a varying's lane narrowed alone against an integer's float.
//! Mesa draws no such compare: the constant lane makes the `all(..)`
//! false, so its program has no `FCMP` and the `if` is its `else` side.
//! The compare folds the same way here, and the pair compiles.
//!
//! The fragment shader is not Mesa's words yet: `byte_equal` is ignored,
//! and `only_the_fragment_words_differ` holds what is left to it. The
//! cause is not the compare. Mesa keeps `q * p` and `d * gl_FragColor` as
//! vec2 products of each constant vector (`FMA.v2f16 r0, u2.w1, r0^`,
//! `MKVEC.v2i16 r4, r4^.h0, u3.w1.h0` of `(b, -0.5)`, `FMA.v2f16 r2,
//! u4.w0, r2^` of `(-1.0, -0.0)`), where this compiler folds each lane's
//! constants alone under the 32-bit join of the last `if`. The change
//! that pairs them removes the `#[ignore]` and the second test.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcmpint
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const BASIC91: &str = "deqp_fsint3_basic91";

const VS: &str = "attribute vec4 dEQP_Position;
attribute float in0;
varying mediump float c;
void main()
{
	gl_Position = dEQP_Position;
	c = in0;
}
";

/// A fragment shader whose colour is decided by `cond`, over the varying
/// `c` and the integer uniform `a`.
fn fs(cond: &str) -> String {
    format!(
        "precision mediump float;
varying mediump float c;
uniform mediump int a;
void main()
{{
	gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0);
	if ({cond})
		gl_FragColor = vec4(1.0, 0.0, 0.0, 1.0);
}}
"
    )
}

/// basic_shader.91 against Mesa 26.2.1's words, every region.
#[test]
#[ignore = "the fragment colour's fp16 products are not Mesa's vec2 pairs yet (see the header)"]
fn byte_equal() {
    mali_ref::assert_matches(BASIC91);
}

/// basic_shader.91 compiles, and what differs from Mesa's program is in
/// the fragment shader alone: both vertex regions are Mesa's words.
#[test]
fn only_the_fragment_words_differ() {
    let r = mali_ref::Reference::load(BASIC91);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{BASIC91}: the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    let other: Vec<&String> = d.iter().filter(|x| !x.starts_with("fs.fragment")).collect();
    assert!(other.is_empty(), "{BASIC91}: differs outside the fragment shader:\n{other:?}");
    if d.is_empty() {
        println!("{BASIC91}: byte-equal now: remove the #[ignore] of byte_equal and this test");
    }
}

/// A constant lane that is false decides the `==`: the lane of the varying
/// against the integer's float is not drawn, and the pair compiles.
#[test]
fn a_false_constant_lane_decides_the_compare() {
    let fs = fs("vec2(c, 4.0) == vec2(a, 0.0)");
    if let Err(e) = mali_ref::compile_pair(VS, &fs) {
        panic!("refused: {e}");
    }
}

/// A constant lane that is true decides nothing: the compare of the
/// varying's lane with the integer's float is still to be drawn, for
/// which there is no reference. It stays a gap (or compiles once a
/// lowering takes it), as sf-cmp-widen left it.
#[test]
fn a_true_constant_lane_does_not() {
    mali_ref::assert_gap_or_compiles(VS, &fs("vec2(c, 4.0) == vec2(a, 4.0)"), "an integer or boolean value");
    mali_ref::assert_gap_or_compiles(VS, &fs("c == float(a)"), "an integer or boolean value");
}
