// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `is_unsigned_multiple_of_*` on the Mali's shader NIR path (feature
//! `mali-shader-nir`, issue #11251, item snir-comb71): the condition of
//! nir_opt_algebraic's `iand(a(is_unsigned_multiple_of_2), -2)` family
//! (transforms 389-400) asks `nir_def_num_lsb_zero`
//! (nir_range_analysis.c:2634), which the port answers now
//! (snir/range_analysis.rs `num_lsb_zero`) instead of refusing the shader.
//! The fragment pipeline of these programs met such an `iand` and stopped
//! there (`nir_opt_algebraic: is_unsigned_multiple_of_2`), and the old path
//! refuses each of them, so no compiler took them. Each is the program of the dEQP-GLES2 harvest
//! (tools/cts/deps.toml `DEQP_ES2_PROGRAMS`, VK-GL-CTS 93bca01) verbatim,
//! its `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tools/mali/testdata/deqp_snir_comb71_<name> --instrument shim` (Mesa
//! 26.2.1); the case is named in each `.license`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_comb71
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// random.conditionals.combined.71 (the old path refuses its fragment
/// shader's colour lanes).
#[test]
fn cond_comb71() {
    mali_ref::assert_matches("deqp_snir_comb71_cond_comb71");
}

/// random.conditionals.fragment.71.
#[test]
fn cond_frag71() {
    mali_ref::assert_matches("deqp_snir_comb71_cond_frag71");
}

/// random.comparison_ops.fragment.14.
#[test]
fn cmp_frag14() {
    mali_ref::assert_matches("deqp_snir_comb71_cmp_frag14");
}

/// random.conditionals.combined.54.
#[test]
fn cond_comb54() {
    mali_ref::assert_matches("deqp_snir_comb71_cond_comb54");
}

/// random.basic_expression.combined.71: the other `combined.71` of the
/// vertex constant-product family (tests/mali_deqp_vscprod.rs). Both of
/// its stages are Mesa's words on the shader NIR path (deqp_measure_tests),
/// but Mesa's nir_opt_varyings makes its varyings of uniforms flat, and
/// the product refuses a flat varying (snir/product.rs `fragment_code`:
/// the frame does not clear `allow_rotating_primitives` for one); the old
/// path refuses its vertex constant product. A gap until the frame takes
/// a flat varying.
#[test]
fn expr_comb71_waits_for_flat_varyings() {
    mali_ref::assert_gap_or_compiles_ref("deqp_snir_comb71_expr_comb71", "a constant product");
}
