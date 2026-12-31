// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_intval_*` (plan #377, family intval,
//! `docs/notes/mali-deqp-intval.md` sections 5, 7, 8 and 9), one test per
//! reference. `tests/mali_ref` does the compare; the references were drawn
//! with `--uniform-values`, so each uniform word of the FAU is the value
//! gl_ref.py set (an int as the integer, a true bool as `ffffffff`).
//!
//! The twelve fragment-walk references of step 1 (lower-intval-1), nine
//! vertex-walk references of step 2 (lower-intval-2) and `reslib_int_vs`
//! (plan #387 intval-reslib: the fp32 compares of a `_vertex` case's int
//! output and their `FCMP_AND.f32`) compile and are byte-equal
//! ([`LOWERED`]): the shader library's `isOk` chains, the operator suite's
//! int arithmetic, compares and bool logic in either stage, the rsg
//! programs' folded literals and the `uniform_api` bool compares; plan #387
//! intval-vs16 (vs16-1) added `opvs_logical_and` and `opvs_not_equal_bvec3`,
//! the vertex walk's mediump compares at fp16. The old walks refuse the rest.
//! `contract` checks every `deqp_intval_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal, each
//! of [`DIFFERS`] keeps compiling, and every other one compiles or is refused
//! as a gap, never a back-end defect or a panic. The lowering that lifts one
//! must move it to [`LOWERED`] in the same commit. `rsg_cond_fs` gets its result
//! from Mesa's link (the dead varyings removed): byte-equal since the
//! fragment shader's dead `if`s are removed before the link's reads
//! (cfdead.rs, plan #387 mali-train-4).
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_intval::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references the steps lowered, without the `deqp_intval_` prefix:
/// each has a byte-compare test below.
const LOWERED: &[&str] = &[
    "opfs_add_int_mediump",
    "opfs_cmp_ivec3",
    "opfs_div_int_mediump",
    "opfs_equal_bvec2",
    "opfs_logical_xor",
    "opfs_mul_ivec4_highp",
    "opfs_not",
    "opfs_sub_assign_ivec2_lowp",
    "opvs_add_int_highp",
    "opvs_div_ivec2_highp",
    "opvs_less_ivec4",
    "opvs_logical_and",
    "opvs_mul_ivec3_mediump",
    "opvs_not_equal_bvec3",
    "opvs_post_increment_int",
    "reslib_bvec_fs",
    "reslib_float_fs",
    "reslib_int_fs",
    "reslib_int_vs",
    "reslib_mixed_fs",
    "rsg_constbool_vs",
    "rsg_conv_vs",
    "uniapi_bool_initial_vs",
    "uniapi_bool_vs",
    /* plan #387 mali-train-4, cf-dead (cfdead.rs): the fragment shader's
     * dead `if`s are gone before the link's reads, so no varying is left */
    "rsg_cond_fs",
];

/// The references that compile with other words than Mesa's: none.
const DIFFERS: &[&str] = &[];

