// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_cfold2_*` (plan #387, item
//! cfold-ref: the dEQP-GLES2 cases whose first refusal at the tip is
//! `MaliError::ConstantFold`, "a constant operation on or to a value that is
//! not a finite normal float"; see `docs/notes/mali-deqp-cfold2.md`). One
//! test per reference, named `<script shape>_<construct>`:
//!
//! - integer and boolean operations on constants in the vertex walk
//!   (`nir.rs:2166`, `:2253`): `zero_operand_icmp`, `zero_operand_inot`,
//!   `random_mixed_icmp`, `random_mixed_inot`, `random_mixed_f2i`,
//!   `const_other_inot`, `const_other_ior`, `const_other_iabs`,
//!   `const_call_other_bvec`, `const_call_other_ivec`,
//!   `const_call_transcendental_atan` (the `iand` of atan's sign);
//! - `log2` of a constant (`nir.rs:2253`): `const_call_transcendental_log2`,
//!   `const_call_transcendental_pow`;
//! - `rcp`/`rsq` of 0.0, an infinity Mesa clamps or folds away
//!   (`nir.rs:2274`, `:2214`): `zero_operand_rcp_inf`, `random_mixed_rcp_inf`,
//!   `random_mixed_rsq_inf`;
//! - a mediump `rcp` of a constant not exact in fp16 (`nir_fs.rs`
//!   `fold_rcp16`, CONST_RCP16): `zero_operand_rcp16`, `const_other_rcp16`,
//!   `random_mixed_rcp16`.
//!
//! The dEQP pairs are verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca018); the references
//! are `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! `const_other_ior` compiles byte-equal (the constrnd lowering's `ior` of
//! constants), and so do `random_mixed_f2i` (its constants fold, and its
//! mediump int uniform is the unitype lowering's) and `zero_operand_rcp_inf`
//! (the viewport transform's clamp of `1/w` of a constant zero w), and so do
//! `zero_operand_rcp16` and `const_other_rcp16` (plan #367 CONST_RCP16: the
//! 16-bit fold of the reciprocal of the rounded half);
//! `random_mixed_rcp_inf` and `random_mixed_rsq_inf` fold their constants and
//! refuse later. `random_mixed_rcp16` compiles since its `rcp` is dead and
//! left out of the walk (`nir_fs.rs` `ir_live`), byte-equal since plan #387
//! mali-train-3c (mixprec2 M2-1: the link's reads leave out a varying only
//! a replaced `gl_FragColor` store loads). Step A of the note (the
//! vertex walk's integer and boolean constants through `nir::fold_int`)
//! makes `const_call_other_bvec` and `const_call_other_ivec` byte-equal and
//! moves `zero_operand_inot`, `random_mixed_icmp`, `random_mixed_inot`,
//! `const_other_inot` and `const_other_iabs` to their next refusal;
//! `zero_operand_icmp` compiles and differs by the vertex walk's fp32
//! mediump sums ([`DIFFERS`]); `const_call_transcendental_log2`, `_pow`
//! and `_atan` are byte-equal since the fragment walk folds a libm call of
//! constants once at fp32, as the GLSL front end does (`nir_fs.rs`
//! `libm_call` and the `atan_sign` arm; `docs/notes/mali-deqp-constop.md`,
//! "The libm calls of constants"). What is said above of the refusals and of
//! `zero_operand_icmp` is the old walks' (`mali-old-walks`): the shader NIR
//! path, the default, gives Mesa's words for [`SNIR_LOWERED`] too. A lowering
//! that makes one byte-equal on both removes its `ignore` and adds the name to
//! `MATCHED` in the same commit.
//! `contract` checks every `deqp_cfold2_*` reference on disk
//! (`mali_ref::assert_contract`): each of `MATCHED` stays byte-equal, each
//! of `DIFFERS` keeps compiling, and every other one compiles or is refused
//! as a gap, never a back-end defect or a panic.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_cfold2::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// `log2(float(100.0))`: the GLSL front end's `log2f` of the constant
/// (`nir_fs.rs` `libm_call`), the compare against the uniform left.
#[test]
fn cfold2_const_call_transcendental_log2() {
    mali_ref::assert_matches("deqp_cfold2_const_call_transcendental_log2");
}

