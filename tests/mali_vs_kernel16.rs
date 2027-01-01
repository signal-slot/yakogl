// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vskern16_*` (plan #494, item
//! fix-vs-kernel16; V12 and V13 of docs/notes/mali-arithres-lowering.md):
//! dEQP-GLES2 vertex shaders whose mediump `tan`, `log` and `exp` the
//! vertex walk refused as `MaliError::Arithmetic`. Mesa keeps `sin`,
//! `cos`, `log2` and `exp2` fp32 kernels and computes the mediump
//! operations around them at 16 bits; `nir/kernel16.rs` builds that for a
//! scalar:
//!
//! - `tan`, `tan_lowp` (operator.angle_and_trigonometry.tan.{mediump,
//!   lowp}_float_vertex): both kernels narrowed, `FRCP.f16` of the cosine
//!   and one `FMA.v2f16`;
//! - `log` (operator.exponential.log.mediump_float_vertex): the narrowed
//!   `log2` times the half of `ln 2`;
//! - `exp` (operator.exponential.exp.mediump_float_vertex): the
//!   attribute's lane narrowed, the fp16 product with `log2 e`, its
//!   `F16_TO_F32` and the fp32 kernel.
//!
//! The `_vec2` references are the same built-ins of a `vec2`: Mesa narrows
//! the kernels' results together and joins the fp16 operations in pairs.
//! The shader NIR path gives Mesa's words. The old walks have not built it:
//! they stay refused at the walk's kernel checks
//! ("arithmetic other than +, -, * and a dot or matrix product"); the item
//! that lowers one there turns its pin into a byte-compare and adds the name
//! to the contract's lowered list.
//!
//! The pairs are verbatim from the `.qpa` of `tools/cts/deqp-es2-programs.sh`
//! (VK-GL-CTS 93bca018); the references are `tools/mali/deqp_ref.sh
//! --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_kernel16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const GAP: &str = "arithmetic other than +, -, * and a dot or matrix product";
const LOWERED: [&str; 4] = ["deqp_vskern16_tan", "deqp_vskern16_tan_lowp", "deqp_vskern16_log", "deqp_vskern16_exp"];

/// `sin(x) * (1.0 / cos(x))` at 16 bits around the two kernels.
#[test]
fn vs_kernel16_tan() {
    mali_ref::assert_matches("deqp_vskern16_tan");
}

/// A lowp `tan` is the mediump one.
#[test]
fn vs_kernel16_tan_lowp() {
    mali_ref::assert_matches("deqp_vskern16_tan_lowp");
}

/// `log2(x) * ln 2`, the product at 16 bits.
#[test]
fn vs_kernel16_log() {
    mali_ref::assert_matches("deqp_vskern16_log");
}

/// `exp2(x * log2 e)`, the product at 16 bits and widened for the kernel.
#[test]
fn vs_kernel16_exp() {
    mali_ref::assert_matches("deqp_vskern16_exp");
}

/// The `vec2` forms: byte-equal on the shader NIR path; the old walks keep
/// their refusal until their pairs are built.
#[test]
fn vs_kernel16_vec2_pins() {
    for name in ["deqp_vskern16_tan_vec2", "deqp_vskern16_log_vec2", "deqp_vskern16_exp_vec2"] {
        if cfg!(mali_snir) {
            mali_ref::assert_matches(name);
        } else {
            mali_ref::assert_gap_or_compiles_ref(name, GAP);
        }
    }
}

/// Every `deqp_vskern16_*` reference: the lowered ones stay byte-equal,
/// the others compile or are refused as a gap, never a back-end defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vskern16_", &LOWERED, &[]);
}
