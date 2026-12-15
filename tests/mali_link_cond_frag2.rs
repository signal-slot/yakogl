// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 shaders.random.conditionals.fragment.2 links on the Mali and
//! is byte-equal to Mesa 26.2.1 (plan #494 item fix-link-cond-frag2, U-4
//! of ledger-c4; refused "a varying at different offsets ('k')" in the
//! OK3572-C slice at 989d4818).
//!
//! The fragment shader stores the colour three times. The second store,
//! under `if (bool(o))` of a global `float o = vec2(float(true),
//! bool(0.75)).t` (1.0), reads `gl_FragColor.wzxy * j` and sets `e =
//! k.t`. The last store, `vec4(f, e, d, c) * b + (a)`, replaces both
//! earlier ones. Mesa folds the condition true, drops the first two stores
//! and their loads of `p` and `j`, and its vertex shader stores `b` (offset
//! 0) and `k` (offset 16) alone. Main's tip already links the pair at those
//! offsets: cfdead.rs folds the constant float condition (36c00d1ce,
//! fix-constfloat-cond, which the slice's commit 989d4818 predates), so
//! the refusal is not seen at main's tip.
//!
//! What still differed was the fragment words of the last store's z,w
//! lanes. GLSL packs the constructor's constants `f`, `d`, `c` into one
//! constant `k`, so the pair reads `k.yz` across two 16-bit pairs, and
//! `nir_lower_alu_width` cuts the product into lanes. The lanes are joined
//! again only after the late fusion, so Mesa writes `FMA.v2f16 r2, u2.w0,
//! r2^, 0x0.neg` and `FADD_IMM.v2f16 r1, r2^, #0xC6003C00`, while the walk
//! fused the addend into one `FMA.v2f16` (nir_fs/unfused.rs).
//!
//! The pair is the dEQP shaders verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh`). The reference
//! `tools/mali/testdata/deqp_link_cond_frag2` was drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`. The pair goes through
//! `mali_ref::route` (glCompileShader of each stage, `compile_vs_linked`,
//! `link`), and each region is compared with the reference.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_link_cond_frag2
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const REFERENCE: &str = "deqp_link_cond_frag2";

/// The program links (no step refuses), and the vertex shader, its
/// varying program and the fragment shader are Mesa's words, FAU words and
/// facts: `b` and `k` at Mesa's offsets in both stages.
#[test]
fn cond_frag2_links_byte_equal_to_mesa() {
    let r = mali_ref::Reference::load(REFERENCE);
    let route = mali_ref::route(&r.vs, &r.fs);
    let pair = match &route.program {
        Ok(p) => p,
        Err(e) => panic!("{REFERENCE}: refused at {:?}: {}", e.step, e.log),
    };
    let d = mali_ref::differences(&r, pair);
    assert!(d.is_empty(), "{REFERENCE}: differs from Mesa:\n{}", d.join("\n"));
}
