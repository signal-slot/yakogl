// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_arith_*` (plan #387, item
//! `arith-ref`, `docs/notes/mali-deqp-arith.md`), one test per reference.
//! `tests/mali_ref` does the compare.
//!
//! The 144 references are the dEQP-GLES2 shapes whose first compile refusal
//! at the tip (`9ac31f30`) is one of the three texts of the ARITH family
//! ([`ARITH`], [`OPERAND`], [`CHAIN`]): each is one case's shader pair as dEQP
//! writes it (the first case of its shape, stage and precision, the scalar
//! `float` one where the shape has one), drawn with
//! `tools/mali/drm_shim_ref.sh` through `tools/mali/deqp_ref.sh --instrument
//! shim` (Mesa 26.2.1, `--uniform-values`). A reference the compiler
//! refuses is `#[ignore]`d. `contract` checks every `deqp_arith_*` reference
//! on disk (`mali_ref::assert_contract`): each of [`LOWERED`] stays
//! byte-equal, each of [`DIFFERS`] keeps compiling, and every other one
//! compiles or is refused as a gap, never a back-end defect or a panic. The
//! lowering that lifts a reference moves it to [`LOWERED`] (or [`DIFFERS`])
//! and un-ignores its test in the same commit; the
//! `deqp_arith_<shape>_<stage>_<precision>` names, the case counts of each
//! shape (HOST-ONLY) and the order of the lowering steps are in the note.
//!
//! The references of [`SNIR_LOWERED`] are byte-equal on the shader NIR path
//! (`cfg(mali_snir)`, the default) alone: their tests are ignored on the old
//! walks (`mali-old-walks`), and `contract` holds them byte-equal on the path.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_a mali_deqp_arith::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;
use yakogl::shaderc::online::reflect::builtin_constant;

