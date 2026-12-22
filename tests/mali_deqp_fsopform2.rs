// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//!
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fsopform2_*` (plan #435, items
//! fsopform2-refs and fsopform2-lower): the fragment operand forms the
//! operand-form gate (`MaliError::FsOperandForm`, nir_fs/selection.rs)
//! refused for T6 dEQP-GLES2 cases at aade38ae4, one reference per
//! (form, place) the gate reported first. Each pair is the first program
//! the case's `.qpa` logs, drawn with `tools/mali/deqp_ref.sh` and
//! `--uniform-values`; `tests/mali_ref` does the compare.
//!
//! A reference the compiler refuses is `#[ignore]`d and listed in
//! [`STAYS_REFUSED`]: with the gate open each of those compiles to other
//! words than Mesa's (measured at 09e7a434), so the gate must keep
//! refusing it (`stays_refused`). `contract` checks every
//! `deqp_fsopform2_*` reference on disk (`mali_ref::assert_contract`): each
//! of [`LOWERED`] stays byte-equal, every other one compiles or is refused
//! as a gap. The step that lowers one moves it from [`STAYS_REFUSED`] to
//! [`LOWERED`] and drops its `#[ignore]`.
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) the program of each of [`SNIR_LOWERED`] is byte-equal
//! too: its test runs, `contract` keeps it byte-equal and `stays_refused`
//! leaves it out.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsopform2
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal, without the `deqp_fsopform2_`
/// prefix.
const LOWERED: &[&str] = &["mk_adda", "abs_fmaa", "mk_negsrc", "splat_adda", "op_addb"];

/// The references that differ from Mesa with the gate open, and what
/// differs (the steps after fsopform2-lower own them).
const STAYS_REFUSED: &[&str] = &[
    /* the link's constant `c` times `d + K`: Mesa folds the fneg into the
     * constant pair and adds `d` to an `IADD_IMM` constant; ours keeps a
     * `.neg` modifier and an `FADD_IMM` (`Const@NegSrc`) */
    "const_negsrc",
    /* `u_in0 / u_in1` of lowp mat4s: 42 words against Mesa's 33
     * (`Mk@FmaB`) */
    "mk_fmab",
    /* `v_mat4 * v_coords`: the same 31 words, the loads and sums in
     * another order (`Mk@MulB`) */
    "mk_mulb",
    /* a negated product as an FMA's addend: the constant pairs in another
     * FAU order and sign (`Neg@FmaC`) */
    "neg_fmac",
    /* a constant `mat2` minus a lane: 13 words against Mesa's 11
     * (`Splat@NegSrc`) */
    "splat_negsrc",
];

/// The references of [`STAYS_REFUSED`] that the shader NIR path
/// (`mali-shader-nir`) compiles byte-equal to Mesa's.
const SNIR_LOWERED: &[&str] = &["mk_fmab", "neg_fmac", "const_negsrc", "mk_mulb", "splat_negsrc"];

/// [`LOWERED`], and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(feature = "mali-shader-nir") {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// What every `MaliError::FsOperandForm` refusal says.
const OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws";

/// `shaders.matrix.post_decrement.dynamic_lowp_mat4_fragment`:
/// `vec4(Σres, 1.0) + vec4(Σtmp, 0.0)` of `res = tmp--` (production
/// `Mk@AddA`): each colour word the sum of two `vec2`s of one-lane sums,
/// the second word the lane beside the constant plus the other lane
/// zero-extended.
#[test]
fn mk_adda() {
    mali_ref::assert_matches("deqp_fsopform2_mk_adda");
}

/// `common_functions.abs.lowp_vec3_fragment`: `abs(v_in0.zxy)`, the fabs
/// of z alone and of the (x, y) pair, then the `vec2`s of their halves
/// (plan #494 fix-c1-fomods, `nir_fs/fo_mods.rs`).
#[test]
fn abs_fmaa() {
    mali_ref::assert_matches("deqp_fsopform2_abs_fmaa");
}

#[test]
#[ignore = "refused: operand form; pinned by stays_refused"]
fn const_negsrc() {
    mali_ref::assert_matches("deqp_fsopform2_const_negsrc");
}

#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused: operand form; pinned by stays_refused")]
fn mk_fmab() {
    mali_ref::assert_matches("deqp_fsopform2_mk_fmab");
}

#[test]
#[ignore = "refused: operand form; pinned by stays_refused"]
fn mk_mulb() {
    mali_ref::assert_matches("deqp_fsopform2_mk_mulb");
}

/// `unary_operator.minus.lowp_vec3_fragment`: `-v_in0.zxy`, the pairs
/// multiplied by constant pairs of ±1.0 (Mesa's late `vec2(fneg a, b)`
/// rule; plan #494 fix-c1-fomods).
#[test]
fn mk_negsrc() {
    mali_ref::assert_matches("deqp_fsopform2_mk_negsrc");
}

#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused: operand form; pinned by stays_refused")]
fn neg_fmac() {
    mali_ref::assert_matches("deqp_fsopform2_neg_fmac");
}

/// `matrix.mul.uniform_lowp_mat3_mat3_fragment`: `u_in0 * u_in1` of lowp
/// mat3s, the column sums as Mesa's late "DPH" chains of `FMA.v2f16`
/// (plan #494 fix-s3b-cf6m, `nir_fs/cf6m_pairs.rs`).
#[test]
fn op_addb() {
    mali_ref::assert_matches("deqp_fsopform2_op_addb");
}

/// `binary_operator.sub.lowp_float_vec3_fragment`: `in0 - v_in1.yzx`, the
/// pair times (1.0, -1.0), then the fused `FMA` by (-1.0, 1.0) plus `in0`
/// (plan #494 fix-c1-fomods).
#[test]
fn splat_adda() {
    mali_ref::assert_matches("deqp_fsopform2_splat_adda");
}

#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "refused: operand form; pinned by stays_refused")]
fn splat_negsrc() {
    mali_ref::assert_matches("deqp_fsopform2_splat_negsrc");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fsopform2_", &lowered(), &[]);
}

/// Each of [`STAYS_REFUSED`] is held back: an admission that lets one
/// through compiles other words than Mesa's, which fails
/// (`mali_ref::held_change`). Refused as a gap, it passes (another gap
/// than the operand form's is printed); admitted byte-equal to its
/// reference, it passes and is printed, and the change that makes it moves
/// it to [`LOWERED`]. With the shader NIR path, those of [`SNIR_LOWERED`]
/// are its, byte-equal.
#[test]
fn stays_refused() {
    let snir = if cfg!(feature = "mali-shader-nir") { SNIR_LOWERED } else { &[] };
    let mut bad = Vec::new();
    for n in STAYS_REFUSED.iter().filter(|n| !snir.contains(n)) {
        bad.extend(mali_ref::held_change(&format!("deqp_fsopform2_{n}"), OPERAND_FORM));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
