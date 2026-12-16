// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contract F-KBUILTIN (plan #494, item
//! fix-c1-fkbuiltin): the operator suite's colour word of one built-in
//! lane beside a constant (`color.yz = res`, `color.x = res`), which the
//! pair graph refused at `vectorise`'s last arm (ColourForm).
//!
//! - A constant, then a lane of `abs`, `ceil`, `floor`, `sqrt` (`frcp` of
//!   the `frsq`), `inversesqrt` or a highp `step` (an fp32 compare of
//!   highp varying lanes) as an operand or a colour word:
//!   `const_then_lane` (`nir_fs/conversions.rs`), the lane alone and the
//!   constant first, `MKVEC.v2i16 0x0.h0, x.h0`.
//! - `clamp` of vec2s, each lane's `FMAX.v2f16`/`FMIN.v2f16` on `.h00`
//!   (`clamp_paired` `Some(false)`); `clamp(vec2, float, float)`, one
//!   `FMIN.v2f16` of both lanes whose halves the two words read
//!   (`clamp_paired` `Some(true)`, `vectorise`).
//! - `exp2` of a varying's lane beside a constant (`exp2_lane`: the
//!   expansion on the load's fp32 word, narrowed alone) and `exp` of one
//!   beside 0.0 (`U16_TO_U32` of the narrowed value).
//!
//! The `deqp_c1_fkbuiltin_*` references are the dEQP programs of the host
//! run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The other five are committed references of the same
//! programs, byte for byte. Two of the drawn references are of cases still
//! refused (step.lowp_float_vec2 and exp.mediump_vec2, see
//! [`references_compile_or_are_gaps`]).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fkbuiltin
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// One test per case: the test's name, then the reference
/// (`dEQP-GLES2.functional.shaders.operator.` the case's prefix).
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
    /// `common_functions.abs.lowp_vec2_fragment`: `FADD.v2f16 r1, r1^.abs.h00,
    /// 0x0.neg`, then `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`.
    abs_lp => "deqp_c1_fkbuiltin_abs_lowp_vec2";
    /// `common_functions.abs.mediump_vec2_fragment`.
    abs_mp => "deqp_c1_fkbuiltin_abs_mediump_vec2";
    /// `common_functions.ceil.lowp_vec2_fragment`.
    ceil_lp => "deqp_c1_fkbuiltin_ceil_lowp_vec2";
    /// `common_functions.ceil.mediump_vec2_fragment`.
    ceil_mp => "deqp_c1_fkbuiltin_ceil_mediump_vec2";
    /// `common_functions.clamp.lowp_vec2_float_fragment`: one `FMIN.v2f16 r0,
    /// r0^, r1^.h00` over the two `FMAX`, `MKVEC.v2i16 r1, r0.h1, u2.w0.h0`.
    clamp_float_lp => "deqp_c1_fkbuiltin_clamp_lowp_vec2_float";
    /// `common_functions.clamp.lowp_vec2_fragment`: each lane's `FMAX.v2f16`
    /// and `FMIN.v2f16` on `.h00`.
    clamp_lp => "deqp_c1_fkbuiltin_clamp_lowp_vec2";
    /// `common_functions.clamp.mediump_vec2_float_fragment`.
    clamp_float_mp => "deqp_highpfs_pt_clamp_vec2_float_float";
    /// `common_functions.clamp.mediump_vec2_fragment`.
    clamp_mp => "deqp_c1_fkbuiltin_clamp_mediump_vec2";
    /// `common_functions.floor.lowp_vec2_fragment`.
    floor_lp => "deqp_c1_fkbuiltin_floor_lowp_vec2";
    /// `common_functions.floor.mediump_vec2_fragment`.
    floor_mp => "deqp_c1_fkbuiltin_floor_mediump_vec2";
    /// `common_functions.step.highp_float_vec2_fragment`: each lane's
    /// `FCMP_OR.f32.ge.m1` and `MUX.v2i16`.
    step_hp => "deqp_vrinflow_step_vec2";
    /// `exponential.exp.mediump_float_fragment`: the `FEXP.f32` narrowed,
    /// `U16_TO_U32 r0, r0^.h0`, then `FMA.v2f16`.
    exp_float_mp => "deqp_c1_fkbuiltin_exp_mediump_float";
    /// `exponential.exp2.mediump_float_fragment`: `U16_TO_U32 r0, r0^.h0` of
    /// the narrowed `FEXP.f32` as the colour's first word.
    exp2_float_mp => "deqp_fclane3_rnd_exp2_mediump_float";
    /// `exponential.exp2.mediump_vec2_fragment`: `MKVEC.v2i16 r1, 0x0.h0,
    /// r2^.h0` and `MKVEC.v2i16 r2, r0^.h0, u2.w1.h0`.
    exp2_vec2_mp => "deqp_c1_fkbuiltin_exp2_mediump_vec2";
    /// `exponential.inversesqrt.mediump_vec2_fragment`.
    inversesqrt_mp => "deqp_c1_fkbuiltin_inversesqrt_mediump_vec2";
    /// `exponential.sqrt.mediump_vec2_fragment`.
    sqrt_mp => "deqp_c1_fkbuiltin_sqrt_mediump_vec2";
}

/// Every `deqp_c1_fkbuiltin_*` reference compiles byte-equal (the pinned
/// ones) or is refused as a gap: `step.lowp_float_vec2` (Mesa's one
/// `FCMP_OR.v2f16.ge.f1` of both lanes, `fp16_cmp_pairs`) and
/// `exp.mediump_vec2` (the two `FEXP.f32` narrowed together by one
/// `V2F32_TO_V2F16`) have no node here yet.
#[test]
fn references_compile_or_are_gaps() {
    let prefix = "deqp_c1_fkbuiltin_";
    let own: Vec<&str> = LOWERED.iter().copied().filter(|n| n.starts_with(prefix)).collect();
    mali_ref::assert_contract(prefix, &own, &[]);
}
