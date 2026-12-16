// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vs_foldfloat_*` (plan #494, item
//! fix-vs-foldfloat, cause U4): dEQP-GLES2 random vertex shaders whose
//! `sin` and `cos` of constants the vertex walk (`mali/nir.rs` `walk`) left
//! to `fold::fold_float`, which refused them as `MaliError::Arithmetic`.
//! Mesa folds them with the host's `sinf` and `cosf` (glibc's,
//! `docs/notes/mali-libm-fold.md` section 1); `fold_float` now computes
//! glibc's bits for a binary32 below 120 in magnitude (fold.rs `sincosf`,
//! checked there against the host's).
//!
//! - `trigonometric_2` (random.trigonometric.vertex.2): `sin(cos(1.5))`,
//!   `sin(1.5)`, `sin(float(true))` and the `tan`s of `b` fold, and the program is
//!   byte-equal to Mesa's;
//! - `all_features_12` (random.all_features.vertex.12): its `sin`s of
//!   constants fold, and the vertex walk stops later: past the built-ins'
//!   fused multiply-adds (fmavs-trig-lower2), at an operation outside the
//!   arithmetic lowered (`MaliError` "arithmetic other than +, -, * and a dot
//!   or matrix product"). The item that lowers that one turns this pin into
//!   a byte-compare and adds the name to the contract's lowered list.
//!
//! The pairs are verbatim from the `.qpa` of `tools/mali/deqp-host-measure.sh`
//! (VK-GL-CTS 93bca018); the references are `tools/mali/deqp_ref.sh
//! --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_foldfloat
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `sin` and `cos` of constants fold to glibc's bits: byte-equal.
#[test]
fn vs_foldfloat_trigonometric_2() {
    mali_ref::assert_matches("deqp_vs_foldfloat_trigonometric_2");
}

/// The `sin`s of constants fold; the next refusal is a later lowering's.
#[test]
fn vs_foldfloat_all_features_12() {
    mali_ref::assert_gap_or_compiles_ref(
        "deqp_vs_foldfloat_all_features_12",
        "arithmetic other than +, -, * and a dot or matrix product",
    );
}

/// Every `deqp_vs_foldfloat_*` reference: the lowered one stays byte-equal,
/// the other compiles or is refused as a gap, never a back-end defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vs_foldfloat_", &["deqp_vs_foldfloat_trigonometric_2"], &[]);
}
