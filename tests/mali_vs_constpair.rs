// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump vertex sum whose 16-bit lane pair holds a computed lane next
//! to a constant (plan #494 item fix-vs-constpair, design-matrix contract
//! C12): dEQP's `shaders.matrix.{pre,post}_{increment,decrement}.dynamic_
//! {lowp,mediump}_mat{2,3,4}_vertex` end in `vec4(.., z, 1.0) + vec4(..,
//! z', 0.0)`, whose (z, w) pair was refused as `Fp16Inexact`. Mesa 26.2.1
//! builds the pair as `MKVEC.v2i16` of the lane and the constant's fp16
//! half from a uniform word, then one `FADD.v2f16` (`nir/alu16.rs`
//! `vs_alu16`). Byte-compared against the drm-shim references
//! `tools/mali/testdata/deqp_vs_constpair_*` (`tools/mali/deqp_ref.sh
//! --instrument shim`), whose sources are verbatim from the dEQP-GLES2
//! programs of VK-GL-CTS 93bca018 (`tools/cts/deqp-es2-programs.sh`):
//!
//! - `pre_inc_mediump_mat2`: `pre_increment.dynamic_mediump_mat2_vertex`;
//! - `post_dec_lowp_mat4`: `post_decrement.dynamic_lowp_mat4_vertex`;
//! - `pre_dec_mediump_mat3`: `pre_decrement.dynamic_mediump_mat3_vertex`.
//!
//! The matrix's own `++`/`--` is fp16 too: Mesa narrows every column of
//! the mediump or lowp matrix attribute at the local's assignment
//! (`V2F32_TO_V2F16`, a lone lane `FADD.f32 r.h0`), then adds the constant
//! per pair (`FADD_IMM.v2f16 .., #0xBC00BC00`; `nir/ops16.rs`
//! `vs_fmul16_input`, now for a sum of a matrix column too).
//!
//! `post_dec_lowp_mat4` compiles but is not yet byte-equal (its test is
//! ignored with the cause): its `res[1].yzw` swizzles cross a 16-bit pair,
//! which Mesa cuts into one-lane sums, it sums the old value `res` at
//! fp16 from the narrowed columns, and it narrows only the lanes read.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_constpair
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

#[test]
fn pre_increment_mediump_mat2_matches_its_reference() {
    mali_ref::assert_matches("deqp_vs_constpair_pre_inc_mediump_mat2");
}

#[test]
#[ignore = "differs: the vec3 column sums of the old value (res[0].xyz + res[1].yzw + ..) are fp32 here, fp16 in Mesa, cut into one-lane sums where a swizzle crosses a 16-bit pair; Mesa narrows only the column lanes read"]
fn post_decrement_lowp_mat4_matches_its_reference() {
    mali_ref::assert_matches("deqp_vs_constpair_post_dec_lowp_mat4");
}

#[test]
fn pre_decrement_mediump_mat3_matches_its_reference() {
    mali_ref::assert_matches("deqp_vs_constpair_pre_dec_mediump_mat3");
}

/// The three pairs compile: none refuses as `Fp16Inexact` ("a constant
/// fp16 does not hold") any more, the mat4 one included.
#[test]
fn the_matrix_increments_compile() {
    for name in [
        "deqp_vs_constpair_pre_inc_mediump_mat2",
        "deqp_vs_constpair_post_dec_lowp_mat4",
        "deqp_vs_constpair_pre_dec_mediump_mat3",
    ] {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
            panic!("{name}: refused: {e}");
        }
    }
}
