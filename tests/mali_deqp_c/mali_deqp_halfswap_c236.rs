// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_halfswap_c236_*`
//! reference (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag>
//! <prefix> --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`)
//! against the Mali online compiler: the fp16 swizzle forms of contracts
//! C2, C3 and C6 of plan #494's design-halfswap-rest, operations on a
//! swizzled varying (dEQP's operator harness reads `in0 = v_in0.yzwx`)
//! whose colour words Mesa re-pairs with `MKVEC.v2i16` after the operation
//! (plan #494 item `fix-halfswap-c236`; the code is
//! `src/shaderc/online/mali/nir_fs/halfswap.rs`, the re-pairing words are
//! C1's). Each pair is the dEQP-GLES2 program verbatim, its `.license`
//! names the case.
//!
//! - **C2** (`c2_*`): a vector operation the lane pairing did not cover.
//!   The negation and `abs` of the swizzled vector are lowered
//!   (`halfswap::operand_lanes`: `FADD.v2f16 r0, r0^.abs.h10, 0x0.neg` and
//!   `FADD.v2f16 r1, r1^.abs, 0x0.neg` on the load's own pairs, then
//!   `MKVEC.v2i16 r2, r0.h0, r1.h0` and `MKVEC.v2i16 r0, r1^.h1, r0^.h1`).
//!   `clamp` and `smoothstep` (and `mix`, `reflect`: no reference here)
//!   stay refused ([`clamp`], [`smoothstep`]).
//! - **C6** (`c6_*`): the swizzled vector divided by a float
//!   (`halfswap::mated_dividend`: `FRCP.f16` once, `FMA.v2f16 r1, r1^.h10,
//!   r0.h00, 0x0.neg` per load pair, then the two `MKVEC.v2i16`). A
//!   `mat4` varying divided by a float stays refused ([`dynamic_mat4`]).
//! - **C3** (`c3_*`): indexing reads of a swizzled local. Not lowered:
//!   both references stay refused ([`vecsub`], [`matsub`]).
//!
//! | reference | dEQP-GLES2 case (`functional.shaders.`) | verdict |
//! |---|---|---|
//! | `c2_minus_lowp_vec4` | `operator.unary_operator.minus.lowp_vec4_fragment` | byte-equal |
//! | `c2_abs_lowp_vec4` | `operator.common_functions.abs.lowp_vec4_fragment` | byte-equal |
//! | `c2_abs_mediump_vec4` | `operator.common_functions.abs.mediump_vec4_fragment` | byte-equal |
//! | `c2_clamp_mediump_vec4` | `operator.common_functions.clamp.mediump_vec4_fragment` | refused (`ColourForm`) |
//! | `c2_smoothstep_mediump_vec4` | `operator.common_functions.smoothstep.mediump_vec4_fragment` | refused (`ColourForm`) |
//! | `c6_div_lowp_vec4_float` | `operator.binary_operator.div.lowp_vec4_float_fragment` | byte-equal |
//! | `c6_div_mediump_vec4_float` | `operator.binary_operator.div.mediump_vec4_float_fragment` | byte-equal |
//! | `c6_div_assign_effect_mediump_vec4_float` | `operator.binary_operator.div_assign_effect.mediump_vec4_float_fragment` | compiles: the quotient, re-paired, then `* 0.25 + 0.5`; Mesa multiplies the load's pairs by 0.25 first (`FMA.v2f16 r1, r1^.h10, 0x34000000.h11, 0x0.neg`) and adds 0.5 in the reciprocal's product |
//! | `c6_div_dynamic_mediump_mat4_float` | `matrix.div.dynamic_mediump_mat4_float_fragment` | refused (`ColourForm`) |
//! | `c3_vecsub_component_write_direct_read` | `indexing.vector_subscript.vec4_component_write_direct_read_fragment` | refused (`ColourForm`) |
//! | `c3_matsub_mat3_static_loop_write_static_read` | `indexing.matrix_subscript.mat3_static_loop_write_static_read_fragment` | refused (`ColourForm`) |
//!
//! `operator.unary_operator.minus.mediump_vec4_fragment` is
//! `deqp_cfdead_rl_minus_vec4` (tests/mali_deqp_a/mali_deqp_cfdead.rs), byte-equal by
//! the same lowering and compared here too ([`minus_mediump`]), not
//! committed twice.
//!
//! What the comments of this module say is refused, ignored or other words
//! than Mesa's for a [`SNIR_LOWERED`] reference holds on the old walks
//! (`mali-old-walks`) only. On the default build, the shader NIR path, it is
//! Mesa's words and its test runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_c mali_deqp_halfswap_c236::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &[
    "c2_abs_lowp_vec4",
    "c2_abs_mediump_vec4",
    "c2_minus_lowp_vec4",
    "c6_div_lowp_vec4_float",
    "c6_div_mediump_vec4_float",
];

