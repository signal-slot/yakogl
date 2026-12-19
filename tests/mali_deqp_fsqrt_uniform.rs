// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for a
//! mediump fragment `sqrt` or `inversesqrt` of a uniform lane or of a
//! lane of a product with an int uniform's float (plan #494, item
//! nc-fsqrt-uni; tipmeasure-s3d's contract NC-FSQRT-UNI). The Frsq/Fsqrt
//! arm of `nir_fs/instr_builtin.rs` took a uniform's fp16 half for
//! `inversesqrt` only and refused it under `sqrt` as Arithmetic.
//!
//! Mesa's route is `lower_fsqrt` (nir_opt_algebraic.py, `fsqrt` to
//! `frcp(frsq(a))`, bifrost's `.lower_fsqrt`): `FRSQ.f16` on the uniform's
//! half in place (`FRSQ.f16 r0, u2.w0.h11`), then `FRCP.f16` of it, one
//! lane each, as for a computed lane. An int uniform's float times a
//! constant is a lane the walk computed, which the arm already took; Mesa
//! keeps that vector at fp32 (`S32_TO_F32`, `FMA.f32`, then `FRSQ.f32`
//! and `FRCP.f32`, deqp_fsqrtu_{sqrt,rsq}_intprod), and the pair graph
//! still refuses an operation that reads an int uniform's float
//! (`nir_fs/operands.rs`, FsOperandForm, fix-fsopform-cmp-int's form):
//! those two references are gaps here.
//!
//! The `deqp_fsqrtu_*` references are drawn with `tools/mali/deqp_ref.sh`
//! (the shim, `--uniform-values`): the reduced shapes (Signal Slot) and
//! two dEQP programs of the S3d slice taken from the host run's .qpa,
//! `random.exponential.fragment.0` (`sqrt(vec4(2, d, c, b) * a)`) and
//! `random.all_features.fragment.0` (`sqrt(l)` of a uniform vec2). Those
//! two are still refused here by other arms (the constant lanes of
//! fix-fs-constbuiltin, `log`/`atan` of a computed lane) and are kept as
//! gaps ([`references_compile_or_are_gaps`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_fsqrt_uniform
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One test per reference: the test's name, then the reference.
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
        /// Every pinned reference.
        const LOWERED: &[&str] = &[$($name),*];
    };
}

pinned! {
    /// `sqrt(u)` of a uniform vec4: four `FRSQ.f16` on the uniform's
    /// halves, each then `FRCP.f16`.
    sqrt_uvec4 => "deqp_fsqrtu_sqrt_uvec4";
    /// `vec4(sqrt(u), d, d, d)` of a uniform float.
    sqrt_ufloat => "deqp_fsqrtu_sqrt_ufloat";
    /// `sqrt(l).xyxy` of a uniform vec2 (all_features.fragment.0's
    /// `sqrt(l)`).
    sqrt_uvec2 => "deqp_fsqrtu_sqrt_uvec2";
    /// `sqrt(vec4(l.x, d, l.y, d))`: uniform lanes beside varying lanes.
    sqrt_umix => "deqp_fsqrtu_sqrt_umix";
    /// `inversesqrt(u)` of a uniform vec4: `FRSQ.f16` alone.
    rsq_uvec4 => "deqp_fsqrtu_rsq_uvec4";
}

/// Every `deqp_fsqrtu_*` reference compiles byte-equal (the pinned ones)
/// or is refused as a gap: `sqrt_intprod` and `rsq_intprod` (an int
/// uniform's float read by a product, FsOperandForm),
/// `random.exponential.fragment.0` (the constant
/// lanes of `sqrt(vec4(2, d, c, b) * a)`, fix-fs-constbuiltin, then `log`
/// of a computed lane) and `random.all_features.fragment.0` (`atan`'s
/// `frcp` of a computed lane after the `sqrt(l)` look-up).
#[test]
fn references_compile_or_are_gaps() {
    mali_ref::assert_contract("deqp_fsqrtu_", LOWERED, &[]);
}