/// The references the lowering made byte-equal, without the `deqp_arith_`
/// prefix: each has a byte-compare test below.
const LOWERED: &[&str] = &[
    /* plan #494 attrloc-refusal, fsopform step FO5: a varying's swapped pair as a
     * colour word (`attribute_location.bind.vec2`'s `vec4(a_0.xy, a_0.yx)`:
     * `IADD.v2u16 r1, r0.h10, 0x0`, nir_fs.rs `select`'s output words) */
    "other_storeoutput_fs_none",
    "matrix_div_fs_highp",
    /* arith step 1a: `1.0 / x` of a mediump varying or uniform lane
     * (`FRCP.f16`), `mod`'s floor of the quotient */
    "matrix_div_fs_mediump",
    "op_binary_div_assign_fs_mediump",
    "op_binary_div_fs_mediump",
    "op_common_mod_fs_mediump",
    "constexpr_fceil_vs_highp",
    "constexpr_fsign_vs_highp",
    /* plan #494 fix-fs-ffma2: a constant matrix plus or minus a highp
     * float, its columns summed: the zero lanes folded once the sums are
     * scalar, `fadd(a, fadd(a, b))` as `ffma(a, 2.0, b)` and `a + a + a + a`
     * as `fmul(a, 4.0)` (nir_fs/fold.rs `Fs::scalar_sums`) */
    "matrix_storeout_fs_highp",
    /* plan #377 lower-vs-constfold-transc: the vertex walk folds a
     * constant `log2` / `exp2` with the front end's libm call
     * (`nir_fs::libm_call`), as the fragment walk does */
    "constexpr_fexp2_vs_highp",
    "constexpr_flog2_vs_highp",
    /* plan #494 fix-vs-sum16: a mediump vertex sum of attribute lanes at
     * 16 bits, the attribute narrowed in pairs (alu16.rs `vs_attr_sum16`;
     * `shaders.functions.misc.multi_arg_float_vertex`) */
    "other_x_vs_mediump",
    /* arith step 3: floor, ceil, sign of a mediump varying lane, float `!=`
     * of varying lanes (fp32 at either precision) */
    "op_binary_not_equal_fs_highp",
    "op_binary_not_equal_fs_mediump",
    "op_common_ceil_fs_mediump",
    "op_common_floor_fs_mediump",
    "op_common_sign_fs_mediump",
    "op_float_notequal_fs_highp",
    "op_float_notequal_fs_mediump",
    /* arith step 4a: min, max, clamp of mediump varying lanes */
    "op_common_clamp_fs_mediump",
    "op_common_max_fs_mediump",
    "op_common_min_fs_mediump",
    /* plan #387 item fclane-lower-1: a highp varying's arithmetic kept fp32
     * in a mediump shader and narrowed where `color` takes it (nir_fs.rs
     * `Fs::hp32`): `/`, ceil, floor, min, max, clamp of highp lanes (53
     * cases of the note's buckets) */
    "op_binary_div_assign_fs_highp",
    "op_binary_div_fs_highp",
    "op_common_ceil_fs_highp",
    "op_common_clamp_fs_highp",
    "op_common_floor_fs_highp",
    "op_common_max_fs_highp",
    "op_common_min_fs_highp",
    /* arith step 2: highp vertex `ceil` (`FROUND.f32.rtp`), `sign` (two
     * `FCMP_OR.f32.lt.f1` and an `FADD.f32`), `min`, `max`, `clamp` of two
     * computed operands (`FMAX.f32`, `FMIN.f32`), each narrowed where the
     * mediump `color` takes it */
    "op_common_ceil_vs_highp",
    "op_common_clamp_vs_highp",
    "op_common_max_vs_highp",
    "op_common_min_vs_highp",
    "op_common_sign_vs_highp",
    /* plan #494 fix-c1-vceilsign: mediump vertex `ceil` and `sign`, Mesa's
     * `FROUND.v2f16.rtp` and `FCMP_OR.v2f16.lt.f1` pair (nir/ceilsign16.rs
     * `vs_ceilsign16`, tests/mali_c1_vceilsign.rs) */
    "op_common_ceil_vs_mediump",
    "op_common_sign_vs_mediump",
    /* plan #494 fix-c1-vminmax: mediump vertex `min`, `max`, `clamp` of two
     * computed scalars, Mesa's `FMAX.v2f16` / `FMIN.v2f16` of the narrowed
     * halves (nir/div_clamp.rs `vs_minmax16`, tests/mali_c1_vminmax.rs) */
    "op_common_clamp_vs_mediump",
    "op_common_max_vs_mediump",
    "op_common_min_vs_mediump",
    /* arith step 1b: `sin`, `cos`, `log2` of a mediump varying's lane, the
     * fp32 kernel on the load's own word and the result narrowed; `tan`'s
     * shared reduction and tables; `log`'s fp16 product after the
     * narrowing; `pow` of two varyings' lanes */
    "op_angle_cos_fs_mediump",
    "op_angle_sin_fs_mediump",
    "op_angle_tan_fs_mediump",
    "op_exponential_log2_fs_mediump",
    "op_exponential_log_fs_mediump",
    "op_exponential_pow_fs_mediump",
    /* plan #402 lower-mixprec-old: the same of a highp varying's lanes in
     * a mediump shader, operations of the highp island (nir_fs/fold.rs
     * `hp32_op`): the fp32 kernel on the load's word, narrowed where the
     * mediump variable takes it; `pow` the island's `exp2` of
     * `log2(a) * y` (`Fs::hp_pow32_of`) */
    "op_angle_cos_fs_highp",
    "op_angle_sin_fs_highp",
    "op_angle_tan_fs_highp",
    "op_exponential_log2_fs_highp",
    "op_exponential_log_fs_highp",
    "op_exponential_pow_fs_highp",
    /* arith step 2, the kernels: vertex `sin`, `cos`, `log2`, `exp2` and
     * `pow` at fp32 (the mediump references' words are the highp ones'),
     * highp `tan` (shared reduction and tables), `exp`, `log` */
    "op_angle_cos_vs_highp",
    "op_angle_cos_vs_mediump",
    "op_angle_sin_vs_highp",
    "op_angle_sin_vs_mediump",
    "op_angle_tan_vs_highp",
    "op_exponential_exp2_vs_highp",
    "op_exponential_exp2_vs_mediump",
    "op_exponential_exp_vs_highp",
    "op_exponential_log2_vs_highp",
    "op_exponential_log2_vs_mediump",
    "op_exponential_log_vs_highp",
    "op_exponential_pow_vs_highp",
    "op_exponential_pow_vs_mediump",
    "random_fexp2_vs_none",
    /* smoothstep of mediump varying lanes: `x - e0` and its loads before
     * `e1`'s (nir_fs.rs `swapped_compares`), `1.0 / (e1 - e0)` one
     * `FRCP.f16` of the computed lane */
    "op_common_smoothstep_fs_mediump",
    /* a libm call of a constant in a highp fragment shader, folded once at
     * fp32 as the GLSL front end does (`nir_fs.rs` `libm_call`; 8 cases of
     * shaders.constant_expressions.builtin_functions.exponential
     * .exp2_float_fragment) */
    "constexpr_fexp2_fs_highp",
    /* plan #387 mali-train-4, cf-dead (cfdead.rs): `all(bvec)` of a
     * constant in an `if` whose condition folds */
    "other_ball_vs_none",
    /* plan #387 mali-train-5a, step FC-R1: the lanes of a product of unaligned
     * varying lanes each alone (nir_fs.rs `split_product`) */
    "op_binary_mul_assign_fs_mediump",
    /* plan #387 mali-train-5a, step FC-R2: the lanes of a vector operation on
     * a swizzled varying paired as nir_opt_vectorize pairs them (nir_fs.rs
     * `vector_mates`) */
    "op_binary_add_assign_fs_mediump",
    "op_binary_add_fs_mediump",
    "op_binary_mul_fs_mediump",
    "op_binary_sub_assign_fs_mediump",
    "op_unary_incdec_fs_mediump",
    /* plan #402 lower-fraglane: `mod` of highp lanes in a mediump shader,
     * its `ffma` taken into the highp island with the negation on the
     * first factor (`FMA.f32 r0, r1^.neg, r2^, r0^`, nir_fs.rs
     * `walk_nodes`) */
    "op_common_mod_fs_highp",
    /* plan #494 fix-fs-constbuiltin: a `sign` of constant lanes folds as
     * Mesa does (nir_fs/fold.rs `sign_consts`; this pair's `atan(float(
     * int(-1.0)))`, whose fp32 expansion's highp `sign` reads the constant) */
    "random_flog2_fs_mediump",
    /* byte-equal on both paths: constant `sin` / `cos`, `asin`, `acos` */
    "constexpr_fcos_fs_highp",
    "constexpr_fsin_fs_highp",
    "op_angle_acos_fs_highp",
    "op_angle_acos_fs_mediump",
    "op_angle_asin_fs_highp",
    "op_angle_asin_fs_mediump",
    "other_fsin_fs_none",
];

