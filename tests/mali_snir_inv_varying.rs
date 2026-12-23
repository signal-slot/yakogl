// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The invariance programs whose varying is a `refract` of a `distance`
//! (dEQP-GLES2 `invariance.highp.subexpression_precision_lowp`), on the
//! Mali's shader NIR path (feature `mali-shader-nir`, issue #11251):
//! `refract(unrelated1, unrelated0, distance(unrelated0, unrelated1))`
//! into a lowp varying beside an invariant highp `gl_Position`. The old
//! walks refuse both; the new path gives Mesa 26.2.1's words in every
//! region, against the committed drm-shim references.
//!
//! GLSL makes the `distance` call as its own `ir_call` statement into
//! `distance_retval` (ast_function.cpp:667-687 `generate_call`), and
//! `refract`'s body reads `eta`, a copy of that argument, four times, so
//! tree grafting leaves the statement where it is: distance's body comes
//! before refract's `dot(N, I)`. The translation made it at the body's
//! first read of `eta`, after that dot product; the varying program's NIR
//! had the two in the other order, and the scheduler and register
//! allocation gave 67 words where Mesa has 69 (Mesa's ends with two more
//! `MOV.i32` of the last store's address). nir/from_ir/call.rs
//! `Tx::retval_args` now makes such a call before the body.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_inv_varying
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// `invariance.highp.subexpression_precision_lowp`, as the fmares K7
/// family harvested it.
#[test]
fn fmares_k7_inv_highp_lowp() {
    mali_ref::assert_matches("deqp_fmares_k7_inv_highp_lowp");
}

/// The same case, as the fmavs family harvested it.
#[test]
fn fmavs_inv_hp_sub_lowp() {
    mali_ref::assert_matches("deqp_fmavs_inv_hp_sub_lowp");
}
