// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gm2_fsarith2_6 on the Mali's shader NIR path (feature `mali-shader-nir`,
//! issue #11251, item snir-fsarith2-6): both stages compile to Mesa
//! 26.2.1's words (tools/mali/testdata `gm2_fsarith2_6.expect.json`).
//!
//! Its fragment shader is the first corner and simplex ordering of
//! glmark2 terrain's 3D noise, `g = step(x0.yzx, x0.xyz)` on mediump
//! values. The translation's NIR differed from Mesa's at the `ssa` point
//! (tools/mali/nir_refs.sh texts) in three ways, and the fragment words
//! had two words more than Mesa's from word 17 (`FCMP_OR.m1` and a
//! `MUX` where Mesa has `FCMP_OR.f1`):
//!
//! - step's `gequal` is an `fge` that preserves infinities
//!   (glsl_to_nir.cpp:2488-2489);
//! - the lowered body's `ret(t)` of the 16-bit `t` is a 32-bit `lowerp`
//!   (lower_precision.cpp:1196-1222), which the 16-bit `step_retval`
//!   takes through `f2fmp`; with a float's `t` grafted into its read;
//! - the argument `x0.xyz` is an `ir_swizzle`, a tree of its own, so
//!   `f2f32` and `f2fmp` of it, where a bare `x0` is read as it is
//!   (lower_precision.cpp:835-843): the front end records which arguments
//!   of a built-in call the source wrote as a swizzle
//!   (`ir::Origin::Builtin`'s `swizzled`).
//!
//! This pins the words on the product's route, as tools/mali/route.sh
//! takes it (`mali_ref::assert_matches`).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_fsarith2_6
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

/// gm2_fsarith2_6: both stages are Mesa's words.
#[test]
fn fsarith2_6() {
    mali_ref::assert_matches("gm2_fsarith2_6");
}
