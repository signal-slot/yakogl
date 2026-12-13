// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `degrees` in the Mali vertex walk takes Mesa's literal only for a call's
//! product (plan #336 item fold-vs-degrees, fold-audit-vs finding V8),
//! against Mesa 26.2.1 drm-shim references.
//!
//! Mesa's `_degrees` multiplies by the literal `57.29578` (`0x42652EE1`).
//! The front end expands `degrees(x)` to `x * (180 / PI)` in fp32
//! (`0x42652EE0`, one ulp lower), and the walk takes Mesa's word for that
//! product. It used to take it for any product by a constant equal to
//! `0x42652EE0`, which includes a source's own `x * (180.0 / 3.14159265)` or
//! `x * 57.295776`. Mesa keeps those as written: `0x42652EE0`. The front end
//! now marks each call's product (ir.rs `Module::degrees`), and the walk
//! changes the word only for a marked product (mali/nir/walk.rs).
//!
//! - `deqp_foldvs_deg_lit`: `in0 * vec2(57.295776)`, the fp32 word
//!   `0x42652EE0`. Mesa's FAU has `42652ee0`. Before the marker, ours had
//!   `42652ee1`: this is the shape that pins V8.
//! - `deqp_foldvs_deg_user` (`in0 * (180.0 / 3.14159265)`) and
//!   `deqp_foldvs_deg_vec2` (`in0 * vec2(180.0 / 3.14159265)`): FAU
//!   `42652ee0`. They already matched before the marker: the old swap
//!   did not reach their product. They are kept so that a later form of
//!   the marker cannot change them.
//! - `deqp_foldvs_deg_both`: `degrees(in0.x)` and `in0.y * (180.0 /
//!   3.14159265)` in one shader. The FAU has `42652ee1` for the call and
//!   `42652ee0` for the source's product.
//! - `deqp_constprod_constchain_degrees_vs` and
//!   `deqp_vscprod_degrees_mediump_vec3` are the `degrees` calls of
//!   dEQP-GLES2 (`operator.angle_and_trigonometry.degrees.highp_vec2_vertex`,
//!   `.mediump_vec3_vertex`). They still match: the marker keeps Mesa's word
//!   for them.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_foldvs_deg
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn user_product_keeps_its_constant() {
    mali_ref::assert_matches("deqp_foldvs_deg_user");
}

#[test]
fn user_vec2_product_keeps_its_constant() {
    mali_ref::assert_matches("deqp_foldvs_deg_vec2");
}

#[test]
fn user_vec2_literal_keeps_its_constant() {
    mali_ref::assert_matches("deqp_foldvs_deg_lit");
}

#[test]
fn degrees_and_user_product_in_one_shader() {
    mali_ref::assert_matches("deqp_foldvs_deg_both");
}

#[test]
fn degrees_highp_vec2_still_matches() {
    mali_ref::assert_matches("deqp_constprod_constchain_degrees_vs");
}

#[test]
fn degrees_mediump_vec3_still_matches() {
    mali_ref::assert_matches("deqp_vscprod_degrees_mediump_vec3");
}
