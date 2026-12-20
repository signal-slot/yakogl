// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fmavs2_trig_*` (plan #435, items
//! fmavs-trig-refs2 and fmavs-trig-lower2): dEQP-GLES2 vertex shaders of
//! `asin`, `acos`, `atan`, `atan(y, x)`, `refract` and
//! `random.trigonometric.vertex`, which the vertex walk's fused
//! multiply-add catch-all ("a fused multiply-add other than a matrix
//! product's") refused. Every reference was drawn with
//! `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`); `tests/mali_ref` does the compare.
//!
//! The lowering is `src/shaderc/online/mali/nir/trig.rs` and its arms in
//! `nir/walk.rs`: the front end's `asin` polynomial and `atan` Horner steps
//! as `FMA.f32`; `asin`'s `sign * body` in Mesa's order and its series as
//! `ffma(x * (1/6), x, 1.0)`; the vector root's `frsq` lanes before its
//! `frcp` lanes; `atan`'s sign as Mesa's bitwise `copysign`; `fabs` of a
//! value never negative dropped (atan2's tangent); `refract`'s `eta * (eta
//! * b)` and `eta * I - t * N` before the late fusion; and the results of
//! `atan`, `atan(y, x)` and `refract` narrowed where a mediump local takes
//! them (`nir/fp16.rs` `vs_stored_sum`).
//!
//! [`LOWERED`] lists every reference that is byte-equal; each has its own
//! test. The others stay refused, each with a gap's message
//! (`refused_as_gaps`): the mediump `atan`, `atan(y, x)` and `refract`,
//! which Mesa builds at 16 bits two lanes at a time (`FMA.v2f16`,
//! `MUX.v2i16`, `MKVEC.v2i16`), a form this fp32 walk does not build, and
//! the `random_vertex_*` programs that stop at other refusals.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fmavs_trig
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references this lowering made byte-equal, without the
/// `deqp_fmavs2_trig_` prefix.
const LOWERED: &[&str] = &[
    "acos_highp_vec2",
    "acos_highp_vec3",
    "acos_highp_vec4",
    "acos_mediump_float",
    "acos_mediump_vec2",
    "acos_mediump_vec3",
    "acos_mediump_vec4",
    "asin_highp_float",
    "asin_highp_vec2",
    "asin_highp_vec3",
    "asin_mediump_float",
    "asin_mediump_vec2",
    "asin_mediump_vec3",
    "asin_mediump_vec4",
    "atan2_highp_vec2",
    "atan2_highp_vec3",
    "atan2_highp_vec4",
    "atan_highp_float",
    "atan_highp_vec2",
    "atan_highp_vec3",
    "atan_highp_vec4",
    "random_vertex_14",
    "random_vertex_22",
    "random_vertex_23",
    "random_vertex_3",
    "random_vertex_36",
    "refract_highp_vec2_float",
    "refract_highp_vec3_float",
    "refract_highp_vec4_float",
    /* plan #543 fma (nir/fma16.rs `vs_refract16`): `refract` of mediump
     * floats, the chain at 16 bits */
    "refract_mediump_float_float",
];

/// Every `deqp_fmavs2_trig_*` reference compiles byte-equal (the
/// [`LOWERED`] ones) or is refused with a gap's message, never a back-end
/// defect or a panic; one that newly compiles is printed.
#[test]
fn refused_as_gaps() {
    mali_ref::assert_contract("deqp_fmavs2_trig_", LOWERED, &[]);
}

#[test]
fn acos_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec2");
}

#[test]
fn acos_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec3");
}

#[test]
fn acos_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_highp_vec4");
}

#[test]
fn acos_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_float");
}

#[test]
fn acos_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec2");
}

#[test]
fn acos_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec3");
}

#[test]
fn acos_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_acos_mediump_vec4");
}

#[test]
fn asin_highp_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_float");
}

#[test]
fn asin_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_vec2");
}

#[test]
fn asin_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_highp_vec3");
}

#[test]
fn asin_mediump_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_float");
}

#[test]
fn asin_mediump_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec2");
}

#[test]
fn asin_mediump_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec3");
}

#[test]
fn asin_mediump_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_asin_mediump_vec4");
}

#[test]
fn atan2_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec2");
}

#[test]
fn atan2_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec3");
}

#[test]
fn atan2_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan2_highp_vec4");
}

#[test]
fn atan_highp_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_float");
}

#[test]
fn atan_highp_vec2() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec2");
}

#[test]
fn atan_highp_vec3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec3");
}

#[test]
fn atan_highp_vec4() {
    mali_ref::assert_matches("deqp_fmavs2_trig_atan_highp_vec4");
}

#[test]
fn random_vertex_22() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_22");
}

#[test]
fn random_vertex_3() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_3");
}

#[test]
fn random_vertex_36() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_36");
}

#[test]
fn refract_highp_vec2_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec2_float");
}

#[test]
fn refract_highp_vec3_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec3_float");
}

#[test]
fn refract_highp_vec4_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_highp_vec4_float");
}

#[test]
fn refract_mediump_float_float() {
    mali_ref::assert_matches("deqp_fmavs2_trig_refract_mediump_float_float");
}

#[test]
fn random_vertex_14() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_14");
}

#[test]
fn random_vertex_23() {
    mali_ref::assert_matches("deqp_fmavs2_trig_random_vertex_23");
}
