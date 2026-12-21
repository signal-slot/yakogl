// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_bs_contract_a_*` (plan #494 item
//! fix-bs-contract-a, contract A of the sites-basic-shader analysis): a
//! vertex `if (p == q)` of two highp float vectors that no constant
//! decides. Both vertex shaders were refused as Arithmetic at the end of
//! `nir/reduce.rs` `vs_reduce`; its last arm, `vs_red_chain`
//! (src/shaderc/online/mali/nir/red_chain.rs, item fix-c1-vredchain),
//! now cuts `ball_fequalN` into its lanes last lane first and joins the
//! `feq`s with `iand`, as Mesa's `lower_reduction` does. This test holds
//! the two dEQP cases to Mesa's words.
//!
//! Each reference is drawn with `tools/mali/deqp_ref.sh --instrument shim`:
//!
//! - `33`, `54`: dEQP-GLES2 fragment_ops.interaction.basic_shader.33 and
//!   .54 verbatim (their `.license` names the case). Their fragment
//!   shaders leave the selected varying unread, so the linked program has
//!   no varying shader and the reduction is gone: these show the cases
//!   compile and link to Mesa's words;
//! - `33_live`, `54_live`: the same vertex shaders with a fragment shader
//!   of ours that reads the varying (`d.xzxz`, the two lanes the select
//!   leaves computed, and `k`), so the reduction is in the varying
//!   shader: `s == vec2(-3.0, -0.5)` of an attribute against two
//!   different constants, and `p == o` of two vec4 attributes.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_bs_contract_a
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn basic_shader_33() {
    mali_ref::assert_matches("deqp_bs_contract_a_33");
}

#[test]
fn basic_shader_54() {
    mali_ref::assert_matches("deqp_bs_contract_a_54");
}

#[test]
fn basic_shader_33_live() {
    mali_ref::assert_matches("deqp_bs_contract_a_33_live");
}

#[test]
fn basic_shader_54_live() {
    mali_ref::assert_matches("deqp_bs_contract_a_54_live");
}