/// `pow(1.7, 3.5)`: one `powf` (0x40ccfc0f), not our expansion's `exp2`,
/// `fmul` and `log2` folded op by op (0x40ccfc0e).
#[test]
fn cfold2_const_call_transcendental_pow() {
    mali_ref::assert_matches("deqp_cfold2_const_call_transcendental_pow");
}

/// `atan(2.0)`: `atanf` at the sign fix-up (0x3f8db70d), not the
/// polynomial folded op by op (0x3f8db716).
#[test]
fn cfold2_const_call_transcendental_atan() {
    mali_ref::assert_matches("deqp_cfold2_const_call_transcendental_atan");
}

/// The unrolled counter's compares fold and the selects of `arr[i]` with
/// them (step A, nir.rs `fold_int_alu`): the program is the products and
/// sums, 29 words against Mesa's 30, because Mesa adds the mediump lanes at
/// fp16 and the vertex walk at fp32 (the compiled audit's cause V1, which
/// the same shader with the loop written out already had).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn cfold2_zero_operand_icmp() {
    mali_ref::assert_matches("deqp_cfold2_zero_operand_icmp");
}

/// Its counter's `inot` folds (step A): a constant product is next.
#[test]
fn cfold2_zero_operand_inot() {
    mali_ref::assert_matches("deqp_cfold2_zero_operand_inot");
}

/// Its constant lanes' `ieq` folds (step A), and the `if` of the folded
/// condition is its taken side (cfdead.rs).
#[test]
fn cfold2_random_mixed_icmp() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_icmp");
}

/// Its `inot` of a constant false folds (step A): vertex arithmetic is next.
#[test]
fn cfold2_random_mixed_inot() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_inot");
}

/// Its unrolled write loop's counter folds (step A), the vertex chain is
/// Mesa's (nir/chain16.rs), and the fragment shader's `res += var[i]` of
/// whole-slot vec4 elements converts each element at its load, both
/// `V2F32_TO_V2F16` before the sum's two `FADD.v2f16` (plan #494
/// fix-fs-cfold-chain16, nir_fs/conversions.rs `element_alone`):
/// byte-equal.
#[test]
fn cfold2_const_other_inot() {
    mali_ref::assert_matches("deqp_cfold2_const_other_inot");
}

/// `5-1 + 2*3 - 9/3` folds in the vertex shader (step A; the quotient in
/// `vs_idiv`), and the fragment shader's `isOk(float, int)` compare of the
/// folded constant is `FCMP_AND.f32` with it in opposite places: byte-equal.
#[test]
fn cfold2_const_other_iabs() {
    mali_ref::assert_matches("deqp_cfold2_const_other_iabs");
}

/// `equal(bvec2(true), bvec2(false)).y` folds in the vertex shader (step A),
/// and the fragment shader's `false == ref_out0` is the select with its arms
/// swapped (`nir_fs.rs` `int_lane`, `float(!b)`): byte-equal.
#[test]
fn cfold2_const_call_other_bvec() {
    mali_ref::assert_matches("deqp_cfold2_const_call_other_bvec");
}

/// The same for `equal(ivec2, ivec2)`: byte-equal.
#[test]
fn cfold2_const_call_other_ivec() {
    mali_ref::assert_matches("deqp_cfold2_const_call_other_ivec");
}

/// `(!false || false) && (true ^^ false)`: the `ior` of constants folds (nir.rs
/// `fold_int_const`), byte-equal.
#[test]
fn cfold2_const_other_ior() {
    mali_ref::assert_matches("deqp_cfold2_const_other_ior");
}

