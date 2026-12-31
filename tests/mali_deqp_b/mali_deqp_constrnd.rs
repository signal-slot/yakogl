// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_constrnd_*` (plan #377, the dEQP
//! shape constop/random_mixed: `shaders.random.*` cases whose first refusal
//! is 'a constant operation on or to a value that is not a finite normal
//! float'; see `docs/notes/mali-deqp-constop.md` and
//! `tools/mali/testdata/deqp_shapes/index.tsv`). One test per reference. A
//! reference the compiler still refuses is `#[ignore]`d; the lowering removes
//! the ignore. `contract` checks every `deqp_constrnd_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`DIFFERS`] keeps compiling, and
//! every other one compiles or is refused as a gap, never a back-end defect
//! or a panic.
//!
//! Every pair is a dEQP-GLES2 `shaders.random.*` program verbatim (VK-GL-CTS
//! 93bca01's rsg generator at the case's parameters and seed). At 0f0b1ec9,
//! 52 of the 1,900 random programs have this refusal first, all but two of
//! them in the vertex shader (highp, `nir.rs`'s fold of constants). Reduced
//! line by line, they fall into four sub-shapes, one reference each:
//!
//! * `sqrt_zero_vs` (`exponential.vertex.99`) and `atan_zero_lanes_vs`
//!   (`trigonometric.vertex.87`): 22 cases. `sqrt`, `atan` or `exp` of a
//!   constant 0 (a `0`, `false` or `0.0` lane, or a sum that is 0); the
//!   lowering's reciprocal of 0.0 is an infinity.
//! * `int_bits_vs` (`conditionals.vertex.8`): 24 cases. Integer and boolean
//!   constants (`int(1) * 1 == int(int(1.0))`, `ivec ==`, `true`) whose
//!   bits, read as a float, are a subnormal or a NaN.
//! * `lod_const_vs` (`texture.vertex.8`): 4 cases. A constant level of
//!   detail (`textureCubeLod(a, d, 6.5)`, `texture2DLod(a, c, float(b))`).
//! * `atan_const_vs` (`all_features.vertex.95`): 2 cases. `atan` of non-zero
//!   constants, and `sqrt` of a negative constant (a NaN).
//!
//! `rnd_fragment43` is the shape's example in `deqp_shapes`
//! (`all_features.fragment.43`). Its constant fold now compiles, and its
//! first refusal is #367's fragment ARITH.
//!
//! The lowering (nir.rs: the vertex walk's fold of constant lanes, `sqrt`
//! and `ffma` of constants, `frcp(0.0)` as IEEE's infinity, an `if` of a
//! constant condition taken inline, the explicit level's `f2i16` of a
//! constant) makes `lod_const_vs` byte-equal, and `atan_zero_lanes_vs`
//! with the unitype lowering of its mediump int uniform; `atan_const_vs`
//! folds its constants and refuses later. `sqrt_zero_vs` folds its
//! `log2(35.625)` as the front end's libm call (lower-vs-constfold-transc)
//! and is byte-equal since the vertex walk rewrites `sqrt(exp2(a))` to
//! `exp2(0.5 * a)` as Mesa does, the half folded into `exp`'s constant
//! factor and put first. `int_bits_vs` folds
//! its int and bool compares of constants too (ConstantFold step A, nir.rs
//! `fold_int_alu`) and refuses by name at its `f + e` of a select of two
//! constants, which Mesa's algebraic rules distribute into the select
//! (`CSEL.u32.eq` of two FAU floats) and the vertex walk does not.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default Mali build) the
//! references of [`SNIR_LOWERED`] compile byte-equal to Mesa's: their tests
//! run there and `contract` keeps them byte-equal. What this file says of
//! them as refused or as compiling to other words is the old walks'
//! (`mali-old-walks`), which the ignores and lists under
//! `cfg(not(mali_snir))` hold.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_constrnd::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn constrnd_rnd_fragment43() {
    mali_ref::assert_matches("deqp_constrnd_rnd_fragment43");
}

#[test]
fn constrnd_sqrt_zero_vs() {
    mali_ref::assert_matches("deqp_constrnd_sqrt_zero_vs");
}

/// The vertex half of `constrnd_sqrtexp2_gen` is done (lower-constrnd-sqrtgen-vs,
/// select.rs `lone_uniform`: the store's move of a lone one-lane uniform is
/// made where Mesa leaves it, ahead of the arithmetic): both vertex programs
/// and the secondary offset are byte-equal. On the old walks only the fragment
/// stage differs.
#[test]
fn constrnd_sqrtexp2_gen_vs() {
    let r = mali_ref::Reference::load("deqp_constrnd_sqrtexp2_gen");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).expect("the pair compiles");
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "the vertex stage differs:\n{}", d.join("\n"));
}

#[test]
#[cfg_attr(
    not(mali_snir),
    ignore = "old walks: differs: fs.fragment (the vertex half is done; ours narrows the highp varying word by word with FADD.f32 r.h0, 0x0.neg and MKVEC, Mesa in pairs of adjacent words with V2F32_TO_V2F16 then a vec4 of the halves; lower-constrnd-sqrtgen-fs)"
)]
fn constrnd_sqrtexp2_gen() {
    mali_ref::assert_matches("deqp_constrnd_sqrtexp2_gen");
}

#[test]
fn constrnd_atan_zero_lanes_vs() {
    mali_ref::assert_matches("deqp_constrnd_atan_zero_lanes_vs");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn constrnd_int_bits_vs() {
    mali_ref::assert_matches("deqp_constrnd_int_bits_vs");
}

#[test]
#[cfg_attr(
    feature = "report-es2",
    ignore = "a build that reports ES 2.0 compiles this program's vertex stage with the sampler handle and the folded level in other FAU words than the reference's (its varying one word longer); the ES 3.0 build is byte-equal, which its row runs"
)]
fn constrnd_lod_const_vs() {
    mali_ref::assert_matches("deqp_constrnd_lod_const_vs");
}

#[test]
fn constrnd_atan_const_vs() {
    mali_ref::assert_matches("deqp_constrnd_atan_const_vs");
}

/// The references listed byte-equal on every path: none (their tests run).
const LOWERED: &[&str] = &[];

/// The references that compile and differ from their reference on the old
/// walks.
const DIFFERS: &[&str] = &["deqp_constrnd_sqrtexp2_gen"];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_LOWERED: &[&str] =
    &["deqp_constrnd_int_bits_vs", "deqp_constrnd_rnd_fragment43", "deqp_constrnd_sqrtexp2_gen"];

/// [`LOWERED`], and [`SNIR_LOWERED`] on the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// `list` without the references of [`SNIR_LOWERED`] when the shader NIR path is
/// in the product: the old walks' verdicts.
fn old_walks_only(list: &[&'static str]) -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    list.iter().copied().filter(|n| !snir.contains(n)).collect()
}

/// The contract of every `deqp_constrnd_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_constrnd_", &lowered(), &old_walks_only(DIFFERS));
}