/// The references that compile with other words than Mesa's:
/// `uniform_api_bool_compare_vs_none` on the old walks only (a 32-bit
/// boolean's float times a varying's lane since plan #402 lower-fsunif-rest:
/// ours a 32-bit `CSEL.u32` narrowed at the store, Mesa's the narrowed lane
/// in one `MUX.v2i16`).
const DIFFERS: &[&str] = &["uniform_api_bool_compare_vs_none"];

/// The references only the shader NIR path (`cfg(mali_snir)`, the default
/// Mali build) compiles byte-equal; on the old walks (`mali-old-walks`) their
/// tests are ignored.
const SNIR_LOWERED: &[&str] = &[
    "constexpr_ball_fs_highp",
    "constexpr_ball_vs_highp",
    "constexpr_bany_fs_highp",
    "constexpr_bany_vs_highp",
    "indexing_dynamic_select_fs_none",
    "matrix_storeout_fs_mediump",
    "op_angle_atan2_fs_highp",
    "op_angle_atan2_fs_mediump",
    "op_angle_atan_fs_highp",
    "op_angle_atan_fs_mediump",
    "op_binary_equal_vs_none",
    "op_binary_not_equal_vs_none",
    "op_exponential_exp2_fs_highp",
    "op_geometric_cross_fs_mediump",
    "op_geometric_faceforward_fs_highp",
    "op_geometric_reflect_fs_highp",
    "op_geometric_refract_fs_highp",
    "op_geometric_refract_fs_mediump",
    "other_bany_vs_none",
    "other_bcsel_fs_mediump",
    "other_bcsel_fs_none",
    "other_fmax_vs_mediump",
    "other_frcp_fs_none",
    "other_storeoutput_fs_mediump",
    "random_bany_vs_none",
    "random_fcos_fs_mediump",
    "random_fexp2_fs_mediump",
    "random_flog2_vs_none",
    "random_fne_fs_mediump",
    "random_frcp_fs_mediump",
    "random_fsin_fs_mediump",
    "random_fsqrt_fs_mediump",
    "uniform_api_bool_compare_vs_none",
];

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn constexpr_ball_fs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_ball_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn constexpr_ball_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_ball_vs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn constexpr_bany_fs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_bany_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn constexpr_bany_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_bany_vs_highp");
}

