// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vskern16_*` (plan #494, item
//! fix-vs-kernel16, causes V12 and V13): dEQP-GLES2 random vertex shaders
//! with mediump operations around a built-in's fp32 kernel (`exp2`, `log2`),
//! which the vertex walk's two kernel checks refused as
//! `MaliError::Arithmetic`: a mediump operation on a kernel's result, and a
//! mediump kernel of a computed operand
//! (`src/shaderc/online/mali/nir/kernel16.rs`).
//!
//! - `exponential_vertex_17`, `_45`: a mediump `sqrt` of an `exp2`'s
//!   narrowed result is `FRSQ.f16` and `FRCP.f16` (`_45` twice; its constant
//!   lanes fold as the two at 16 bits); byte-equal;
//! - `exponential_vertex_8`: `log2(exp2(v))` is `v`, here three constants
//!   and an fp16 uniform; byte-equal;
//! - `exponential_vertex_26`: `exp2(log2(v))` is `v`, and the mediump `log2`
//!   of the highp sum the varying narrowed reads the sum itself; byte-equal;
//! - `log_vec4`: `log` of an attribute's four lanes: the `log2`s narrowed in
//!   pairs, each pair one `FMA.v2f16` by ln 2; byte-equal (a pair written
//!   for this test, the first statements of `_10`);
//! - `exponential_vertex_52`: the same `sqrt` of four lanes. It compiles and
//!   differs from Mesa in one constant only, `log(206.375)` folded by the
//!   front end one ulp above glibc's `logf`, which is not this lowering's;
//! - `exponential_vertex_10`: passes the two checks and stops at the next
//!   one, a mediump `log2` of four computed lanes (the wide-kernel check, a
//!   later item's);
//! - `exponential_vertex_68`: still refused at the first check, a mediump
//!   `log2` of an `fpow`'s result (Mesa's `flog2(fpow(a, b))` rule, then a
//!   chain of constant products at 16 bits).
//!
//! The dEQP pairs are verbatim from the program store of
//! `tools/cts/deqp-es2-programs.sh` (VK-GL-CTS 93bca018); the references are
//! `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_kernel16
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusal both kernel checks and the wide-kernel check give.
const ARITHMETIC: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// The references this lowering makes byte-equal.
const LOWERED: [&str; 5] = [
    "deqp_vskern16_exponential_vertex_8",
    "deqp_vskern16_exponential_vertex_17",
    "deqp_vskern16_exponential_vertex_26",
    "deqp_vskern16_exponential_vertex_45",
    "deqp_vskern16_log_vec4",
];

/// `sqrt(sqrt(exp2(b)))`: the first `sqrt` halves the exponent at fp32, the
/// second is fp16 on the narrowed result.
#[test]
fn vs_kernel16_exponential_vertex_17() {
    mali_ref::assert_matches("deqp_vskern16_exponential_vertex_17");
}

/// Two fp16 `sqrt`s of a narrowed `exp2`, constant lanes folded at 16 bits.
#[test]
fn vs_kernel16_exponential_vertex_45() {
    mali_ref::assert_matches("deqp_vskern16_exponential_vertex_45");
}

/// `log2(exp2(vec4(true, 1, b, a)))` is the vector itself.
#[test]
fn vs_kernel16_exponential_vertex_8() {
    mali_ref::assert_matches("deqp_vskern16_exponential_vertex_8");
}

/// `exp2(log2(v))` is `v`; the mediump `log2` reads the highp sum.
#[test]
fn vs_kernel16_exponential_vertex_26() {
    mali_ref::assert_matches("deqp_vskern16_exponential_vertex_26");
}

/// `log` of a vec4: narrowed pairs, one `FMA.v2f16` by ln 2 a pair.
#[test]
fn vs_kernel16_log_vec4() {
    mali_ref::assert_matches("deqp_vskern16_log_vec4");
}

/// Past the two kernel checks; the wide-kernel check refuses it next.
#[test]
fn vs_kernel16_exponential_vertex_10() {
    mali_ref::assert_refused_ref("deqp_vskern16_exponential_vertex_10", ARITHMETIC);
}

/// Still refused: a mediump `log2` of an `fpow`'s result.
#[test]
fn vs_kernel16_exponential_vertex_68() {
    mali_ref::assert_refused_ref("deqp_vskern16_exponential_vertex_68", ARITHMETIC);
}

/// Every `deqp_vskern16_*` reference: the lowered ones stay byte-equal,
/// `_52` compiles, the others compile or are refused as a gap, never a
/// back-end defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vskern16_", &LOWERED, &["deqp_vskern16_exponential_vertex_52"]);
}
