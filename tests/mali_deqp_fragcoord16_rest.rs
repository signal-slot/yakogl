// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! S3d NC-FRAGCOORD16: `random.exponential.fragment.15` (plan #494 item
//! nc-fragcoord16), the fragment `exp()` of a vec4 whose lanes are
//! `int()` conversions, refused by `Fs::alu16` as `FragCoordMediump` though
//! the program never reads `gl_FragCoord`
//! (docs/notes/mali-fragcoord-mediump.md; Mesa 26.2.1 lower_precision.cpp).
//! Reference `tools/mali/testdata/deqp_fcoord16_exp15` drawn by
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fragcoord16_rest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `Fs::alu16` no longer refuses the fp16 vector `exp` (it was refused as
/// `FragCoordMediump` with no gl_FragCoord read); the program now reaches
/// the colour-pair builder (`vectorise.rs` `lane_tree`, a `ColourForm`
/// gap: the pairs of four distinct `exp` lanes, owned by fix-c1-fexp16).
/// It must be byte-equal or stop at that gap, and never at the old one.
#[test]
fn exponential_fragment_15() {
    let name = "deqp_fcoord16_exp15";
    let r = mali_ref::Reference::load(name);
    match mali_ref::compile_pair(&r.vs, &r.fs).map(|pair| mali_ref::differences(&r, &pair)) {
        Ok(d) => assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n")),
        Err(e) => {
            assert!(!e.contains("gl_FragCoord"), "{name}: refused at the old gap: {e}");
            assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}");
            println!("{name}: next refusal: {e}");
        }
    }
}