#[test]
fn constexpr_fceil_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fceil_vs_highp");
}

#[test]
fn constexpr_fcos_fs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fcos_fs_highp");
}

#[test]
fn constexpr_fcos_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fcos_vs_highp");
}

/// `exp2(float(6.7))` folded once by the GLSL front end's `exp2f`
/// (`nir_fs.rs` `libm_call`): byte-equal.
#[test]
fn constexpr_fexp2_fs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fexp2_fs_highp");
}

#[test]
fn constexpr_fexp2_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fexp2_vs_highp");
}

#[test]
fn constexpr_flog2_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_flog2_vs_highp");
}

#[test]
fn constexpr_fsign_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fsign_vs_highp");
}

#[test]
fn constexpr_fsin_fs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fsin_fs_highp");
}

#[test]
fn constexpr_fsin_vs_highp() {
    mali_ref::assert_matches("deqp_arith_constexpr_fsin_vs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn indexing_dynamic_select_fs_none() {
    mali_ref::assert_matches("deqp_arith_indexing_dynamic_select_fs_none");
}

#[test]
fn isok_int_round_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_isok_int_round_fs_mediump");
}

#[test]
fn matrix_div_fs_highp() {
    mali_ref::assert_matches("deqp_arith_matrix_div_fs_highp");
}

#[test]
fn matrix_div_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_matrix_div_fs_mediump");
}

#[test]
fn matrix_storeout_fs_highp() {
    mali_ref::assert_matches("deqp_arith_matrix_storeout_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn matrix_storeout_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_matrix_storeout_fs_mediump");
}

#[test]
fn op_angle_acos_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_acos_fs_highp");
}

#[test]
fn op_angle_acos_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_acos_fs_mediump");
}

#[test]
fn op_angle_asin_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_asin_fs_highp");
}

#[test]
fn op_angle_asin_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_asin_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_angle_atan2_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_atan2_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_angle_atan2_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_atan2_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_angle_atan_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_atan_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_angle_atan_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_atan_fs_mediump");
}

#[test]
fn op_angle_cos_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_cos_fs_highp");
}

#[test]
fn op_angle_cos_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_cos_fs_mediump");
}

#[test]
fn op_angle_cos_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_cos_vs_highp");
}

#[test]
fn op_angle_cos_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_cos_vs_mediump");
}

#[test]
fn op_angle_sin_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_sin_fs_highp");
}

#[test]
fn op_angle_sin_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_sin_fs_mediump");
}

#[test]
fn op_angle_sin_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_sin_vs_highp");
}

#[test]
fn op_angle_sin_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_sin_vs_mediump");
}

#[test]
fn op_angle_tan_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_tan_fs_highp");
}

#[test]
fn op_angle_tan_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_tan_fs_mediump");
}

#[test]
fn op_angle_tan_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_angle_tan_vs_highp");
}

#[test]
fn op_angle_tan_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_angle_tan_vs_mediump");
}

#[test]
fn op_binary_add_assign_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_add_assign_fs_mediump");
}

#[test]
fn op_binary_add_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_add_fs_mediump");
}

#[test]
fn op_binary_div_assign_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_binary_div_assign_fs_highp");
}

#[test]
fn op_binary_div_assign_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_div_assign_fs_mediump");
}

#[test]
fn op_binary_div_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_binary_div_fs_highp");
}

#[test]
fn op_binary_div_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_div_fs_mediump");
}

#[test]
fn op_binary_equal_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_binary_equal_vs_highp");
}

#[test]
fn op_binary_equal_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_equal_vs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_binary_equal_vs_none() {
    mali_ref::assert_matches("deqp_arith_op_binary_equal_vs_none");
}

#[test]
fn op_binary_mul_assign_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_mul_assign_fs_mediump");
}

#[test]
fn op_binary_mul_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_mul_fs_mediump");
}

#[test]
fn op_binary_not_equal_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_binary_not_equal_fs_highp");
}

#[test]
fn op_binary_not_equal_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_not_equal_fs_mediump");
}

#[test]
fn op_binary_not_equal_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_binary_not_equal_vs_highp");
}

