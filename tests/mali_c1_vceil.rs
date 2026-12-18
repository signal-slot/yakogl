// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mediump and lowp vertex `ceil` (plan #494 item fix-c1-vceil16, the
//! ceil part of contracts-c1-rest's contract V-CEILSIGN): dEQP's
//! `shaders.operator.common_functions.ceil.{lowp,mediump}_{float,vec2,vec3,
//! vec4}_vertex` were refused as `Arithmetic` by the vertex walk's
//! catch-all, whose `ceil` arm took only a highp lane. Mesa 26.2.1 computes
//! them at 16 bits, `FROUND.v2f16.rtp` of the narrowed lanes;
//! `nir/ceilsign16.rs` `vs_ceil16` builds those nodes. Every case is
//! byte-compared against its drm-shim reference (`tools/mali/deqp_ref.sh
//! --instrument shim`), whose sources are verbatim from the dEQP-GLES2
//! programs of VK-GL-CTS 93bca01 (`tools/cts/deqp-es2-programs.sh`):
//! `deqp_c1_vceil_<precision>_<shape>` is
//! `common_functions.ceil.<precision>_<shape>_vertex`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vceil
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const SHAPES: [&str; 4] = ["float", "vec2", "vec3", "vec4"];

#[test]
fn the_mediump_shapes_match_mesa() {
    for shape in SHAPES {
        mali_ref::assert_matches(&format!("deqp_c1_vceil_mediump_{shape}"));
    }
}

#[test]
fn the_lowp_shapes_match_mesa() {
    for shape in SHAPES {
        mali_ref::assert_matches(&format!("deqp_c1_vceil_lowp_{shape}"));
    }
}

/// Mesa's lowp words are its mediump ones: GLSL ES 1.00's lowp is
/// lowered as mediump, so one lowering serves both.
#[test]
fn a_lowp_reference_is_its_mediump_one() {
    let regions = |name: &str| {
        let json = mali_ref::Reference::load(name).json;
        json[json.find("\"regions\"").expect("the regions")..].to_string()
    };
    for shape in SHAPES {
        let (l, m) = (format!("deqp_c1_vceil_lowp_{shape}"), format!("deqp_c1_vceil_mediump_{shape}"));
        assert_eq!(regions(&l), regions(&m), "{l} against {m}");
    }
}
