// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//!
//! glmark2-es2 `bump:bump-render=height` (scene 11, fs 77c5 with its vertex
//! shader) on the Mali (plan #435 item bump-lower), against the Mesa 26.2.1
//! G610 drm-shim reference `tools/mali/testdata/deqp_glbump_height`
//! (`--uniform-values`), byte for byte in every region. The fragment
//! program is the TEX_MULTI lit colour beside highp taps
//! (`nir_fs/coords16.rs` `lit_taps`, docs/notes/mali-tex-multi.md section
//! 6) with the last two of Mesa's forms:
//!
//! - the colour's `vec4` lanes as NIR keeps them, (r, g) and (b, a) one
//!   operation each though r, g and b are equal (`lit_lanes16`:
//!   `FMA.v2f16 r2, u5.w0, r1.h00, 0x2E660000.h11` by `0x311e311e`, then
//!   `FMA.v2f16 r1, u5.w1, r1^.h00, r3^` by `0x3c00311e`);
//! - the constant taken up the dots' z product, `(n.z * C) * rsq`
//!   (`lit_chain16`, nir_opt_algebraic.py:2394).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_glbump
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The whole bump height pair: the vertex shader's normal, tangent and
/// bitangent, the three height-map taps, the bent normal, its two clamped
/// dots, `pow(.., 100.0)` and the colour.
#[test]
fn glbump_height_matches_its_reference() {
    mali_ref::assert_matches("deqp_glbump_height");
}
