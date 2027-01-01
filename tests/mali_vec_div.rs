// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector divided by one of its lanes on the Mali (plan #367
//! lower-train-4, step vec-div, from proto-post-train-2): glmark2 shadow fs
//! cf4b's `ShadowCoord / ShadowCoord.w`, against the Mesa 26.2.1 drm-shim
//! references `tools/mali/testdata/gm2_nbshrf_3`, `_5`, `gm2_fsarith_7` and
//! `gm2_fsarith2_1` (docs/notes/mali-vec-div.md).
//!
//! `fdiv(v, s.xxxx)` is `fmul(v, frcp(s))`: one `FRCP.f16` of the divisor's
//! lane, read in both halves (`.h00`) by the `FMA.v2f16` of each of the
//! dividend's pairs (nir_fs.rs `splat_rcp`), and the look-up's coordinate
//! that product (`divided_coord_tree`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vec_div
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `texture2D(m, (sc / sc.w).st)`: `V2F32_TO_V2F16 r0` of x and y, `FADD.f32
/// r1.h0` of w, `FRCP.f16 r1, r1^.h00`, `FMA.v2f16 r0, r0^, r1^.h00,
/// 0x0.neg`, the two `F16_TO_F32` and the staging moves.
#[test]
fn gm2_nbshrf_3_matches_its_reference() {
    mali_ref::assert_matches("gm2_nbshrf_3");
}

/// shadow's whole test: the reciprocal of `r1.h11` (z and w converted
/// together), the coordinate's product, z's `FMA.v2f16 r2, r1.h00, r2^.h00,
/// 0x34000000.h11` with the bias, the `&&` of the two compares and the
/// selected constant scaling the colour.
#[test]
fn gm2_nbshrf_5_matches_its_reference() {
    mali_ref::assert_matches("gm2_nbshrf_5");
}

/// The fragment reduction of shadow cf4b with glmark2's bias (0.1505).
#[test]
fn gm2_fsarith2_1_matches_its_reference() {
    mali_ref::assert_matches("gm2_fsarith2_1");
}

/// The same shader in the lit-shader references: its fragment program is
/// Mesa's. Its vertex program differs in the attribute numbering (`a_pos`
/// and `a_c` swapped against Mesa), a cause of its own that this step does
/// not touch.
#[test]
fn gm2_fsarith_7_fragment_program_matches_its_reference() {
    let r = mali_ref::Reference::load("gm2_fsarith_7");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("gm2_fsarith_7: refused: {e}"));
    let d: Vec<String> = mali_ref::differences(&r, &pair).into_iter().filter(|d| d.starts_with("fs")).collect();
    assert!(d.is_empty(), "gm2_fsarith_7's fragment program:\n{}", d.join("\n"));
}

/// A swizzled dividend (`v.zxy / s`): Mesa divides the load's pairs in
/// their order and swizzles the quotients after (plan #387 mali-train-5a,
/// step FC-R2: nir_fs.rs `vector_mates`).
#[test]
fn a_swizzled_dividend_matches_its_reference() {
    mali_ref::assert_matches("deqp_fclres_div_vec3_lp");
}

/// phong's `normalize(k - vp.xyz / vp.w)`: the reciprocal would stand after
/// its reader; Mesa loads the second varying first. The shader NIR path is
/// byte-equal; the old walks refuse it as an operand order, not a back-end
/// defect.
#[test]
fn a_reciprocal_placed_after_its_reader_is_refused() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches_unset("gm2_cprod_2");
    } else {
        mali_ref::assert_gap_or_compiles_ref(
            "gm2_cprod_2",
            "a fragment shader operand of a form or in a place no reference draws",
        );
    }
}
