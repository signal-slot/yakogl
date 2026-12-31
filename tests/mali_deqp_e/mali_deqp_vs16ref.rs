// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vs16ref_*` (plan #387, item
//! posvary-lower): the references R1-R9 of section 7 of
//! `docs/notes/mali-intval-vs16-lowering.md` that nothing held (R10 is held
//! by existing references; see section 7a of that note). One test per
//! reference, the name without `deqp_vs16ref_`; the dEQP case each stands
//! for (under `dEQP-GLES2.functional.shaders.`):
//!
//! - R1: cmp_{lt,eq,ne}_mediump_vec3: `float_compare.{lessThan,equal,notEqual}.mediump_vec3_vertex`
//! - R2: or_bool: `logical_or.bool_vertex`
//! - R3: xor_bool: `logical_xor.bool_vertex`
//! - R4: not_bool: `not.bool_vertex`
//! - R5: bcmp_{eq,ne}_bvec{3,4}, bany_bvec{3,4}, ball_bvec{3,4}: `bool_compare.{equal,not_equal,any,all}.bvec{3,4}_vertex`
//! - R6: eq_mediump_vec4, ne_mediump_float: `binary_operator.{equal.mediump_vec4,not_equal.mediump_float}_vertex`
//! - R7: lt_lowp_float, lt_mediump_float: `binary_operator.less.{lowp,mediump}_float_vertex`
//! - R8: uapi_int, uapi_ivec3, uapi_struct_int_ivec4: `uniform_api.value.initial.render.{basic.int,basic.ivec3,basic_struct.int_ivec4}_vertex`
//! - R9: uapi_bvec4_mix, uapi_bvec3_mix: `uniform_api` `bvec4`/`bvec3` with a true/false mix
//!
//! Drawn once on Mesa's drm-shim (`tools/mali/deqp_ref.sh --instrument
//! shim`, uniform values from `gl_ref.py`). [`MATCHED`] are byte-equal;
//! [`DIFFERS`] compile to other words than Mesa; the rest are refused.
//! `contract` checks every `deqp_vs16ref_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`MATCHED`] stays byte-equal, each of
//! [`DIFFERS`] keeps compiling, and every other one compiles or is refused as a
//! gap, never a back-end defect or a panic. The lowering lists a reference in
//! [`MATCHED`] and drops the `ignore`.
//!
//! On the shader NIR path (`cfg(mali_snir)`, the default build)
//! [`SNIR_LOWERED`] are byte-equal too and their tests run; the refusals,
//! differences and ignored tests described here and below are the old
//! walks'.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_e mali_deqp_vs16ref::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
fn vs16ref_ball_bvec3() {
    mali_ref::assert_matches("deqp_vs16ref_ball_bvec3");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn vs16ref_ball_bvec4() {
    mali_ref::assert_matches("deqp_vs16ref_ball_bvec4");
}

#[test]
fn vs16ref_bany_bvec3() {
    mali_ref::assert_matches("deqp_vs16ref_bany_bvec3");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn vs16ref_bany_bvec4() {
    mali_ref::assert_matches("deqp_vs16ref_bany_bvec4");
}

#[test]
fn vs16ref_bcmp_eq_bvec3() {
    mali_ref::assert_matches("deqp_vs16ref_bcmp_eq_bvec3");
}

#[test]
fn vs16ref_bcmp_eq_bvec4() {
    mali_ref::assert_matches("deqp_vs16ref_bcmp_eq_bvec4");
}

#[test]
fn vs16ref_bcmp_ne_bvec3() {
    mali_ref::assert_matches("deqp_vs16ref_bcmp_ne_bvec3");
}

#[test]
fn vs16ref_bcmp_ne_bvec4() {
    mali_ref::assert_matches("deqp_vs16ref_bcmp_ne_bvec4");
}

#[test]
fn vs16ref_cmp_eq_mediump_vec3() {
    mali_ref::assert_matches("deqp_vs16ref_cmp_eq_mediump_vec3");
}

#[test]
fn vs16ref_cmp_lt_mediump_vec3() {
    mali_ref::assert_matches("deqp_vs16ref_cmp_lt_mediump_vec3");
}

#[test]
fn vs16ref_cmp_ne_mediump_vec3() {
    mali_ref::assert_matches("deqp_vs16ref_cmp_ne_mediump_vec3");
}

#[test]
fn vs16ref_eq_mediump_vec4() {
    mali_ref::assert_matches("deqp_vs16ref_eq_mediump_vec4");
}

#[test]
fn vs16ref_lt_lowp_float() {
    mali_ref::assert_matches("deqp_vs16ref_lt_lowp_float");
}

#[test]
fn vs16ref_lt_mediump_float() {
    mali_ref::assert_matches("deqp_vs16ref_lt_mediump_float");
}

#[test]
fn vs16ref_ne_mediump_float() {
    mali_ref::assert_matches("deqp_vs16ref_ne_mediump_float");
}

/// Byte-equal: `inot` of the 16-bit compare is the inverted compare
/// (`FCMP_OR.v2f16.ge.m1`, nir_opt_algebraic.py:738), the `float()` the
/// plain `CSEL` (nir/cmp16.rs `vs_inot_cmp`).
#[test]
fn vs16ref_not_bool() {
    mali_ref::assert_matches("deqp_vs16ref_not_bool");
}

#[test]
fn vs16ref_or_bool() {
    mali_ref::assert_matches("deqp_vs16ref_or_bool");
}

/// Plan #387 mali-train-3b: a `bvecN ==` against a constant of true and
/// false lanes, cut last lane first (nir.rs `vs_reduce`).
#[test]
fn vs16ref_uapi_bvec3_mix() {
    mali_ref::assert_matches("deqp_vs16ref_uapi_bvec3_mix");
}

#[test]
fn vs16ref_uapi_bvec4_mix() {
    mali_ref::assert_matches("deqp_vs16ref_uapi_bvec4_mix");
}

#[test]
fn vs16ref_uapi_int() {
    mali_ref::assert_matches("deqp_vs16ref_uapi_int");
}

#[test]
fn vs16ref_uapi_ivec3() {
    mali_ref::assert_matches("deqp_vs16ref_uapi_ivec3");
}

/// The five words' `umax` tree (plan #387 mali-train-3b, nir.rs
/// `vs_chain_step`): `compare_ivec4`'s own product is `umax(umax(w, z),
/// umax(x, y))`, and the struct's `int` joins it last.
#[test]
fn vs16ref_uapi_struct_int_ivec4() {
    /* drawn with its struct members set: compared with their values, as
     * `mali_ref::STRUCT_VALUES` does for the references it lists */
    let name = "deqp_vs16ref_uapi_struct_int_ivec4";
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let d = mali_ref::differences_members(&r, &pair, true);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn vs16ref_xor_bool() {
    mali_ref::assert_matches("deqp_vs16ref_xor_bool");
}

/// References that compile at the tip, to other words than Mesa's (the
/// varying region differs).
const DIFFERS: &[&str] = &[];

/// The references that compile byte-equal (their tests run): plan #387
/// intval-vs16 step vs16-1, the mediump compares of an attribute against a
/// constant at 16 bits, the `fmax` rule of `||` and the width-three
/// `bvec` `==` / `!=` chain.
const MATCHED: &[&str] = &[
    "deqp_vs16ref_bcmp_eq_bvec3",
    "deqp_vs16ref_bcmp_ne_bvec3",
    "deqp_vs16ref_or_bool",
    /* plan #336 diff-row3: `equal` / `lessThan` / `notEqual` of two mediump
     * attribute vec3s; `b2f`'s 1.0 stands between the first compare and
     * its select, so the two loads keep their order (nir/opt_move.rs
     * `move_all`) */
    "deqp_vs16ref_cmp_eq_mediump_vec3",
    "deqp_vs16ref_cmp_lt_mediump_vec3",
    "deqp_vs16ref_cmp_ne_mediump_vec3",
    /* plan #387 mali-train-3b: `bvecN ==` against true and false lanes */
    "deqp_vs16ref_uapi_bvec3_mix",
    "deqp_vs16ref_uapi_bvec4_mix",
    /* vs16-2: an int / ivec uniform read as its words, `compare_ivec3`'s
     * product the `CSEL.u32.gt` chain */
    "deqp_vs16ref_uapi_int",
    "deqp_vs16ref_uapi_ivec3",
    /* plan #387 mali-train-3b: the product of compare results as Mesa's
     * selects join it */
    "deqp_vs16ref_uapi_struct_int_ivec4",
    /* plan #494 ctrl-vs-nested: an attribute read by one compare alone
     * follows the compare (nir/opt_move.rs `move_all`) */
    "deqp_vs16ref_lt_lowp_float",
    "deqp_vs16ref_lt_mediump_float",
    "deqp_vs16ref_ne_mediump_float",
    /* `!` of a mediump compare: the inverted compare (nir/cmp16.rs
     * `vs_inot_cmp`) */
    "deqp_vs16ref_not_bool",
    /* plan #336 diff-row10: `^^` of two mediump compares, which the
     * postprocess `nir_opt_move` moves as Mesa does (nir/opt_move.rs
     * `vs_scalar16`) */
    "deqp_vs16ref_xor_bool",
    /* plan #336 vs-bvec4-order: the `bvec4 ==` / `!=` chain of two mediump
     * compares, whose pairs and scalar halves the postprocess
     * `nir_opt_move` moves as Mesa does (nir/opt_move.rs
     * `vs_move_bvec_chain`) */
    "deqp_vs16ref_bcmp_eq_bvec4",
    "deqp_vs16ref_bcmp_ne_bvec4",
];

/// The references the shader NIR path (`cfg(mali_snir)`, the default build)
/// compiles byte-equal to Mesa's and the old walks do not: their tests run
/// there and are ignored on the old walks, whose outcome the other lists and
/// the test comments describe.
const SNIR_LOWERED: &[&str] = &["deqp_vs16ref_ball_bvec4", "deqp_vs16ref_bany_bvec4"];

/// `MATCHED`, and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let snir: &[&str] = if cfg!(mali_snir) { SNIR_LOWERED } else { &[] };
    [MATCHED, snir].concat()
}

/// The contract of every `deqp_vs16ref_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract_with("deqp_vs16ref_", &lowered(), DIFFERS, |name| {
        /* drawn with its struct members set, as `vs16ref_uapi_struct_int_ivec4` compares it */
        let members = name == "deqp_vs16ref_uapi_struct_int_ivec4";
        let r = mali_ref::Reference::load(name);
        mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences_members(&r, &pair, members))
    });
}
