// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex `atan` and `atan(y, x)` on the Mali (VF2 of plan #494's
//! design-vs-fma-plain): the front end's expansion (builtin_call.rs) is
//! built by the vertex walk as Mesa's `nir_atan` / `nir_atan2`
//! (`src/shaderc/online/mali/nir/atan_vs.rs`) instead of being refused as a
//! built-in's fused multiply-add, against Mesa 26.2.1 drm-shim references
//! (`tools/mali/deqp_ref.sh --instrument shim`, `.nir.sha` by
//! `tools/mali/nir_refs.sh 'deqp_vsatan_*'`). The `deqp_vsatan_*` pairs are
//! dEQP's `operator.angle_and_trigonometry.atan*.highp_*_vertex`, verbatim
//! from the program set of `tools/cts/deqp-es2-programs.sh`; the other
//! references are the ones `mali_deqp_fmaloc`, `mali_deqp_fmares2` and
//! `mali_deqp_kfold` hold for the same family.
//!
//! Three verdicts are pinned: byte-equal to Mesa ([`BYTE_EQUAL`]), compiles
//! with Mesa's instructions in another order or form ([`COMPILES`]), and
//! refused by name where Mesa's form is fp16, which this fp32 arm does not
//! build ([`FP16`]). None is refused as a fused multiply-add.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_fma_atan
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusal this family had: `MaliError::FusedMultiplyAdd`'s message.
const FMA: &str = "a fused multiply-add other than a matrix product's";

/// Highp `atan` of a float, a vec2, a vec3 and a vec4, `atan(y, x)` of
/// vec2s, vec3s and vec4s, and `random.all_features.vertex.95` (an `atan`
/// of a vec4 with three constant lanes): Mesa's words.
const BYTE_EQUAL: &[&str] = &[
    "deqp_fmaloc_fma_atan",
    "deqp_vsatan_atan_highp_vec2",
    "deqp_fmares2_k10_atan_highp_vec3",
    "deqp_vsatan_atan_highp_vec4",
    "deqp_vsatan_atan2_highp_vec2",
    "deqp_vsatan_atan2_highp_vec3",
    "deqp_fmares2_k10_atan2_highp_vec4",
    "deqp_fmares2_k10_random_allfeat95",
];

/// Compiles, not byte-equal. The scalar `atan(y, x)` has Mesa's
/// instructions with the second attribute's load and the final `fneg` one
/// place away; `random.trigonometric.vertex.17` is an `atan` of a
/// `float(bool)` lane, whose polynomial Mesa's algebraic pass rewrites.
const COMPILES: &[&str] = &["deqp_fmaloc_fma_atan2", "deqp_kfold_k5_random_trig17_vs"];

/// A mediump `atan`: Mesa's is fp16 (`FMA.v2f16`, `FRCP.f16`, `MUX.v2i16`;
/// K11 of docs/notes/mali-fmares2-lowering.md). Refused by name as
/// arithmetic, the next step of this family.
const FP16: &[&str] = &[
    "deqp_fmares2_k11_atan_mediump_vec4",
    "deqp_fmares2_k11_atan2_mediump_vec3",
    "deqp_kfold_k5_atan_mediump_vec2_vs",
    "deqp_kfold_k5_atan2_mediump_vs",
];

#[test]
fn highp_atan_is_byte_equal_to_mesa() {
    for name in BYTE_EQUAL {
        mali_ref::assert_matches(name);
    }
}

#[test]
fn the_other_highp_forms_compile() {
    for name in COMPILES {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => println!("{name}: byte-equal now; move it to BYTE_EQUAL"),
            Ok(_) => {}
            Err(e) => panic!("{name}: refused: {e}"),
        }
    }
}

#[test]
fn mediump_atan_is_refused_by_name_not_as_a_multiply_add() {
    for name in FP16 {
        match mali_ref::outcome(name) {
            Ok(_) => println!("{name}: compiles now; pin its verdict"),
            Err(e) => {
                assert!(!e.contains(FMA), "{name}: still refused as a fused multiply-add: {e}");
                assert!(mali_ref::is_gap(&e), "{name}: refused with no gap's message: {e}");
            }
        }
    }
}
