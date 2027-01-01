// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES2 programs left refused as `MaliError::PrecisionUnknown`
//! after tests/mali_deqp_d/mali_deqp_precunknown.rs (plan #494, S3d NC-PREC-UNKNOWN):
//! the front end recorded `Prec::Unknown` for a pow/asin/acos argument
//! that is not a bare read of an input, a uniform or a transcendental of
//! one (lower.rs `full_width_args`), and the Mali back end refuses it
//! (nir/class.rs). Mesa 26.2.1 references drawn with
//! `tools/mali/deqp_ref.sh --instrument shim`; the pairs are verbatim from
//! `tools/cts/deqp-es2-programs.sh` at VK-GL-CTS 93bca01:
//!
//! - `deqp_precunknown_af76` (tests/mali_deqp_d/mali_deqp_precunknown.rs's reference)
//!   `random.all_features.fragment.76`: `asin(vec4(-1.5, k, -2, j) - f)`,
//!   a subtraction of two mediump locals. Their storage is 16-bit, so
//!   Mesa computes the difference at fp16 whatever NIR folds of it
//!   (`FADD_IMM.v2f16`, then `F16_TO_F32` into asin; lanes x and y fold
//!   through asin to constants): it keeps its Medium class (lower.rs
//!   `rounded16`).
//! - `deqp_precunk_av38` `random.all_features.vertex.38`:
//!   `asin(asin(tan(v_color)))`. The inner argument is a transcendental of
//!   the output read back (16-bit whatever NIR folds, `rounded16`). The
//!   outer argument is the inner asin's value: `nir_asin` of a 16-bit value
//!   returns the `nir_f2f16` of its 32-bit expansion and no rule removes
//!   `f2f32(f2f16(a))`, so the outer asin reads the fp16 value: Medium
//!   (lower.rs `full_width_result`). Mesa folds all of `v_color` to the
//!   constants (-0.0, 0, 0, 0).
//! - `deqp_precunk_av49` `random.all_features.vertex.49`:
//!   `tan(asin(sin(v_color)))`, which the same rule moves: it compiles
//!   byte-equal to Mesa.
//!
//! Neither af76 nor av38 refuses as `PrecisionUnknown` any more, and the
//! shader NIR path gives Mesa's words for both. [`PINS`] names each one's next
//! refusal on the old walks, a back-end gap. The step that lifts one there
//! drops its `#[ignore]` and its pin.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_prec_unknown_rest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The text of the refusal this item lifted.
const UNKNOWN: &str = "a value whose precision class the front end does not know";

/// Each reference's refusal by the old walks at this step (a part of its
/// `MaliError` message); both are byte-equal on the shader NIR path.
const PINS: &[(&str, &str)] = &[
    /* the vertex walk's transcendental kernel (nir/walk.rs, a `sin`/`cos`
     * of more than two lanes that are not one attribute's load: tan's
     * four lanes of `v_color`), met in the numbering walk of the late
     * fold and reported there (nir/build.rs) */
    ("deqp_precunk_av38", "attribute numbering waits for a fold"),
    /* the fragment Fsqrt of asin's expansion, `sqrt(1 - |x|)` of a
     * computed lane (nir_fs/instr_builtin.rs; Mesa: `FADD.f32`,
     * `FRSQ.f32`, `FRCP.f32`) */
    ("deqp_precunknown_af76", "arithmetic other than +, -, *"),
];

/// Every pin holds, neither program refuses as `PrecisionUnknown`, and
/// every reference of this family compiles (av49 byte-equal) or is
/// refused as a gap.
#[test]
fn pins_and_contract() {
    if cfg!(mali_snir) {
        PINS.iter().for_each(|(n, _)| mali_ref::assert_matches(n));
    } else {
        let moved: Vec<String> = PINS.iter().filter_map(|&(n, t)| mali_ref::refusal_change(n, t)).collect();
        assert!(moved.is_empty(), "{}", moved.join("\n"));
    }
    let unknown: Vec<String> = PINS
        .iter()
        .filter_map(|&(n, _)| match mali_ref::outcome(n) {
            Err(e) if e.contains(UNKNOWN) => Some(format!("{n}: {e}")),
            _ => None,
        })
        .collect();
    assert!(unknown.is_empty(), "{}", unknown.join("\n"));
    mali_ref::assert_contract("deqp_precunk_", &["av49"], &[]);
}

/// `asin(asin(tan(v_color)))` of the vertex output read back.
#[test]
#[cfg_attr(not(mali_snir), ignore = "refused as a gap; pinned by pins_and_contract")]
fn all_features_vertex_38() {
    mali_ref::assert_matches("deqp_precunk_av38");
}

/// `tan(asin(sin(v_color)))` of the vertex output read back.
#[test]
fn all_features_vertex_49() {
    mali_ref::assert_matches("deqp_precunk_av49");
}
