// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali vertex walk's remaining words that differed from Mesa 26.2.1
//! in the shapes fold-vs-degrees, fold-vs-exact and fuse-vs-cross left out
//! of scope (plan #336 item vs-defects-rest), against Mesa 26.2.1 drm-shim
//! references `tools/mali/testdata/vsdiff_rest_*` (`tools/mali/deqp_ref.sh
//! --instrument shim`).
//!
//! A highp sum stored into a mediump local is narrowed (`f2f16`, `FADD.f32
//! r.h0`). Stored by its own one-lane assignment (`color.z = a + b`) the
//! narrowing stands right after the sum (fmafuse_vs_q). Stored as a lane of
//! a vector's assignment (`color.yz = res`), lower_precision's `f2fmp` is
//! one conversion of the vector, and `nir_lower_alu_width` cuts it after
//! every lane's sum: Mesa's vertex NIR of `vsdiff_rest_scaled` is `ffma
//! %2.w`, `ffma %2.y`, then `f2f16 %6`, `f2f16 %7`. The walk put each
//! lane's `f2f16` right after that lane's sum, so the second `FMA.f32` came
//! after the first `FADD.f32 r0.h0` (`vs_lane_store_is_vector`, nir/alu16.rs).
//!
//! - `vsdiff_rest_scaled`: `res = in0 * vec2(2.5) + a_in0.xz * vec2(3.5)`,
//!   the scaled multiply-add fold-vs-degrees reported.
//! - `vsdiff_rest_scaled_deg`: the same with `degrees(in0)` first.
//! - `vsdiff_rest_sum`: a plain `in0 + a_in0.xz`, the same cause.
//! - `vsdiff_rest_vfma`: `in0 * a_in0.xz + a_in0.yw`, a fused product of
//!   two values.
//! - `vsdiff_rest_cpair_tex`: fuse-vs-cross's texture shape `vec4(c0, t.x,
//!   c1, c2) * t + 0.5` (the constant pair one packed word, fused), which
//!   already matches; `fmafuse_vs_t` (the constant pair first, inside one
//!   pair) matches too.
//!
//! fold-vs-exact's exact `pow(x, 2.0)` (`deqp_foldvs_exact_pow2`) stays
//! refused: Mesa's `FEXP` with an `FMA_RSCALE` factor is a new lowering,
//! not a defect fix, and tests/mali_deqp_foldvs_exact.rs pins it.
//!
//! The shaders are written for this item in the layout of dEQP's operator
//! tests (`a_position`, `a_in0`, `v_color`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_vsdiff_rest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn scaled_multiply_add_narrows_after_both_lanes() {
    mali_ref::assert_matches("vsdiff_rest_scaled");
}

#[test]
fn degrees_multiply_add_narrows_after_both_lanes() {
    mali_ref::assert_matches("vsdiff_rest_scaled_deg");
}

#[test]
fn vector_sum_narrows_after_both_lanes() {
    mali_ref::assert_matches("vsdiff_rest_sum");
}

#[test]
fn fused_product_of_values_narrows_after_both_lanes() {
    mali_ref::assert_matches("vsdiff_rest_vfma");
}

#[test]
fn constant_pair_against_a_texel_stays_fused() {
    mali_ref::assert_matches("vsdiff_rest_cpair_tex");
}

#[test]
fn constant_pair_first_inside_one_pair_is_one_word() {
    mali_ref::assert_matches("fmafuse_vs_t");
}