#[test]
fn op_binary_not_equal_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_not_equal_vs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_binary_not_equal_vs_none() {
    mali_ref::assert_matches("deqp_arith_op_binary_not_equal_vs_none");
}

#[test]
fn op_binary_sub_assign_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_sub_assign_fs_mediump");
}

#[test]
fn op_binary_sub_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_binary_sub_fs_mediump");
}

#[test]
fn op_bool_all_vs_none() {
    mali_ref::assert_matches("deqp_arith_op_bool_all_vs_none");
}

#[test]
fn op_bool_any_vs_none() {
    mali_ref::assert_matches("deqp_arith_op_bool_any_vs_none");
}

#[test]
fn op_common_abs_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_abs_fs_mediump");
}

#[test]
fn op_common_ceil_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_ceil_fs_highp");
}

#[test]
fn op_common_ceil_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_ceil_fs_mediump");
}

#[test]
fn op_common_ceil_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_ceil_vs_highp");
}

#[test]
fn op_common_ceil_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_ceil_vs_mediump");
}

#[test]
fn op_common_clamp_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_clamp_fs_highp");
}

#[test]
fn op_common_clamp_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_clamp_fs_mediump");
}

#[test]
fn op_common_clamp_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_clamp_vs_highp");
}

#[test]
fn op_common_clamp_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_clamp_vs_mediump");
}

#[test]
fn op_common_floor_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_floor_fs_highp");
}

#[test]
fn op_common_floor_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_floor_fs_mediump");
}

#[test]
fn op_common_max_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_max_fs_highp");
}

#[test]
fn op_common_max_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_max_fs_mediump");
}

#[test]
fn op_common_max_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_max_vs_highp");
}

#[test]
fn op_common_max_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_max_vs_mediump");
}

#[test]
fn op_common_min_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_min_fs_highp");
}

#[test]
fn op_common_min_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_min_fs_mediump");
}

#[test]
fn op_common_min_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_min_vs_highp");
}

#[test]
fn op_common_min_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_min_vs_mediump");
}

#[test]
fn op_common_mix_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_mix_fs_mediump");
}

#[test]
fn op_common_mod_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_mod_fs_highp");
}

#[test]
fn op_common_mod_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_mod_fs_mediump");
}

#[test]
fn op_common_sign_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_sign_fs_highp");
}

#[test]
fn op_common_sign_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_sign_fs_mediump");
}

#[test]
fn op_common_sign_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_sign_vs_highp");
}

#[test]
fn op_common_sign_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_sign_vs_mediump");
}

#[test]
fn op_common_smoothstep_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_common_smoothstep_fs_highp");
}

#[test]
fn op_common_smoothstep_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_common_smoothstep_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_exponential_exp2_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp2_fs_highp");
}

#[test]
fn op_exponential_exp2_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp2_fs_mediump");
}

#[test]
fn op_exponential_exp2_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp2_vs_highp");
}

#[test]
fn op_exponential_exp2_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp2_vs_mediump");
}

#[test]
fn op_exponential_exp_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp_vs_highp");
}

#[test]
fn op_exponential_exp_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_exp_vs_mediump");
}

#[test]
fn op_exponential_log2_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log2_fs_highp");
}

#[test]
fn op_exponential_log2_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log2_fs_mediump");
}

#[test]
fn op_exponential_log2_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log2_vs_highp");
}

#[test]
fn op_exponential_log2_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log2_vs_mediump");
}

#[test]
fn op_exponential_log_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log_fs_highp");
}

#[test]
fn op_exponential_log_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log_fs_mediump");
}

#[test]
fn op_exponential_log_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log_vs_highp");
}

#[test]
fn op_exponential_log_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_log_vs_mediump");
}

#[test]
fn op_exponential_pow_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_pow_fs_highp");
}

#[test]
fn op_exponential_pow_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_pow_fs_mediump");
}

#[test]
fn op_exponential_pow_vs_highp() {
    mali_ref::assert_matches("deqp_arith_op_exponential_pow_vs_highp");
}

#[test]
fn op_exponential_pow_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_exponential_pow_vs_mediump");
}

#[test]
fn op_float_notequal_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_float_notequal_fs_highp");
}

#[test]
fn op_float_notequal_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_float_notequal_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_geometric_cross_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_geometric_cross_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_geometric_faceforward_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_geometric_faceforward_fs_highp");
}

