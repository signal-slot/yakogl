// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! reference `tools/mali/testdata/deqp_linkvs_cond37` (plan #494, item
//! fix-cond37): dEQP-GLES2 shaders.random.conditionals.combined.37, the pair
//! verbatim (`tools/mali/testdata/deqp_shapes/rest2_varylink_noattr37`),
//! drawn with `tools/mali/deqp_ref.sh` (Mesa's G610 drm-shim).
//!
//! Its float varying `g` is set from a folded vector swizzle and then, on
//! one side of an `if`, from a folded `float(q)`. The link's constant pass
//! (`vs_constants`) refused the pair with `ControlFlow` while a varying's
//! store kept the source's lanes past its declared one (a `sel` of an undef
//! at the join), and the link then refused it with
//! `VaryingNotFromAttribute`; nir.rs's `StoreOutput` keeps a varying's
//! declared components only. `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_linkvs_cond37
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// conditionals.combined.37: the link propagates `g`'s constant 2.0 into
/// the fragment shader, byte-equal to Mesa.
#[test]
fn cond37() {
    mali_ref::assert_matches("deqp_linkvs_cond37");
}
