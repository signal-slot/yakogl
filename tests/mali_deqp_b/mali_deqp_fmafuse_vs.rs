// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali vertex walk leaves a mediump product's constant addend unfused
//! where Mesa 26.2.1 does (plan #336 item fuse-vs-cross, from
//! fma-fuse-audit), against Mesa 26.2.1 drm-shim references
//! `tools/mali/testdata/fmafuse_vs_*` (`tools/mali/deqp_ref.sh
//! --instrument shim`). The fragment walk's case is conditionals.fragment.2
//! (nir_fs.rs `Fs::unfused`); this is the same mechanism in nir.rs.
//!
//! GLSL packs a vector constructor's constant arguments into one
//! `ir_constant` in lane order (ast_function.cpp
//! `emit_inline_vector_constructor`): `vec4(color.z, c0, c1, c2)` of
//! `const` floats is `vec4(color.z, k.x, k.y, k.z)`, and the product's z,w
//! pair reads `k.yz`, across two 16-bit pairs. `nir_lower_alu_width` cuts
//! the pair into two one-lane products (`alu_is_swizzled_in_bounds`), and
//! `nir_opt_vectorize` joins them again only when the other operand's two
//! lanes are one value's. Two narrowed sums are two values: the products
//! stay apart and the late fusion (nir_opt_algebraic.py:3816-3820) meets
//! `fadd(vec2(fmul, fmul), c)`, which it does not match. Mesa's words are
//! two `FMA.v2f16 .., .h00, 0x0.neg`, an `MKVEC.v2i16` and an
//! `FADD_IMM.v2f16`; the walk made one `FMA.v2f16` with the addend
//! (`vs_crossed_pair`, nir.rs).
//!
//! - `fmafuse_vs_q`: `(vec4(color.z, c0, c1, c2) * color).zw + 0.5` of two
//!   narrowed sums, `FADD_IMM.v2f16 r0, r0^, #0x38003800`.
//! - `fmafuse_vs_r`: the same with the addend `vec2(1.0, -3.0)`
//!   (`#0xC2003C00`).
//! - `fmafuse_vs_s`: the lanes `float(in0 + in1)` and `float(in0 - in1)`,
//!   the int-to-float shape of dEQP's operator tests.
//! - `fmafuse_vs_v`: literals in place of the `const`s, packed the same way.
//! - `fmafuse_vs_u`: the constructor as the second operand. The old walks
//!   (`mali-old-walks`) refuse it by name before and after the fix, with the
//!   same text; the shader NIR path (`cfg(mali_snir)`, the default Mali
//!   build) gives Mesa's words.
//! - `fmafuse_vs_t`: `vec4(color.z, color.w, c1, c2)`, whose constants
//!   stay inside one pair (`k.xy`): Mesa fuses, `FMA.v2f16 r0, u5.w1, r0^,
//!   0x38000000.h11` with both constants in one word, and so does the walk.
//!   The two still differ in how the constants are built (see its
//!   `ignore`), which is not this fix's.
//!
//! The shaders are written for this item in the layout of dEQP's operator
//! tests (`a_position`, `a_in0`, `v_color`): no dEQP case is known to
//! reach this path (fma-fuse-audit found none among the references).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_fmafuse_vs::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
fn crossed_pair_of_two_sums_is_unfused() {
    mali_ref::assert_matches("fmafuse_vs_q");
}

#[test]
fn crossed_pair_with_a_vector_addend_is_unfused() {
    mali_ref::assert_matches("fmafuse_vs_r");
}

#[test]
fn crossed_pair_of_two_conversions_is_unfused() {
    mali_ref::assert_matches("fmafuse_vs_s");
}

#[test]
fn crossed_pair_of_literals_is_unfused() {
    mali_ref::assert_matches("fmafuse_vs_v");
}

#[cfg(not(mali_snir))]
#[test]
fn constructor_second_stays_refused() {
    mali_ref::assert_gap_or_compiles_ref("fmafuse_vs_u", "a constant fp16 does not hold");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused; pinned by constructor_second_stays_refused")]
fn constructor_second_matches_on_the_path() {
    mali_ref::assert_matches("fmafuse_vs_u");
}

#[test]
fn pair_inside_the_constant_stays_fused() {
    mali_ref::assert_matches("fmafuse_vs_t");
}