/// Its constant operation folds (the vertex walk's fold of constant lanes,
/// `fold::fold_float`), and its mediump int uniform is lowered: byte-equal.
#[test]
fn cfold2_random_mixed_f2i() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_f2i");
}

/// Its `rcp` of 0.0 is IEEE's infinity, which the select of the front end's
/// `atan` drops (nir.rs `Nir::alu`): a fused multiply-add is next.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn cfold2_random_mixed_rcp_inf() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_rcp_inf");
}

/// Its constant operations fold now: fragment arithmetic is next.
#[test]
fn cfold2_random_mixed_rsq_inf() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_rsq_inf");
}

/// dEQP's smallest vertex shader, `gl_Position = vec4(0.0)`: the viewport
/// transform's `frcp` of the zero w is +inf, clamped to 2^15 (issue #11328).
#[test]
fn cfold2_zero_operand_rcp_inf() {
    mali_ref::assert_matches("deqp_cfold2_zero_operand_rcp_inf");
}

/// A mediump `mat3 / mat3` of constants: each `rcp` of a constant not exact
/// in fp16 is NIR's 16-bit fold of the rounded half (CONST_RCP16,
/// docs/notes/mali-const-rcp16.md), the colour a constant: byte-equal.
#[test]
fn cfold2_zero_operand_rcp16() {
    mali_ref::assert_matches("deqp_cfold2_zero_operand_rcp16");
}

/// A mediump `mat2 / mat2` of constants, `fmul(a, frcp(b))` at fp16 with
/// each op rounded: lanes `bccd 4100 37fe 3c00` (CONST_RCP16): byte-equal.
#[test]
fn cfold2_const_other_rcp16() {
    mali_ref::assert_matches("deqp_cfold2_const_other_rcp16");
}

/// Its `rcp` is dead and left out of the walk (`nir_fs.rs` `ir_live`), and
/// the vertex program stores no varying only a replaced `gl_FragColor`
/// store loads (`nir_fs.rs` `live_values`).
#[test]
fn cfold2_random_mixed_rcp16() {
    mali_ref::assert_matches("deqp_cfold2_random_mixed_rcp16");
}

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &[
    "deqp_cfold2_const_call_other_bvec",
    "deqp_cfold2_const_call_other_ivec",
    "deqp_cfold2_const_other_ior",
    "deqp_cfold2_random_mixed_f2i",
    "deqp_cfold2_zero_operand_rcp_inf",
    "deqp_cfold2_zero_operand_rcp16",
    "deqp_cfold2_const_other_rcp16",
    "deqp_cfold2_random_mixed_rcp16",
    /* plan #377 item lower-intval-fs-rest: `isOk`'s crossed constant */
    "deqp_cfold2_const_other_iabs",
    /* the libm calls of constants, folded once at fp32 (`libm_call`) */
    "deqp_cfold2_const_call_transcendental_log2",
    "deqp_cfold2_const_call_transcendental_pow",
    "deqp_cfold2_const_call_transcendental_atan",
    /* plan #387 mali-train-4, cf-dead (cfdead.rs) */
    "deqp_cfold2_random_mixed_icmp",
    /* plan #494 fix-fs-cfold-chain16: a vec4 array element alone in its
     * slot is converted at its load (nir_fs/conversions.rs) */
    "deqp_cfold2_const_other_inot",
];

/// The references that compile with other words than Mesa's on the old walks:
/// `zero_operand_icmp` adds its mediump lanes at fp32 where Mesa narrows
/// them to fp16 (the compiled audit's cause V1).
const DIFFERS: &[&str] = &["deqp_cfold2_zero_operand_icmp"];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &["deqp_cfold2_zero_operand_icmp", "deqp_cfold2_random_mixed_rcp_inf"];

/// The contract of every `deqp_cfold2_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let lowered = [MATCHED, snir].concat();
    let differs: Vec<&str> = DIFFERS.iter().copied().filter(|n| !snir.contains(n)).collect();
    mali_ref::assert_contract("deqp_cfold2_", &lowered, &differs);
}
