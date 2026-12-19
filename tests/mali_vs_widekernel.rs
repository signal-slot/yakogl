// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_vswidek_*` (plan #494, item
//! fix-vs-widekernel): dEQP-GLES2 vertex shaders with a built-in's fp32
//! kernel of a mediump float uniform, which the vertex walk's kernel
//! checks refused as `MaliError::Arithmetic` (a kernel of more lanes than
//! one attribute's load, a kernel of a computed operand). Mesa loads each
//! lane of the uniform's FAU word, widens it (`F16_TO_F32 u5.w1.h0`) and
//! runs the fp32 kernel lane by lane; `nir/kernel_uni16.rs` lets the walk
//! take that operand:
//!
//! - `tv23` (random.trigonometric.vertex.23, `asin(sin(d))`), `tv14`
//!   (random.trigonometric.vertex.14, `sin(vec4(b, false, false, a))`) and
//!   `tv59` (random.trigonometric.vertex.59, `sin(a)`): byte-equal;
//! - `av87` (random.all_features.vertex.87, `asin(exp2(y).zwyx)`): its
//!   kernels are Mesa's, but `exp2`'s result is never negative, so Mesa's
//!   range analysis folds `build_asin`'s `|x|` and `sign(x)` of it, a form
//!   of the vertex `asin` lowering not built yet. It is refused by that
//!   lowering's name (`MaliError::FusedMultiplyAdd`);
//! - `av42` (random.all_features.vertex.42): past its `exp2(j)` of a
//!   uniform, its `exp2(vec4(c, a, b, a))` of int lanes is Mesa's
//!   `ldexp(1.0, a)` (`LDEXP.f32`, nir_opt_algebraic.py `fexp2(i2f(a))`),
//!   not built yet: refused as `MaliError::AlgebraicForm`.
//!
//! The item that builds one of the refused forms turns its pin into a
//! byte-compare and adds the name to `LOWERED`.
//!
//! The pairs are verbatim from `tools/cts/deqp-es2-programs.sh` at
//! VK-GL-CTS 93bca01 (tv23 and av87 as `deqp_precunknown_{tv23,av87}`);
//! the references are `tools/mali/deqp_ref.sh --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs_widekernel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

const LOWERED: [&str; 3] = ["deqp_vswidek_tv23", "deqp_vswidek_tv14", "deqp_vswidek_tv59"];

/// Each refused reference and a part of its refusal's message.
const PINS: [(&str, &str); 2] = [
    /* the vertex `asin` of a value Mesa knows is not negative
     * (`MaliError::FusedMultiplyAdd`) */
    ("deqp_vswidek_av87", "a fused multiply-add other than a matrix product's"),
    /* `exp2` of an int's float, Mesa's `ldexp` (`MaliError::AlgebraicForm`) */
    ("deqp_vswidek_av42", "a shape Mesa's algebraic rules rewrite"),
];

/// `asin(sin(d))`: four `F16_TO_F32` lanes of the uniform, each one's fp32
/// `sin`, then the fp32 `asin`.
#[test]
fn vs_widekernel_tv23() {
    mali_ref::assert_matches("deqp_vswidek_tv23");
}

/// `sin` of a vector of a uniform's lane, constants and an int's float.
#[test]
fn vs_widekernel_tv14() {
    mali_ref::assert_matches("deqp_vswidek_tv14");
}

/// `sin` of a mediump uniform `vec4`.
#[test]
fn vs_widekernel_tv59() {
    mali_ref::assert_matches("deqp_vswidek_tv59");
}

/// The refused references stay refused at their pinned step: past the
/// kernel checks, never compiled to words that are not Mesa's.
#[test]
fn vs_widekernel_pins() {
    let mut broken = Vec::new();
    for (name, text) in PINS {
        match mali_ref::outcome(name) {
            Err(e) if e.contains(text) => {}
            Err(e) => broken.push(format!("{name}: refused at another step: {e}")),
            Ok(d) if d.is_empty() => {
                broken.push(format!("{name}: byte-equal now: turn its pin into assert_matches and add it to LOWERED"))
            }
            Ok(d) => broken.push(format!("{name}: compiles, not byte-equal: {}", d[0])),
        }
    }
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Every `deqp_vswidek_*` reference: the lowered ones stay byte-equal, the
/// others compile or are refused as a gap, never a back-end defect.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_vswidek_", &LOWERED, &[]);
}