#[test]
fn op_geometric_faceforward_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_geometric_faceforward_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_geometric_reflect_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_geometric_reflect_fs_highp");
}

#[test]
fn op_geometric_reflect_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_geometric_reflect_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_geometric_refract_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_geometric_refract_fs_highp");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn op_geometric_refract_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_geometric_refract_fs_mediump");
}

#[test]
fn op_selection_select_fs_highp() {
    mali_ref::assert_matches("deqp_arith_op_selection_select_fs_highp");
}

#[test]
fn op_selection_select_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_selection_select_fs_mediump");
}

#[test]
fn op_selection_select_fs_none() {
    mali_ref::assert_matches("deqp_arith_op_selection_select_fs_none");
}

#[test]
fn op_unary_incdec_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_unary_incdec_fs_mediump");
}

#[test]
fn op_unary_unary_minus_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_op_unary_unary_minus_fs_mediump");
}

#[test]
fn other_ball_vs_none() {
    mali_ref::assert_matches("deqp_arith_other_ball_vs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn other_bany_vs_none() {
    mali_ref::assert_matches("deqp_arith_other_bany_vs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn other_bcsel_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_other_bcsel_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn other_bcsel_fs_none() {
    mali_ref::assert_matches("deqp_arith_other_bcsel_fs_none");
}

/// The reference reads `gl_MaxCombinedTextureImageUnits`, which is 96 in
/// Mesa's words and [`builtin_constant`]'s here, so it is compiled with Mesa's
/// value written in its place.
#[test]
fn other_ffloor_fs_none() {
    assert_eq!(builtin_constant("gl_MaxCombinedTextureImageUnits", false), Some(32));
    let r = mali_ref::Reference::load("deqp_arith_other_ffloor_fs_none");
    assert!(r.fs.contains("gl_MaxCombinedTextureImageUnits"));
    let fs = r.fs.replace("gl_MaxCombinedTextureImageUnits", "96");
    let pair = mali_ref::compile_pair(&r.vs, &fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn other_fmax_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_other_fmax_vs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn other_frcp_fs_none() {
    mali_ref::assert_matches("deqp_arith_other_frcp_fs_none");
}

#[test]
fn other_fsin_fs_none() {
    mali_ref::assert_matches("deqp_arith_other_fsin_fs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn other_storeoutput_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_other_storeoutput_fs_mediump");
}

/// `attribute_location.bind.vec2` (plan #494 attrloc-refusal, fsopform step FO5).
#[test]
fn other_storeoutput_fs_none() {
    mali_ref::assert_matches("deqp_arith_other_storeoutput_fs_none");
}

/// `shaders.functions.misc.multi_arg_float_vertex` (plan #494 fix-vs-sum16).
#[test]
fn other_x_vs_mediump() {
    mali_ref::assert_matches("deqp_arith_other_x_vs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn random_bany_vs_none() {
    mali_ref::assert_matches("deqp_arith_random_bany_vs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn random_fcos_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_fcos_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn random_fexp2_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_fexp2_fs_mediump");
}

#[test]
fn random_fexp2_vs_none() {
    mali_ref::assert_matches("deqp_arith_random_fexp2_vs_none");
}

#[test]
fn random_flog2_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_flog2_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn random_flog2_vs_none() {
    mali_ref::assert_matches("deqp_arith_random_flog2_vs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn random_fne_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_fne_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn random_frcp_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_frcp_fs_mediump");
}

#[test]
fn random_frsq_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_frsq_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn random_fsin_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_fsin_fs_mediump");
}

#[test]
fn random_fsin_vs_none() {
    mali_ref::assert_matches("deqp_arith_random_fsin_vs_none");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse it as a gap")]
fn random_fsqrt_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_fsqrt_fs_mediump");
}

#[test]
fn random_storeoutput_fs_mediump() {
    mali_ref::assert_matches("deqp_arith_random_storeoutput_fs_mediump");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile other words than Mesa's")]
fn uniform_api_bool_compare_vs_none() {
    mali_ref::assert_matches("deqp_arith_uniform_api_bool_compare_vs_none");
}

/// The contract of every `deqp_arith_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let snir = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    let lowered = [LOWERED, snir].concat();
    let differs: Vec<&str> = DIFFERS.iter().copied().filter(|n| !snir.contains(n)).collect();
    mali_ref::assert_contract("deqp_arith_", &lowered, &differs);
}
