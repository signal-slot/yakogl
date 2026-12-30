// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mediump and lowp vertex `ceil` and `sign` (plan #494 item
//! fix-c1-vceilsign, contracts-c1-rest's contract V-CEILSIGN): dEQP's
//! `shaders.operator.common_functions.{ceil,sign}.{lowp,mediump}_{float,
//! vec2,vec3,vec4}_vertex` were refused as `Arithmetic` by the vertex
//! walk's catch-all, whose `ceil` and `sign` arms took only a highp lane.
//! Mesa 26.2.1 computes them at 16 bits: `ceil` is `FROUND.v2f16.rtp`,
//! `sign` two `FCMP_OR.v2f16.lt` (`0 < x`, `x < 0`), their `b2f`s and
//! `FADD.v2f16 a, b.neg`; `nir/ceilsign16.rs` `vs_ceilsign16` builds those
//! nodes. Every case is byte-compared against its drm-shim reference
//! (`tools/mali/deqp_ref.sh --instrument shim`), whose sources are
//! verbatim from the dEQP-GLES2 programs of VK-GL-CTS 93bca018
//! (`tools/cts/deqp-es2-programs.sh`): `deqp_c1_vceilsign_<op>_<precision>
//! _<shape>` is `common_functions.<op>.<precision>_<shape>_vertex`. The
//! `mediump_float` ones are `deqp_arith_op_common_{ceil,sign}_vs_mediump`
//! (`tests/mali_deqp_a/mali_deqp_arith.rs`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vceilsign
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const OPS: [&str; 2] = ["ceil", "sign"];
const SHAPES: [&str; 4] = ["float", "vec2", "vec3", "vec4"];

/// The reference of `common_functions.<op>.<precision>_<shape>_vertex`.
fn reference(op: &str, precision: &str, shape: &str) -> String {
    match (precision, shape) {
        ("mediump", "float") => format!("deqp_arith_op_common_{op}_vs_mediump"),
        _ => format!("deqp_c1_vceilsign_{op}_{precision}_{shape}"),
    }
}

#[test]
fn the_mediump_shapes_match_mesa() {
    for op in OPS {
        for shape in SHAPES {
            mali_ref::assert_matches(&reference(op, "mediump", shape));
        }
    }
}

#[test]
fn the_lowp_shapes_match_mesa() {
    for op in OPS {
        for shape in SHAPES {
            mali_ref::assert_matches(&reference(op, "lowp", shape));
        }
    }
}

/// Mesa's lowp words are its mediump ones: GLSL ES 1.00's lowp is
/// lowered as mediump, so one lowering serves both.
#[test]
fn a_lowp_reference_is_its_mediump_one() {
    for op in OPS {
        for shape in SHAPES {
            let (l, m) = (reference(op, "lowp", shape), reference(op, "mediump", shape));
            let regions = |name: &str| {
                let json = mali_ref::Reference::load(name).json;
                json[json.find("\"regions\"").expect("the regions")..].to_string()
            };
            assert_eq!(regions(&l), regions(&m), "{l} against {m}");
        }
    }
}