/// The reference that compiles with other words than Mesa's (the constant
/// Mesa reassociates ahead of the reciprocal's product, the table above).
#[cfg(not(mali_snir))]
const DIFFERS: &[&str] = &["c6_div_assign_effect_mediump_vec4_float"];
#[cfg(mali_snir)]
const DIFFERS: &[&str] = &[];

/// Mesa's words on the shader NIR path (the default build) only: the old
/// walks refuse these pairs or compile them with other words, so their tests
/// are ignored there.
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &[
    "c2_clamp_mediump_vec4",
    "c6_div_assign_effect_mediump_vec4_float",
    "c3_matsub_mat3_static_loop_write_static_read",
    "c2_smoothstep_mediump_vec4",
    "c3_vecsub_component_write_direct_read",
];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

fn name(short: &str) -> String {
    format!("deqp_halfswap_c236_{short}")
}

#[test]
fn minus_lowp() {
    mali_ref::assert_matches(&name("c2_minus_lowp_vec4"));
}

/// `-in0` of `in0 = v_in0.yzwx` at mediump: the reference of
/// tests/mali_deqp_a/mali_deqp_cfdead.rs, lowered by C2.
#[test]
fn minus_mediump() {
    mali_ref::assert_matches("deqp_cfdead_rl_minus_vec4");
}

#[test]
fn abs_lowp() {
    mali_ref::assert_matches(&name("c2_abs_lowp_vec4"));
}

#[test]
fn abs_mediump() {
    mali_ref::assert_matches(&name("c2_abs_mediump_vec4"));
}

#[test]
fn div_lowp() {
    mali_ref::assert_matches(&name("c6_div_lowp_vec4_float"));
}

#[test]
fn div_mediump() {
    mali_ref::assert_matches(&name("c6_div_mediump_vec4_float"));
}

/// `res = in0; res /= in1;` compiles, each load pair times the reciprocal
/// and the halves re-paired as Mesa's `div` does; Mesa's own words differ.
#[test]
fn div_assign_compiles() {
    let n = name("c6_div_assign_effect_mediump_vec4_float");
    let d = mali_ref::outcome(&n).unwrap_or_else(|e| panic!("{n}: refused: {e}"));
    let fs = d.iter().filter(|d| d.starts_with("fs")).count();
    assert_eq!(d.len(), fs, "{n}: a vertex program differs:\n{d:?}");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks compile it with other words than Mesa's")]
fn div_assign() {
    mali_ref::assert_matches(&name("c6_div_assign_effect_mediump_vec4_float"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn clamp() {
    mali_ref::assert_matches(&name("c2_clamp_mediump_vec4"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn smoothstep() {
    mali_ref::assert_matches(&name("c2_smoothstep_mediump_vec4"));
}

#[test]
fn dynamic_mat4() {
    mali_ref::assert_matches(&name("c6_div_dynamic_mediump_mat4_float"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn vecsub() {
    mali_ref::assert_matches(&name("c3_vecsub_component_write_direct_read"));
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "the old walks refuse the pair")]
fn matsub() {
    mali_ref::assert_matches(&name("c3_matsub_mat3_static_loop_write_static_read"));
}

/// The contract of every `deqp_halfswap_c236_*` reference
/// (`mali_ref::assert_contract`): [`MATCHED`] byte-equal, [`DIFFERS`]
/// compiling, every other one compiling or refused as a gap.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_halfswap_c236_", &[MATCHED, SNIR_LOWERED].concat(), DIFFERS);
}
