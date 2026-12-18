// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! vertex shapes refused as "a fused multiply-add other than a matrix
//! product's" at `b3d5a3c0` (plan #543, item fma; issue #11251). Measured
//! with `tools/mali/deqp-host-measure.sh` over the T6 slices' Fail cases:
//! 15 cases had that first refusal, in four shapes.
//!
//! Lowered here, each byte-equal to its reference (`tests/mali_ref`):
//!
//! - an attribute `highp matN` times an attribute `vecN`
//!   (`matrix.mul.dynamic_highp_mat{2,3,4}_vec*_vertex`): each lane's
//!   `FMA.f32` over the earlier terms, as the attribute-times-uniform arm
//!   (`nir/walk.rs`, K6b highp). `deqp_fma2_attrmat_highp_*` are new,
//!   drawn with `tools/mali/deqp_ref.sh --instrument shim`, their pairs
//!   verbatim from the `.qpa`; `deqp_fmaloc_fma_attrmat_vec` is the mat3;
//! - `refract` of highp floats, whose steps record one lane, not a
//!   vector's 0 (`nir/trig.rs` `refract_ffma_float`);
//! - `reflect` and `refract` of mediump floats, Mesa's chain at 16 bits
//!   with each attribute lane narrowed alone (`nir/fma16.rs`).
//!
//! Left refused: `refract` of mediump vectors (`FMA.v2f16` lane pairs,
//! `MKVEC.v2i16`; `deqp_fmavs2_trig_refract_mediump_vec*_float`,
//! `deqp_fmares_k7_refract_mediump_vec4`) and the invariance cases built
//! on it (`deqp_fmares_k7_inv_*`, `deqp_fmavs_inv_*`). [`LEFT`] pins them
//! at a gap's refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fma2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references of the shapes still refused: each compiles or is
/// refused with a gap's message, never a defect or a panic.
const LEFT: &[&str] = &[
    "deqp_fmavs2_trig_refract_mediump_vec2_float",
    "deqp_fmavs2_trig_refract_mediump_vec3_float",
    "deqp_fmavs2_trig_refract_mediump_vec4_float",
    "deqp_fmares_k7_refract_mediump_vec4",
    "deqp_fmares_k7_inv_highp_lowp",
    "deqp_fmares_k7_inv_lowp_lowp",
    "deqp_fmares_k7_inv_mediump_mediump",
];

/// `attribute highp mat2 * attribute highp vec2`
/// (`matrix.mul.dynamic_highp_mat2_vec2_vertex`).
#[test]
fn attrmat_highp_mat2_vec2() {
    mali_ref::assert_matches("deqp_fma2_attrmat_highp_mat2_vec2");
}

/// `attribute highp mat3 * attribute highp vec3`
/// (`matrix.mul.dynamic_highp_mat3_vec3_vertex`).
#[test]
fn attrmat_highp_mat3_vec3() {
    mali_ref::assert_matches("deqp_fmaloc_fma_attrmat_vec");
}

/// `attribute highp mat4 * attribute highp vec4`
/// (`matrix.mul.dynamic_highp_mat4_vec4_vertex`).
#[test]
fn attrmat_highp_mat4_vec4() {
    mali_ref::assert_matches("deqp_fma2_attrmat_highp_mat4_vec4");
}

/// `refract` of highp floats (`operator.geometric.refract.highp_float_float_vertex`).
#[test]
fn refract_highp_float_float() {
    mali_ref::assert_matches("deqp_fmavs_refract_highp_float_float");
}

/// `refract` of mediump floats at 16 bits
/// (`operator.geometric.refract.mediump_float_float_vertex`).
#[test]
fn refract_mediump_float_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_float_float");
}

/// `reflect` of mediump floats at 16 bits
/// (`operator.geometric.reflect.mediump_float_vertex`).
#[test]
fn reflect_mediump_float() {
    mali_ref::assert_matches("deqp_fmares_k7_reflect_mediump_float");
}

/// The shapes left: each refused as a gap (or compiling), never a defect.
#[test]
fn left_refused_as_gaps() {
    for name in LEFT {
        match mali_ref::outcome(name) {
            Ok(_) => println!("{name}: compiles"),
            Err(e) => assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}"),
        }
    }
}
