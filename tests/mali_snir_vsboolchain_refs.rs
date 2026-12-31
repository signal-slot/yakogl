// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! deqp_vsboolchain_rnd41 and rnd8 against their Mesa 26.2.1 references
//! (`tools/mali/testdata/deqp_vsboolchain_rnd{41,8}.expect.json`, drawn with
//! `tools/mali/deqp_ref.sh`, shim instrument): the old walks refuse their
//! fragment shader at the gl_FragColor lane, the shader NIR path gives
//! Mesa's words, the whole pair, read by the rule `either` of
//! tools/mali/route.sh (a struct uniform's members are unset in the draw, so
//! the words are equal with the draw's values or with every uniform 0). The
//! pin runs with the feature only.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_vsboolchain_refs
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", mali_snir))]
mod mali_ref;

/// The pair `name` on the route, EQUAL to its reference under `either`.
fn assert_equal(name: &str) {
    let r = mali_ref::Reference::load(name);
    /* a build that reports ES 2.0 reads the cube look-ups of rnd41's vertex
     * shader as six array layers (docs/notes/mali-cube-noseam.md), other
     * words than Mesa's: its fragment stage alone is compared there, by the
     * same rule */
    if cfg!(feature = "report-es2") && r.vs.contains("textureCube") {
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
        let fragment = |members_set| {
            let mut d = mali_ref::differences_members(&r, &pair, members_set);
            d.retain(|d| d.starts_with("fs"));
            d
        };
        let d = fragment(true);
        assert!(d.is_empty() || fragment(false).is_empty(), "{name}: the fragment stage differs:\n{}", d.join("\n"));
        return;
    }
    let m = mali_ref::measure(&r.vs, &r.fs, Some(&r.json), mali_ref::Rule::Either);
    assert_eq!(m.verdict, "EQUAL", "{name}: {}", m.detail);
}

#[test]
fn deqp_vsboolchain_rnd41_matches_its_reference() {
    assert_equal("deqp_vsboolchain_rnd41");
}

#[test]
fn deqp_vsboolchain_rnd8_matches_its_reference() {
    assert_equal("deqp_vsboolchain_rnd8");
}
