// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The four dEQP-GLES2 cases whose first refusal was
//! `MaliError::PrecisionUnknown` because the front end records no class for
//! an `asin` argument (plan #494 design-smallfam contract C-d,
//! docs/notes/mali-precision-frontend.md 2.2 S3), with their Mesa 26.2.1
//! references `tools/mali/testdata/deqp_precunknown_*`, drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`. The pairs are verbatim from
//! `tools/cts/deqp-es2-programs.sh` at VK-GL-CTS 93bca01:
//!
//! - `tv23` `random.trigonometric.vertex.23`: `asin(sin(d))`, `d` a uniform
//! - `av87` `random.all_features.vertex.87`: `asin(exp2(y).zwyx)`, `y` a uniform
//! - `tf51` `random.trigonometric.fragment.51`: `asin(gl_FragColor - vec4(c, -8, b, a))`
//! - `af76` `random.all_features.fragment.76`: `asin(vec4(-1.5, k, -2, j) - f)`
//!
//! The shader NIR path compiles all four byte-equal. What follows is the old
//! walks': lower.rs `full_width_args` keeps the class of a transcendental of a
//! value that varies (`Lower::varies_through`): Mesa reads it as the value of
//! its own tree (tv23: the `fsin` of each lane of `F16_TO_F32 u5.w1.h0` at
//! fp32, then `asin` at fp32, no rounding between them). They compile tv23 to
//! Mesa's words. av87's `exp2` is read by an `asin`, so the vertex walk's
//! kernel of an fp16 uniform refuses it as the vertex `asin` lowering's
//! `FusedMultiplyAdd` (nir/kernel_uni16.rs). The two fragment arguments are a
//! subtraction of two operands, which NIR's algebra may fold (fifth review
//! B-G), so they stayed `PrecisionUnknown`; af76's, a difference of two
//! mediump locals (16-bit storage), keeps its class since nc-prec-unknown
//! (tests/mali_prec_unknown_rest.rs) and stops at the highp `sign` of asin's
//! expansion, which takes no constant lane (nir_fs/sign32.rs); tf51's reads
//! `gl_FragColor` back and stays. Mesa builds them at fp16 with the constant
//! lanes folded at fp16 (tf51: `FADD.v2f16`, `0xBC00BC00`), then
//! `F16_TO_F32` into `asin`. [`PINS`] names each refused case's refusal. The
//! step that lifts one drops its `#[ignore]` and its pin.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_d mali_deqp_precunknown::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

/// Each reference's refusal at this step (a part of its `MaliError`
/// message).
const PINS: &[(&str, &str)] = &[
    /* the vertex `asin` of an `exp2` (nir/kernel_uni16.rs) */
    ("deqp_precunknown_av87", "a fused multiply-add other than a matrix product's"),
    /* a two-operand argument: still no class (lower.rs `varies_through`) */
    ("deqp_precunknown_tf51", "a value whose precision class the front end does not know"),
    /* a difference of two 16-bit locals keeps its class (lower.rs
     * `rounded16`): the highp `sign` of asin's expansion with a constant
     * lane (nir_fs/sign32.rs) */
    ("deqp_precunknown_af76", "arithmetic other than +, -, *"),
];

/// Byte-equal on the shader NIR path only; the old walks refuse them ([`PINS`]).
#[cfg(mali_snir)]
const SNIR_LOWERED: &[&str] = &["deqp_precunknown_av87", "deqp_precunknown_tf51", "deqp_precunknown_af76"];
#[cfg(not(mali_snir))]
const SNIR_LOWERED: &[&str] = &[];

/// Every pin holds, and every reference on disk compiles or is refused as a
/// gap, never a back-end defect or a panic.
#[test]
fn pins_and_contract() {
    let moved: Vec<String> = PINS
        .iter()
        .filter(|p| !SNIR_LOWERED.contains(&p.0))
        .filter_map(|&(n, t)| mali_ref::refusal_change(n, t))
        .collect();
    assert!(moved.is_empty(), "{}", moved.join("\n"));
    mali_ref::assert_contract("deqp_precunknown_", SNIR_LOWERED, &[]);
}

/// `asin(sin(d))` of a mediump uniform vec4 into a mediump varying.
#[test]
fn trigonometric_vertex_23() {
    mali_ref::assert_matches("deqp_precunknown_tv23");
}

/// `asin(exp2(y).zwyx)` of a mediump uniform vec4.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; pinned by pins_and_contract")]
fn all_features_vertex_87() {
    mali_ref::assert_matches("deqp_precunknown_av87");
}

/// `asin` of a vector difference with three constant lanes.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; pinned by pins_and_contract")]
fn trigonometric_fragment_51() {
    mali_ref::assert_matches("deqp_precunknown_tf51");
}

/// `asin` of a vector difference with three constant lanes, in an `if`.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; pinned by pins_and_contract")]
fn all_features_fragment_76() {
    mali_ref::assert_matches("deqp_precunknown_af76");
}
