//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_fssel_*` (plan #435, items
//! fssel-refs and fssel-lower): the fragment selects that the int-op walk
//! refused at nir_fs/instr_int.rs (the generic arithmetic refusal) when
//! fssel-refs drew them. Mesa reduces a bool select (`bcsel(a, true, b)`
//! is `ior`, nir_opt_algebraic.py:978; `bcsel(a, 1.0, b2f(b))` is
//! `b2f(bcsel(a, true, b))`, :929) and selects what is left with
//! `MUX.i16` (`bi_mux_to(.., BI_MUX_INT_ZERO)`, bifrost_compile.c:2967).
//! `tests/mali_ref` does the compare.
//!
//! `contract` checks every `deqp_fssel_*` reference on disk
//! (`mali_ref::assert_contract`): each of [`LOWERED`] stays byte-equal,
//! every other one compiles or is refused as a gap. [`STAYS_REFUSED`]
//! names those no path takes yet, and why.
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) the program of each of [`SNIR_LOWERED`] is byte-equal
//! too.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fssel
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The references that compile byte-equal, without the `deqp_fssel_`
/// prefix.
const LOWERED: &[&str] = &["bool_bool", "int_int", "vec_vec"];

/// The references the shader NIR path compiles byte-equal, which the old
/// path refuses: `iter_count`, a `while` bound of a select of computed int
/// arms, Mesa's control flow (M4); `atan`, `atan(x)` of a mediump lane,
/// GLSL's `ir_unop_atan` built as glsl_to_nir's `nir_atan`
/// (nir_builtin_builder.c:251-298: fabs, fle, frcp, bcsel, the ffma
/// polynomial, copysign; src/shaderc/online/nir/builtins/atan.rs).
const SNIR_LOWERED: &[&str] = &["iter_count", "atan"];

/// The references no path gives Mesa's words for yet, and why. The old
/// walks take no new shape (owner, 2026-12-20; issue #11251): each is
/// lowered on the shader NIR path, whose refusal is named.
const STAYS_REFUSED: &[&str] = &[
    /* `atan(y, x)`: `ir_binop_atan2`, `nir_atan2` (:301-) with its signed
     * zero and infinity math; the same snir refusal */
    "atan2",
    /* `faceforward(N, I, Nref)` of vec2: an `if_tree` of two returns
     * (builtin_functions.cpp:7203-7214), a select after GLSL's jump
     * lowering; snir: "a call to faceforward (Mesa's body is not
     * translated yet, S10c)" */
    "faceforward",
];

/// [`LOWERED`], and [`SNIR_LOWERED`] with the shader NIR path.
fn lowered() -> Vec<&'static str> {
    let mut v = LOWERED.to_vec();
    if cfg!(feature = "mali-shader-nir") {
        v.extend_from_slice(SNIR_LOWERED);
    }
    v
}

/// `in0 ? in1 : in2` of three compares, written as `float(res)`: the
/// reduced bool select, `b2f` of it.
#[test]
fn bool_bool() {
    mali_ref::assert_matches("deqp_fssel_bool_bool");
}

/// `in0 ? in1 : in2` of two mediump `ivec2` arms, converted back to
/// floats.
#[test]
fn int_int() {
    mali_ref::assert_matches("deqp_fssel_int_int");
}

/// `in0 ? in1 : in2` of two mediump `vec2` arms by one bool.
#[test]
fn vec_vec() {
    mali_ref::assert_matches("deqp_fssel_vec_vec");
}

/// `while (i < (ub_true ? one * ui_three : 0))`: the shader NIR path's.
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "the old path's; pinned by contract")]
fn iter_count() {
    mali_ref::assert_matches("deqp_fssel_iter_count");
}

/// `atan(x)` of a mediump lane: the shader NIR path's `nir_atan`.
#[test]
#[cfg_attr(not(feature = "mali-shader-nir"), ignore = "the old path's; pinned by contract")]
fn atan() {
    mali_ref::assert_matches("deqp_fssel_atan");
}

#[test]
fn contract() {
    mali_ref::assert_contract("deqp_fssel_", &lowered(), &[]);
}

/// Each of [`STAYS_REFUSED`] is still not byte-equal: when a path takes
/// one, it moves to [`LOWERED`] or [`SNIR_LOWERED`] with a test of its
/// own.
#[test]
fn stays_refused() {
    let mut moved = Vec::new();
    for n in STAYS_REFUSED {
        if let Ok(d) = mali_ref::outcome(&format!("deqp_fssel_{n}")) {
            if d.is_empty() {
                moved.push(*n);
            }
        }
    }
    assert!(moved.is_empty(), "byte-equal now, move to LOWERED: {moved:?}");
}
