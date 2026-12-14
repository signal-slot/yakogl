// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_linkvs_varying7` (plan #494, item
//! fix-varying7): dEQP-GLES2 shaders.linkage.varying_7, the pair of
//! `data/gles2/shaders/linkage.test` with its declarations written out,
//! drawn with `tools/mali/deqp_ref.sh` (Mesa's G610 drm-shim).
//!
//! The vertex shader sets the float varying `var` on one side of an `if`
//! only (`if (u_false) var = 1.0;`), and the fragment shader reads it on one
//! side of its own `if`, so its record compiled alone is marked
//! `undef_inputs` and needs the link's constants. The link's constant pass
//! (nir.rs `vs_join`) refused a varying set on one side and never before
//! with `ControlFlow`, and the link then refused the program with
//! `ControlFlowAtLink`. The phi of such a varying has an undef source,
//! which nir_opt_remove_phis drops: the join is the one side's 1.0, which
//! the link folds into the fragment shader. `tests/mali_ref` does the
//! compare.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_linkvs_varying7
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// linkage.varying_7: the link propagates `var`'s constant 1.0 into the
/// fragment shader, byte-equal to Mesa.
#[test]
fn varying7() {
    mali_ref::assert_matches("deqp_linkvs_varying7");
}
