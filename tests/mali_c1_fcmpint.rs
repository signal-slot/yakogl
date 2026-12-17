// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of every `tools/mali/testdata/deqp_c1_fcmpint_*` reference
//! (Mesa 26.2.1 on drm-shim, `tools/mali/deqp_ref.sh <vert> <frag> <prefix>
//! --instrument shim`, `.nir.sha` by `tools/mali/nir_refs.sh`) against the
//! Mali online compiler: a mediump fragment shader's float compare of an
//! integer's float with a mediump varying's lane (plan #494 item
//! `fix-c1-fcmpint`, tipmeasure-c1's contract F-CMPINT).
//!
//! `vec4(c, o, c, n) == vec4(m, l, a, k)` of `dEQP-GLES2.functional.
//! fragment_ops.interaction.basic_shader.91` (`deqp_fsint3_basic91`,
//! `tests/mali_deqp_fsint3.rs`) was refused as `MaliError::IntValue` in
//! `nir_fs/instr_float.rs`: lane 2 is `c == float(a)`, `c` a mediump
//! varying and `a` an int uniform. The compare is fp32 (lower_precision
//! lowers no conversion from an integer), and the varying's narrowing
//! widened again is the fp32 load itself (`f2f32(f2fmp(a@32))` is `a`,
//! nir_opt_algebraic.py:1991): `S32_TO_F32 r0, u2.w0`, `LD_VAR_BUF_IMM.f32
//! @r1`, `FCMP_OR.f32.eq.m1 r0, r1^, r0^, 0x0`, no `F16_TO_F32`
//! (`nir_fs/cmp_int.rs`).
//!
//! | reference | shape | verdict at the tip |
//! |---|---|---|
//! | `eq` | the compare alone, `vec4(j == float(l) ? 1.0 : 0.0)` | byte-equal |
//! | `le` | its `<=` form, `vec4(float(l) <= j ? 1.0 : 0.0)` | byte-equal |
//!
//! `basic_shader.91` itself no longer refuses at the compare. It is refused
//! next at its `if` (`nir_fs/walk_if.rs`, control flow): two lanes of the
//! `==` are constant false, which Mesa folds (`iand(a, false)` is false,
//! the `if` and the compare gone from its words), and the reduction here
//! (`Fs::mask_op`) keeps the `iand` chain. That is not this item's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcmpint
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that are byte-equal: each has a plain test below.
const MATCHED: &[&str] = &["eq", "le"];

/// `vec4(j == float(l) ? 1.0 : 0.0)`: `FCMP_OR.f32.eq.m1` of the fp32 load
/// and the integer's float, then `MUX.v2i16` of the two constants.
#[test]
fn eq() {
    mali_ref::assert_matches("deqp_c1_fcmpint_eq");
}

/// `vec4(float(l) <= j ? 1.0 : 0.0)`: `FCMP_OR.f32.ge.m1`, the load first.
#[test]
fn le() {
    mali_ref::assert_matches("deqp_c1_fcmpint_le");
}

/// `basic_shader.91` is past its compare: byte-equal, or refused by
/// something other than the integer's float.
#[test]
fn basic91_is_past_the_compare() {
    if let Err(e) = mali_ref::outcome("deqp_fsint3_basic91") {
        assert!(mali_ref::is_gap(&e), "refused with no gap's message: {e}");
        assert!(!e.contains("an integer or boolean value"), "still refused at the compare: {e}");
    }
}

/// The contract of every `deqp_c1_fcmpint_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_c1_fcmpint_", MATCHED, &[]);
}
