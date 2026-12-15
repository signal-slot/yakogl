// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment `if` on a vector `==` / `!=` (`nir_fs/fs_reduce.rs`), against
//! the Mesa 26.2.1 drm-shim references (issue #28599, item fix-fs-reduce):
//!
//! - `deqp_fs_reduce_min_ne` and `deqp_fs_reduce_min_eq`: `if (v_a.zxwy !=
//!   u_b)` / `==` of a mediump varying and a mediump uniform, selecting
//!   between two uniforms. The reduction is Mesa's `lower_reduction`
//!   chain of fp16 compares from the last lane, each merged right after it
//!   (`FCMP_OR.v2f16.ne.m1`, `FCMP_OR.v2f16.ne.m1`, `LSHIFT_OR.v2i16`, ...;
//!   `.eq` and `LSHIFT_AND.v2i16` for `==`), the `if` a `MUX.v2i16` per
//!   pair on its low half. Both byte for byte; the `!=` was refused as
//!   Arithmetic (the `Fne` arm took two varyings' lanes alone), the `==`
//!   as FsOperandForm (a flattened `if` read one compare alone).
//! - `deqp_fs_reduce_cond20`: `dEQP-GLES2.functional.shaders.random.
//!   conditionals.combined.20` as dEQP writes it (the boards' text: the
//!   sizes the OK3572-C slice records with its refusal, 1745 and 412
//!   bytes). Its `vec4(e, d, c, c).zxwy != b` is a varying against fp16-
//!   exact constants, which Mesa compares at fp32 (`FCMP_OR.f32.ne.m1 r2,
//!   0x0, r3^, r2^`, the merges fused into the compares, then `i2i16`). The
//!   fragment shader no longer stops at the compare (Arithmetic); it stops
//!   at its `if`: a 32-bit merge as a flattened mediump `if`'s condition
//!   is not lowered (`walk_if16`), and the side reads a varying
//!   (ctrl-fs-select32's shape). [`COND20`] pins that refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_fs_reduce
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// combined.20's refusal now: the fragment `if` on the 32-bit merge.
const COND20: &str = "control flow (if, a loop, a return before the end)";

#[test]
fn ne_of_varying_and_uniform_matches() {
    mali_ref::assert_matches("deqp_fs_reduce_min_ne");
}

#[test]
fn eq_of_varying_and_uniform_matches() {
    mali_ref::assert_matches("deqp_fs_reduce_min_eq");
}

/// combined.20 passes the compare and is refused at its `if`, not as
/// Arithmetic.
#[test]
fn cond20_passes_the_compare() {
    if let Some(change) = mali_ref::refusal_change("deqp_fs_reduce_cond20", COND20) {
        panic!("{change}");
    }
}
