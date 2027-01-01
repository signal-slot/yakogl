// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A scalar built-in of a constant in a mediump fragment shader that the
//! GLSL passes rewrote (plan #494, item fix-fs-builtin16-pairs), against
//! the Mesa 26.2.1 drm-shim references `tools/mali/testdata/deqp_b16pairs_*`,
//! byte for byte.
//!
//! glsl.rs keeps no exact widths (`ir::Module::lanes_of`) for a fragment
//! stage it rewrote (a reassociated constant product, a run-time index
//! ladder, a -0.0 compare), so `builtin16` (nir_fs/fold.rs) read the
//! `inversesqrt` or `sqrt` of a constant as four lanes of one half, which
//! its pair check took for two equal lanes of different pairs and refused
//! as `MaliError::Arithmetic`. Lanes whose pairs are the same two halves
//! now fold; two equal lanes of pairs that differ (fsvec_nconst_mediump's
//! `normalize(vec3(1.0, 2.0, 2.0)) * v.x`) stay refused by the old walks
//! (byte-equal on the shader NIR path).
//!
//! - `rsq`: `inversesqrt(4.0) * b` beside `2.0 * (e * 3.0)`;
//! - `sqrt`: the same with `sqrt(2.0)`;
//! - `constglobal`: all_features.fragment.14's `const float g =
//!   float((ivec2(-9, true).x)) * float(float(inversesqrt(4.0)))`;
//! - `frag13`: `shaders.random.all_features.fragment.13` verbatim (the
//!   pair of deqp_negzero_constglobal_fs). It passes builtin16 and stops
//!   later on the old walks, at `exp2` of a constant
//!   (nir_fs/instr_builtin.rs): `contract` holds it as a gap there until that
//!   is lowered. The shader NIR path is byte-equal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_builtin16_pairs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal.
const MATCHED: &[&str] = &["rsq", "sqrt", "constglobal"];

#[test]
fn builtin16_splat_rsq() {
    mali_ref::assert_matches("deqp_b16pairs_rsq");
}

#[test]
fn builtin16_splat_sqrt() {
    mali_ref::assert_matches("deqp_b16pairs_sqrt");
}

#[test]
fn builtin16_splat_constglobal() {
    mali_ref::assert_matches("deqp_b16pairs_constglobal");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; checked by contract")]
fn builtin16_frag13() {
    mali_ref::assert_matches("deqp_b16pairs_frag13");
}

/// Two equal halves of pairs that differ: byte-equal on the shader NIR
/// path; the old walks refuse them (the pair graph would read z's product
/// from the y lane).
#[test]
fn equal_lanes_of_different_pairs_stay_refused() {
    if cfg!(mali_snir) {
        mali_ref::assert_matches("fsvec_nconst_mediump");
    } else {
        mali_ref::assert_gap_or_compiles_ref("fsvec_nconst_mediump", "arithmetic other than");
    }
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_b16pairs_", MATCHED, &[]);
}
