// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The run-time switch on the route to the Mali's shader NIR path
//! (`mali_codegen::set_shader_nir_route`, docs/notes/mali-shader-nir.md
//! section 7.1) in a `host-test` build of the old walks (`mali-old-walks`): off, as
//! every test starts, the product is the old path alone; on, glLinkProgram
//! asks the shader NIR path for the program, as the build with the feature
//! does (the glmark2 board build, tests/mali_glmark2_corpus.rs).
//!
//! The pair is gm2_terrarith_4 (tools/mali/testdata): the old walks refuse
//! its fragment shader at glCompileShader as a gap (a shape no lowering
//! there takes), the shader NIR path takes the program with Mesa 26.2.1's
//! words (tests/mali_gm2_terrain_minmax.rs).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks --test mali_snir_route_switch
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "host-test", not(mali_snir)))]
#[path = "../mali_ref/mod.rs"]
mod mali_ref;

use yakogl::shaderc::online::mali_codegen::{set_shader_nir_route, shader_nir_route};

const PAIR: &str = "gm2_terrarith_4";

#[test]
fn the_switch_routes_the_link_through_the_shader_nir_path() {
    let r = mali_ref::Reference::load(PAIR);
    assert!(!shader_nir_route(), "a test thread starts on the old path");
    let refusal = match mali_ref::route(&r.vs, &r.fs).program {
        Ok(_) => panic!("{PAIR}: the old path compiles it"),
        Err(e) => e,
    };
    let e = refusal.text();
    assert_eq!(refusal.step, mali_ref::Step::Fragment, "{PAIR}: refused at the fragment shader's compile: {e}");
    assert!(mali_ref::is_gap(&e), "{PAIR}: refused as a gap of the old walks: {e}");

    assert!(!set_shader_nir_route(true), "the switch was off");
    mali_ref::assert_matches(PAIR);
    assert!(set_shader_nir_route(false), "the switch was on");
    assert!(!shader_nir_route());
}
