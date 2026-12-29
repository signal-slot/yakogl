// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL's fold of a constant constructor whose arguments are divisions,
//! glmark2 terrain fs `1637`'s `const vec2 C = vec2(1.0 / 6.0, 1.0 /
//! 3.0)` (cause 1 of docs/notes/mali-fs-arith.md 5.10), on the shader NIR
//! path (feature `mali-shader-nir`, issue #11251; the owner's rule of
//! 2026-12-20 keeps new shapes out of the old walks), against the Mesa
//! 26.2.1 drm-shim references `tools/mali/testdata/gm2_terrconst_1` and
//! `_2` (plan #508 snir-const-div; the note's section 5.11).
//!
//! The front end recorded each argument as a constructor's argument
//! (`Origin::CtorArg`) and so lost the division's own origin, divisor
//! included; `glsl_const` refused it. It is now `Origin::CtorDiv`, which
//! keeps the divisor, and `glsl_const` divides as GLSL does where it
//! evaluates the constructor (ast_function.cpp:2442-2453).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_gm2_terrain_constdiv
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_gm2_terrain_constdiv
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use std::sync::{Mutex, MutexGuard};

/// One test at a time: the compiler's scratch arena and record cache are
/// process-wide ([`mali_ref::compile_pair`] locks its own calls only).
static COMPILING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

/// gm2_terrconst_1: 1637's own constant, mediump, read whole by a
/// product with the varying; gm2_terrconst_2: highp, `vec2(5.0 / K, 9.0 /
/// 5.0)` with `const float K = 3.0`, a divisor that is a `const` variable
/// beside a literal one. Each fp32 quotient (`0x3fd55555`, `0x3fe66666`)
/// is one bit below the dividend times the divisor's reciprocal, and Mesa
/// loads the quotient.
const CONSTDIV: [&str; 2] = ["gm2_terrconst_1", "gm2_terrconst_2"];

/// Each reference is Mesa's words in every region, through the product
/// (glLinkProgram takes the program on the shader NIR path).
#[cfg(mali_snir)]
#[test]
fn a_constant_constructor_of_divisions_matches_mesa_on_the_shader_nir_path() {
    let _one = one_at_a_time();
    for name in CONSTDIV {
        mali_ref::assert_matches(name);
    }
}

/// On the old walks the same references compile or stay a gap (no new
/// shape goes there, docs/notes/mali-shader-nir.md); never a defect.
#[cfg(not(mali_snir))]
#[test]
fn the_old_walks_keep_a_gap_or_compile() {
    let _one = one_at_a_time();
    let broken: Vec<String> = CONSTDIV
        .iter()
        .filter_map(|n| match mali_ref::outcome(n) {
            Err(e) if !mali_ref::is_gap(&e) => Some(format!("{n}: refused with no gap's message: {e}")),
            _ => None,
        })
        .collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
