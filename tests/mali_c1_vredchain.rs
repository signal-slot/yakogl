// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Vertex `==` / `!=` of two vecN or ivecN whose lanes are computed on both
//! sides (plan #494 item fix-c1-vredchain, tipmeasure-c1's contract
//! V-RED-CHAIN): dEQP's `shaders.operator.binary_operator.{equal,
//! not_equal}.{lowp,mediump,highp}_{vec,ivec}{2,3,4}_vertex` and the
//! `shaders.random.*` vertex programs with such a compare were refused as
//! `Arithmetic` at the end of `nir/reduce.rs` `vs_reduce`, whose arms took
//! a constant vector on one side. Mesa 26.2.1's `lower_reduction` cuts the
//! `ball_fequalN` / `ball_iequalN` / `bany_fnequalN` / `bany_inequalN`
//! into its lanes, last lane first, an `iand` / `ior` chain of 32-bit
//! compares; `nir/red_chain.rs` `vs_red_chain` builds that chain.
//! Byte-compared against the drm-shim references
//! `tools/mali/testdata/deqp_c1_vredchain_*` (`tools/mali/deqp_ref.sh
//! --instrument shim`), whose sources are verbatim from the dEQP-GLES2
//! programs of VK-GL-CTS 93bca018 (`tools/cts/deqp-es2-programs.sh`):
//! `<eq|ne>_<precision>_<shape>` is `binary_operator.<equal|not_equal>.
//! <precision>_<shape>_vertex`, and `rnd_<group>_<stage>_<n>` is
//! `shaders.random.<group>.<stage>.<n>`.
//!
//! Every operator shape and the random programs of [`EQUAL`] are
//! byte-equal. The random programs of [`DIFFERS`] compile, their
//! reduction chain as Mesa's where one is left, but not to Mesa's words:
//! what differs is outside the reduction (a varying lane the link makes
//! constant, a product with a constant 0, the order of unrelated
//! conversions), the work of other items.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vredchain
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The operator shapes: `<op>_<precision>_<type><n>`.
fn operator_shapes() -> Vec<String> {
    let mut v = Vec::new();
    for op in ["eq", "ne"] {
        for p in ["lowp", "mediump", "highp"] {
            for t in ["vec", "ivec"] {
                for n in 2..=4 {
                    v.push(format!("deqp_c1_vredchain_{op}_{p}_{t}{n}"));
                }
            }
        }
    }
    v
}

/// The random programs this lowering makes byte-equal.
const EQUAL: &[&str] = &[
    "deqp_c1_vredchain_rnd_conditionals_combined_27",
    "deqp_c1_vredchain_rnd_conditionals_combined_34",
    "deqp_c1_vredchain_rnd_conditionals_vertex_20",
    "deqp_c1_vredchain_rnd_conditionals_vertex_88",
    "deqp_c1_vredchain_rnd_conditionals_vertex_94",
];

/// The random programs that compile, not yet to Mesa's words.
const DIFFERS: &[&str] = &[
    "deqp_c1_vredchain_rnd_all_features_vertex_32",
    "deqp_c1_vredchain_rnd_all_features_vertex_52",
    "deqp_c1_vredchain_rnd_conditionals_combined_59",
    "deqp_c1_vredchain_rnd_conditionals_combined_84",
    "deqp_c1_vredchain_rnd_conditionals_vertex_0",
    "deqp_c1_vredchain_rnd_conditionals_vertex_15",
    "deqp_c1_vredchain_rnd_conditionals_vertex_17",
    "deqp_c1_vredchain_rnd_conditionals_vertex_23",
    "deqp_c1_vredchain_rnd_conditionals_vertex_44",
    "deqp_c1_vredchain_rnd_conditionals_vertex_5",
];

#[test]
fn the_operator_shapes_match_mesa() {
    for name in operator_shapes() {
        mali_ref::assert_matches(&name);
    }
}

#[test]
fn the_equal_random_programs_match_mesa() {
    for name in EQUAL {
        mali_ref::assert_matches(name);
    }
}

/// Each of the other random programs compiles: none is refused as
/// `Arithmetic` (or anything else) any more.
#[test]
fn the_other_random_programs_compile() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
            panic!("{name}: refused: {e}");
        }
    }
}

#[test]
#[ignore = "differs outside the reduction chain: a varying lane the link makes constant, a product with a constant 0, the order of unrelated conversions"]
fn the_other_random_programs_match_mesa() {
    for name in DIFFERS {
        mali_ref::assert_matches(name);
    }
}

/// A bvec reduction and a lane compared with itself stay refused: they
/// are not this chain's (item fix-c1-vredbool, struct locals).
#[test]
fn a_self_compare_stays_refused() {
    let vs = "attribute highp vec4 a_position;\nattribute highp vec4 a_in0;\nvarying mediump vec4 v_color;\n\
              void main()\n{\n    gl_Position = a_position;\n    highp vec3 a = a_in0.zxy;\n    bool res = a == a;\n\
              mediump vec4 color = vec4(0.0, 0.0, 0.0, 1.0);\n    color.x = float(res);\n    v_color = color;\n}\n";
    let fs = "varying mediump vec4 v_color;\nvoid main()\n{\n    gl_FragColor = v_color;\n}\n";
    assert!(mali_ref::compile_pair(vs, fs).is_err());
}
