// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contract F-SELECT (plan #494, item
//! fix-c1-fselect; `src/shaderc/online/mali/nir_fs/fselect.rs`): the
//! operator suite's `res = in0 ? in1 : in2` on `bool in0 = (v_in0.z >
//! 0.0)`, every `dEQP-GLES2.functional.shaders.operator.selection.
//! *_fragment` case, which the walk's `Bcsel` arm refused (Arithmetic) for
//! two computed arms.
//!
//! Lowered, byte-equal ([`pinned`]): the arms that are 32 bits wide in
//! Mesa's program, integers at every precision and a highp varying's
//! lanes. The compare's lane is narrowed alone (`FADD.f32 r0.h0, r2^,
//! 0x0.neg`), `FCMP_OR.v2f16.lt.m1`, the mask widened once (`S16_TO_S32`),
//! `CSEL.u32.eq` per lane (an integer's arms `F32_TO_S32.rtz` right before
//! it), the result narrowed where the mediump `color` takes it.
//!
//! Lowered too (plan #494, item fix-c1-fselect16): two fp16 arms, a
//! mediump or lowp float's lanes. The varyings' lanes converted
//! (`V2F32_TO_V2F16`, `FADD.f32 .h0`), the compare's varying loaded last,
//! a `MUX.v2i16 else, then, mask.h00` per lane, the colour's arithmetic a
//! `MKVEC.v2i16` of the selects and constants right before each
//! `FMA.v2f16`.
//!
//! Left refused ([`gaps`]): two boolean arms (`MUX.v2i16` of the three
//! compares' masks, then the colour's `MUX.v2i16 0x0, 0x3C000000.h11, m`).
//! Each is checked to refuse as a gap or to compile; one that compiles
//! byte-equal prints so.
//!
//! The `deqp_c1_fselect_*` references are the dEQP programs of the host
//! run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The other six are committed references of the same
//! programs, byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fselect
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The gap that refuses the cases left (`MaliError::Arithmetic`'s message).
const ARITHMETIC: &str = "arithmetic other than +, -, * and a dot or matrix product";

/// One test per case lowered: the test's name, then the reference
/// (`dEQP-GLES2.functional.shaders.operator.selection.` the case's prefix).
macro_rules! pinned {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_matches($name);
            }
        )*
    };
}

/// One test per case left: refused as a gap, or it compiles.
macro_rules! gaps {
    ($($(#[$doc:meta])* $test:ident => $name:literal;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                mali_ref::assert_gap_or_compiles_ref($name, ARITHMETIC);
            }
        )*
    };
}

pinned! {
    /// `highp_float_fragment`.
    highp_float => "deqp_arith_op_selection_select_fs_highp";
    /// `highp_int_fragment`.
    highp_int => "deqp_c1_fselect_int_hp";
    /// `highp_ivec2_fragment`.
    highp_ivec2 => "deqp_c1_fselect_ivec2_hp";
    /// `highp_ivec3_fragment`.
    highp_ivec3 => "deqp_c1_fselect_ivec3_hp";
    /// `highp_ivec4_fragment`.
    highp_ivec4 => "deqp_c1_fselect_ivec4_hp";
    /// `highp_vec2_fragment`.
    highp_vec2 => "deqp_c1_fselect_vec2_hp";
    /// `highp_vec3_fragment`.
    highp_vec3 => "deqp_c1_fselect_vec3_hp";
    /// `highp_vec4_fragment`.
    highp_vec4 => "deqp_c1_fselect_vec4_hp";
    /// `lowp_float_fragment`.
    lowp_float => "deqp_c1_fselect_float_lp";
    /// `lowp_int_fragment`.
    lowp_int => "deqp_c1_fselect_int_lp";
    /// `lowp_ivec2_fragment`.
    lowp_ivec2 => "deqp_c1_fselect_ivec2_lp";
    /// `lowp_ivec3_fragment`.
    lowp_ivec3 => "deqp_c1_fselect_ivec3_lp";
    /// `lowp_ivec4_fragment`.
    lowp_ivec4 => "deqp_c1_fselect_ivec4_lp";
    /// `lowp_vec2_fragment`.
    lowp_vec2 => "deqp_c1_fselect_vec2_lp";
    /// `lowp_vec3_fragment`.
    lowp_vec3 => "deqp_c1_fselect_vec3_lp";
    /// `lowp_vec4_fragment`.
    lowp_vec4 => "deqp_c1_fselect_vec4_lp";
    /// `mediump_float_fragment`.
    mediump_float => "deqp_arith_op_selection_select_fs_mediump";
    /// `mediump_int_fragment`.
    mediump_int => "deqp_c1_fselect_int_mp";
    /// `mediump_ivec2_fragment`.
    mediump_ivec2 => "deqp_c1_fselect_ivec2_mp";
    /// `mediump_ivec3_fragment`.
    mediump_ivec3 => "deqp_fsarx_si_sel_ivec3";
    /// `mediump_ivec4_fragment`.
    mediump_ivec4 => "deqp_c1_fselect_ivec4_mp";
    /// `mediump_vec2_fragment`.
    mediump_vec2 => "deqp_c1_fselect_vec2_mp";
    /// `mediump_vec3_fragment`.
    mediump_vec3 => "deqp_fsarx_sv_sel_vec3";
    /// `mediump_vec4_fragment`.
    mediump_vec4 => "deqp_c1_fselect_vec4_mp";
}

gaps! {
    /// `bool_fragment`.
    bool => "deqp_arith_op_selection_select_fs_none";
    /// `bvec2_fragment`.
    bvec2 => "deqp_c1_fselect_bvec2";
    /// `bvec3_fragment`.
    bvec3 => "deqp_fsarx_sb_sel_bvec3";
    /// `bvec4_fragment`.
    bvec4 => "deqp_c1_fselect_bvec4";
}