/// The references whose vertex shader reads a cube: a build that reports
/// ES 2.0 reads it as the 2D array of its faces (`cube_noseam`), other words
/// than the reference's, so their tests are ignored there and `contract` only
/// checks that they compile.
const VS_CUBE: &[&str] = &["uniapi_mixvec", "uniapi_texmixed"];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["uniapi_mixm16", "uniapi_mixm16odd", "uniapi_mixvec", "uniapi_texmixed"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

#[test]
fn opfs_add_int_mediump() {
    mali_ref::assert_matches("deqp_intval_opfs_add_int_mediump");
}

#[test]
fn opfs_cmp_ivec3() {
    mali_ref::assert_matches("deqp_intval_opfs_cmp_ivec3");
}

#[test]
fn opfs_div_int_mediump() {
    mali_ref::assert_matches("deqp_intval_opfs_div_int_mediump");
}

#[test]
fn opfs_equal_bvec2() {
    mali_ref::assert_matches("deqp_intval_opfs_equal_bvec2");
}

#[test]
fn opfs_logical_xor() {
    mali_ref::assert_matches("deqp_intval_opfs_logical_xor");
}

#[test]
fn opfs_mul_ivec4_highp() {
    mali_ref::assert_matches("deqp_intval_opfs_mul_ivec4_highp");
}

#[test]
fn opfs_not() {
    mali_ref::assert_matches("deqp_intval_opfs_not");
}

#[test]
fn opfs_sub_assign_ivec2_lowp() {
    mali_ref::assert_matches("deqp_intval_opfs_sub_assign_ivec2_lowp");
}

#[test]
fn opvs_add_int_highp() {
    mali_ref::assert_matches("deqp_intval_opvs_add_int_highp");
}

#[test]
fn opvs_div_ivec2_highp() {
    mali_ref::assert_matches("deqp_intval_opvs_div_ivec2_highp");
}

#[test]
fn opvs_less_ivec4() {
    mali_ref::assert_matches("deqp_intval_opvs_less_ivec4");
}

/// `a_in0.z > 0.0 && a_in1.x > 0.0` of mediump attributes: each lane
/// narrowed alone, `FMIN.v2f16` of the two and one `FCMP_OR.v2f16.lt.m1`
/// against 0, `S16_TO_S32` into the colour's `CSEL` (plan #387
/// intval-vs16, vs16-1).
#[test]
fn opvs_logical_and() {
    mali_ref::assert_matches("deqp_intval_opvs_logical_and");
}

#[test]
fn opvs_mul_ivec3_mediump() {
    mali_ref::assert_matches("deqp_intval_opvs_mul_ivec3_mediump");
}

/// `bvec3 != bvec3` of two `greaterThan` of mediump attributes: the pair
/// and the lone lane of each compared at fp16, each lane's
/// `ICMP_OR.v2u16.ne.m1` and the `LSHIFT_OR.v2i16` chain lane 2, lane 1,
/// lane 0 (plan #387 intval-vs16, vs16-1).
#[test]
fn opvs_not_equal_bvec3() {
    mali_ref::assert_matches("deqp_intval_opvs_not_equal_bvec3");
}

#[test]
fn opvs_post_increment_int() {
    mali_ref::assert_matches("deqp_intval_opvs_post_increment_int");
}

#[test]
fn reslib_bvec_fs() {
    mali_ref::assert_matches("deqp_intval_reslib_bvec_fs");
}

#[test]
fn reslib_float_fs() {
    mali_ref::assert_matches("deqp_intval_reslib_float_fs");
}

#[test]
fn reslib_int_fs() {
    mali_ref::assert_matches("deqp_intval_reslib_int_fs");
}

/// The fragment shader of every `_vertex` shader-library case with an int
/// output: `isOk(float a, int b)` compares the mediump `atemp` widened
/// (`F16_TO_F32` right after its `FADD.v2f16`) with `float(b)` and
/// `float(b + 1)` at fp32, and the `&&` of the two masks is one
/// `FCMP_AND.f32.ge.m1`.
#[test]
fn reslib_int_vs() {
    mali_ref::assert_matches("deqp_intval_reslib_int_vs");
}

#[test]
fn reslib_mixed_fs() {
    mali_ref::assert_matches("deqp_intval_reslib_mixed_fs");
}

#[test]
fn rsg_cond_fs() {
    mali_ref::assert_matches("deqp_intval_rsg_cond_fs");
}

#[test]
fn rsg_constbool_vs() {
    mali_ref::assert_matches("deqp_intval_rsg_constbool_vs");
}

#[test]
fn rsg_conv_vs() {
    mali_ref::assert_matches("deqp_intval_rsg_conv_vs");
}

#[test]
fn uniapi_bool_initial_vs() {
    mali_ref::assert_matches("deqp_intval_uniapi_bool_initial_vs");
}

#[test]
fn uniapi_bool_vs() {
    mali_ref::assert_matches("deqp_intval_uniapi_bool_vs");
}

/// The old walks refuse the fragment shader (the gl_FragColor lane text);
/// their vertex shader is byte-equal ([`uniapi_mixm16_vertex_matches`]).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn uniapi_mixm16() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16");
}

/// `uniform_api.random.8`'s vertex shader (13 factors: `ivecN`, `bvecN`
/// and float compares beside a struct's `mat2` and `mat3` members) is
/// byte-equal to Mesa's position and varying programs, their facts and FAU
/// words (plan #494 fix-vs-chain-member16: nir/chain_step.rs lets the chain
/// into `vs_model_mixed`; nir/narrowings.rs puts the two-lane `fadd` of a
/// joined narrowing where the earlier one stood, as `nir_opt_vectorize`
/// does). The fragment shader is a plain one, since the old walks refuse
/// the case's own.
#[test]
fn uniapi_mixm16_vertex_matches() {
    let r = mali_ref::Reference::load("deqp_intval_uniapi_mixm16");
    let fs = "varying mediump float v_vtxOut;\n\
        void main (void) { gl_FragColor = vec4(v_vtxOut, v_vtxOut, v_vtxOut, 1.0); }\n";
    let pair = mali_ref::compile_pair(&r.vs, fs).unwrap_or_else(|e| panic!("the vertex shader is refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|l| !l.starts_with("fs")).collect();
    assert!(d.is_empty(), "random.8's vertex shader differs from its reference:\n{}", d.join("\n"));
}

/// The old walks refuse it.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn uniapi_mixm16odd() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixm16odd");
}

/// The old walks refuse the fragment shader (a cube look-up through a
/// sampler array element other than the first) and compile the vertex shader
/// with other words: its look-up reads the first element's descriptor (FAU
/// `20001800`, Mesa's `20011801`), and its struct `mat4` member's
/// `MKVEC.v2i16`s stand together before their `FADD_IMM.v2f16`s where Mesa
/// puts each right before its own (nir/opt_move.rs `rebuild_together`).
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn uniapi_mixvec() {
    mali_ref::assert_matches("deqp_intval_uniapi_mixvec");
}

/// The old walks refuse it.
#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
#[cfg_attr(
    all(feature = "report-es2", mali_snir),
    ignore = "a build that reports ES 2.0 compiles the cube look-ups of this vertex shader with other words than the ES 3.0 build's, whose reference this test pins; the ES 3.0 rows pin it"
)]
fn uniapi_texmixed() {
    mali_ref::assert_matches("deqp_intval_uniapi_texmixed");
}

/// The contract of every `deqp_intval_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    let mut lowered = [LOWERED, SNIR_LOWERED].concat();
    let mut differs: Vec<&str> = DIFFERS.to_vec();
    if cfg!(feature = "report-es2") {
        differs.extend(lowered.iter().copied().filter(|n| VS_CUBE.contains(n)));
        lowered.retain(|n| !VS_CUBE.contains(n));
    }
    mali_ref::assert_contract("deqp_intval_", &lowered, &differs);
}
