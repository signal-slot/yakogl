// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Mediump and lowp vertex `min`, `max` and `clamp` of computed operands
//! (plan #494 item fix-c1-vminmax, tipmeasure-c1's contract V-MINMAX):
//! dEQP's `shaders.operator.common_functions.{min,max,clamp}.{lowp,
//! mediump}_*_vertex` were refused as `Arithmetic` in `nir/div_clamp.rs`
//! `vs_clamp`, whose arm took only a constant bound. Mesa 26.2.1 makes each
//! an fp16 `FMAX.v2f16` / `FMIN.v2f16` of the operands' narrowed halves;
//! `vs_minmax16` builds it one lane at a time. Byte-compared against the
//! drm-shim references `tools/mali/testdata/deqp_c1_vminmax_*`
//! (`tools/mali/deqp_ref.sh --instrument shim`), whose sources are verbatim
//! from the dEQP-GLES2 programs of VK-GL-CTS 93bca018
//! (`tools/cts/deqp-es2-programs.sh`): `<op>_<precision>_<shape>` is
//! `common_functions.<op>.<precision>_<shape>_vertex`. The `mediump_float`
//! ones are `deqp_arith_op_common_{min,max,clamp}_vs_mediump`
//! (`tests/mali_deqp_a/mali_deqp_arith.rs`). Mesa's lowp references are the mediump
//! ones word for word, so a vector shape keeps only its mediump one.
//!
//! A scalar operation ([`EQUAL`]) is byte-equal. A vector one ([`DIFFERS`])
//! compiles to the same fp16 arithmetic but not to Mesa's words: Mesa
//! narrows every attribute lane the operation reads before it (an aligned
//! pair read whole in one `V2F32_TO_V2F16`) and computes two lanes in one
//! `FMAX.v2f16` where the operands are pairs (`r1^, r2.h00` of a vector
//! and a float); a lane-by-lane arm sees one lane at a time and narrows
//! each where it is read. That is the walk arm's work, left open.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_vminmax
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references this lowering makes byte-equal: the scalar shapes.
const EQUAL: &[&str] = &[
    "deqp_arith_op_common_clamp_vs_mediump",
    "deqp_arith_op_common_max_vs_mediump",
    "deqp_arith_op_common_min_vs_mediump",
    "deqp_c1_vminmax_clamp_lowp_float",
    "deqp_c1_vminmax_max_lowp_float",
    "deqp_c1_vminmax_min_lowp_float",
];

/// The vector shapes: they compile, not yet to Mesa's words.
const DIFFERS: &[&str] = &[
    "deqp_c1_vminmax_clamp_mediump_vec2",
    "deqp_c1_vminmax_clamp_mediump_vec2_float",
    "deqp_c1_vminmax_clamp_mediump_vec3",
    "deqp_c1_vminmax_clamp_mediump_vec3_float",
    "deqp_c1_vminmax_clamp_mediump_vec4",
    "deqp_c1_vminmax_clamp_mediump_vec4_float",
    "deqp_c1_vminmax_max_mediump_vec2",
    "deqp_c1_vminmax_max_mediump_vec2_float",
    "deqp_c1_vminmax_max_mediump_vec3",
    "deqp_c1_vminmax_max_mediump_vec3_float",
    "deqp_c1_vminmax_max_mediump_vec4",
    "deqp_c1_vminmax_max_mediump_vec4_float",
    "deqp_c1_vminmax_min_mediump_vec2",
    "deqp_c1_vminmax_min_mediump_vec2_float",
    "deqp_c1_vminmax_min_mediump_vec3",
    "deqp_c1_vminmax_min_mediump_vec3_float",
    "deqp_c1_vminmax_min_mediump_vec4",
    "deqp_c1_vminmax_min_mediump_vec4_float",
];

#[test]
fn the_scalar_shapes_match_mesa() {
    for name in EQUAL {
        mali_ref::assert_matches(name);
    }
}

/// Each vector shape compiles: none is refused as `Arithmetic` (or
/// anything else) any more.
#[test]
fn the_vector_shapes_compile() {
    for name in DIFFERS {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = mali_ref::compile_pair(&r.vs, &r.fs) {
            panic!("{name}: refused: {e}");
        }
    }
}

#[test]
#[ignore = "differs: Mesa narrows the attribute lanes first (aligned pairs in one V2F32_TO_V2F16) and pairs the lanes of FMAX.v2f16/FMIN.v2f16; vs_minmax16 builds one lane at a time"]
fn the_vector_shapes_match_mesa() {
    for name in DIFFERS {
        mali_ref::assert_matches(name);
    }
}
