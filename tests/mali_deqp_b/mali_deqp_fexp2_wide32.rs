// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for a
//! mediump fragment `exp` or `exp2` of an fp32 lane: the float of an int
//! uniform, alone or times a constant (plan #494, item nc-fexp2-32;
//! tipmeasure-s3d's contract NC-FEXP2-32). The Fexp2 arm of
//! `nir_fs/instr_builtin.rs` took a varying's, a uniform's or a computed
//! fp16 lane only and refused this one as Arithmetic.
//!
//! lower_precision lowers no conversion from an int, so Mesa keeps
//! `exp(float(c))`'s `fexp2(fmul(i2f32(c), log2(e)))` at fp32: `S32_TO_F32`,
//! `FMA.f32` by the constant, then `bi_fexp_32` (`FMA_RSCALE.f32`,
//! `F32_TO_S32`, `FEXP.f32`) and the narrowing `FADD.f32 r.h0` where the
//! colour stores the lane; `exp2(float(c))` is `ldexp(1.0, c)`
//! (nir_opt_algebraic.py:3300, `LDEXP.f32 r0, 0x3F800000, u2.w0`). The
//! walk builds the `fexp2` node on the fp32 lane (`exp2_wide32`), the pair
//! graph its leaf (`Leaf::Exp32`), and the selection its rows before every
//! event and its narrowing in the colour's lane order.
//!
//! The `deqp_fexp2w32_*` references are drawn with `tools/mali/deqp_ref.sh`
//! (the shim, `--uniform-values`): the reduced shapes (Signal Slot) and the
//! five dEQP programs of the S3d slice that refused at the arm,
//! `random.exponential.fragment.{43,55,65,68,76}`, taken from the host
//! program dump. The shader NIR path (`cfg(mali_snir)`, the default Mali
//! build) gives Mesa's words for those five and for `exp_intprod`; the old
//! walks (`mali-old-walks`) refuse all six past the arm, each a gap
//! ([`GAPS`]), and their tests are ignored there. `exponential_55` and `_76`
//! are compared by tests/mali_snir/explog.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fexp2_wide32::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// One test per reference: the test's name, then the reference.
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
        /// Every pinned reference.
        const LOWERED: &[&str] = &[$($name),*];
    };
}

pinned! {
    /// `vec4(exp(float(c)))`: `S32_TO_F32`, `FMA.f32` by log2(e), the
    /// `FEXP.f32` expansion, `FADD.f32 r0.h0`, then the splat.
    exp_int => "deqp_fexp2w32_exp_int";
    /// `vec4(d, d, d, exp(float(c)))`: the expansion first, the varying's
    /// load and narrowing, the `exp`'s narrowing, then `MKVEC.v2i16` of the
    /// lane and the `exp`.
    exp_int_lane => "deqp_fexp2w32_exp_int_lane";
    /// `vec4(exp2(float(c) * 1.5), d, d, 1.0)`: the expansion and its
    /// narrowing before the varying's load.
    exp2_intprod => "deqp_fexp2w32_exp2_intprod";
    /// `vec4(exp2(float(c)), d, d, 1.0)`: `LDEXP.f32 r0, 0x3F800000, u2.w0`.
    exp2_int => "deqp_fexp2w32_exp2_int";
}

/// `exp(float(c) * 0.5)`: the two constants folded into one.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by gaps_stay_at_their_refusal")]
fn exp_intprod() {
    mali_ref::assert_matches("deqp_fexp2w32_exp_intprod");
}

/// `random.exponential.fragment.43`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by gaps_stay_at_their_refusal")]
fn exponential_43() {
    mali_ref::assert_matches("deqp_fexp2w32_exponential_43");
}

/// `random.exponential.fragment.65`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by gaps_stay_at_their_refusal")]
fn exponential_65() {
    mali_ref::assert_matches("deqp_fexp2w32_exponential_65");
}

/// `random.exponential.fragment.68`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by gaps_stay_at_their_refusal")]
fn exponential_68() {
    mali_ref::assert_matches("deqp_fexp2w32_exponential_68");
}

/// Each reference the old walks refuse with the gap they stop at, past the
/// Fexp2 arm. The shader NIR path compiles them.
#[cfg(not(mali_snir))]
const GAPS: &[(&str, &str)] = &[
    /* `exp(float(c) * 0.5)`: Mesa folds the two constants into one,
     * first (`FMA.f32 r0, u2.w1, r0^` of 0.5 * log2(e)); the GLSL tree's
     * constant product refuses (glsl.rs, nc-arithk-glsl) */
    ("deqp_fexp2w32_exp_intprod", "a constant product in a shape"),
    /* the exp2 of a constant lane (fix-fs-constbuiltin); past it, the
     * int's float narrowed through gl_FragColor before an fp16 `exp`
     * (Mesa's `S32_TO_F32`, `FADD.f32 r0.h0`, `FMA.v2f16`) is not the
     * walk's fp32 product */
    ("deqp_fexp2w32_exponential_43", "a fragment shader operand of a form"),
    /* `exp(vec4(1.25, c, b, 4.5) - a)`: Mesa keeps the whole vector at
     * fp32 (uniform halves widened, `FADD.f32`, `FMA.f32` by log2(e)) */
    ("deqp_fexp2w32_exponential_55", "arithmetic other than"),
    /* the exp2 of a constant lane (fix-fs-constbuiltin); past it,
     * `sqrt(exp2(x))` is `exp2(0.5 * x)` at fp32 on every lane */
    ("deqp_fexp2w32_exponential_65", "a fragment shader operand of a form"),
    /* the exp2 of a constant lane (fix-fs-constbuiltin); past it, the
     * `exp2` of fp16 lanes beside an int's narrowed float */
    ("deqp_fexp2w32_exponential_68", "arithmetic other than"),
    /* `exp2(vec4(d, d * e.g, c, d * e.g))`: Mesa keeps the whole vector at
     * fp32 (`FMA.f32` of the varyings' words, `FEXP.f32` each, `LDEXP.f32`
     * of `c`) */
    ("deqp_fexp2w32_exponential_76", "a fragment shader operand of a form"),
];

/// Every `deqp_fexp2w32_*` reference compiles byte-equal (the pinned ones)
/// or is refused as a gap.
#[test]
fn references_compile_or_are_gaps() {
    mali_ref::assert_contract("deqp_fexp2w32_", LOWERED, &[]);
}

/// On the old walks each reference of [`GAPS`] is refused at its gap, or
/// compiles (an improvement, printed); no other refusal.
#[cfg(not(mali_snir))]
#[test]
fn gaps_stay_at_their_refusal() {
    let changed: Vec<String> = GAPS.iter().filter_map(|&(name, gap)| mali_ref::refusal_change(name, gap)).collect();
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}
