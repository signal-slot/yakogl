// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of tipmeasure-c1's contract F-COLNODE (plan #494, item
//! fix-c1-fcolnode; `src/shaderc/online/mali/nir_fs/colnode.rs`): the
//! operator suite's `color * scale + bias` over a highp value narrowed where
//! the mediump `color` takes it, which the pair graph refused at
//! `vectorise`'s last arm (ColourForm) as two lanes of one two-lane fp16
//! node. They now take the integer-colour route (`int_colour16`, a highp
//! shader's program): a value the link moved into the vertex shader
//! (`degrees`, `radians`, the assignments, increments and decrements),
//! `smoothstep`'s `3 - 2t` at fp32 and its products in Mesa's order, and
//! the `sequence` operator's fp16 compares and `b2f`s added to converted
//! varying lanes, the colour's constant a word of two halves.
//!
//! The `deqp_c1_fcolnode_*` references are the dEQP programs of the host
//! run (`$CONNECTED_DEPS_DIR/deqp-es2-programs-*`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The other six are committed references of the same
//! programs, byte for byte.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fcolnode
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
    };
}

pinned! {
    /// `angle_and_trigonometry.degrees.highp_float_fragment`: the product
    /// moved into the vertex shader, the fragment's load narrowed.
    degrees_hp => "deqp_c1_fcolnode_degrees_hp";
    /// `angle_and_trigonometry.radians.highp_float_fragment`.
    radians_hp => "deqp_c1_fcolnode_radians_hp";
    /// `binary_operator.add_assign_effect.highp_float_fragment`.
    add_assign_effect_hp => "deqp_c1_fcolnode_add_assign_effect_hp";
    /// `binary_operator.add_assign_result.highp_float_fragment`.
    add_assign_result_hp => "deqp_fclane3_rnd_add_assign_highp_float";
    /// `binary_operator.sub_assign_effect.highp_float_fragment`.
    sub_assign_effect_hp => "deqp_c1_fcolnode_sub_assign_effect_hp";
    /// `binary_operator.sub_assign_result.highp_float_fragment`.
    sub_assign_result_hp => "deqp_c1_fcolnode_sub_assign_result_hp";
    /// `common_functions.smoothstep.highp_float_fragment`: `FMA.f32 r1,
    /// 0x40000000.neg, r0, u2.w0`, then `t * (t * (3 - 2t))`.
    smoothstep_hp => "deqp_arith_op_common_smoothstep_fs_highp";
    /// `common_functions.smoothstep.highp_float_vec2_fragment`.
    smoothstep_float_vec2_hp => "deqp_varyres_st_smooth_vec2";
    /// `common_functions.smoothstep.highp_float_vec3_fragment`.
    smoothstep_float_vec3_hp => "deqp_highpfs_hp_smoothstep_float_float_vec3";
    /// `common_functions.smoothstep.highp_float_vec4_fragment`.
    smoothstep_float_vec4_hp => "deqp_c1_fcolnode_smoothstep_float_vec4_hp";
    /// `common_functions.smoothstep.highp_vec2_fragment`.
    smoothstep_vec2_hp => "deqp_c1_fcolnode_smoothstep_vec2_hp";
    /// `common_functions.smoothstep.highp_vec3_fragment`.
    smoothstep_vec3_hp => "deqp_highpfs_hp_smoothstep_vec3";
    /// `common_functions.smoothstep.highp_vec4_fragment`.
    smoothstep_vec4_hp => "deqp_c1_fcolnode_smoothstep_vec4_hp";
    /// `sequence.no_side_effects.lowp_bool_vec2_fragment`: `FCMP_OR.v2f16.lt.f1`,
    /// `FADD.v2f16` per lane, `F16_TO_S32.rtz`, `S32_TO_F32`, `FMA.v2f16 r1,
    /// r1^, 0x38000000.h11, 0x0.neg`.
    seq_bool_vec2_lp => "deqp_c1_fcolnode_seq_bool_vec2_lp";
    /// `sequence.no_side_effects.mediump_bool_vec2_fragment`.
    seq_bool_vec2_mp => "deqp_intval3_opfs_sequence_bool_vec2_mediump";
    /// `unary_operator.post_decrement_effect.highp_float_fragment`.
    postdec_effect_hp => "deqp_c1_fcolnode_postdec_effect_hp";
    /// `unary_operator.post_increment_effect.highp_float_fragment`.
    postinc_effect_hp => "deqp_c1_fcolnode_postinc_effect_hp";
    /// `unary_operator.pre_decrement_effect.highp_float_fragment`.
    predec_effect_hp => "deqp_c1_fcolnode_predec_effect_hp";
    /// `unary_operator.pre_decrement_result.highp_float_fragment`.
    predec_result_hp => "deqp_c1_fcolnode_predec_result_hp";
    /// `unary_operator.pre_increment_effect.highp_float_fragment`.
    preinc_effect_hp => "deqp_c1_fcolnode_preinc_effect_hp";
    /// `unary_operator.pre_increment_result.highp_float_fragment`.
    preinc_result_hp => "deqp_c1_fcolnode_preinc_result_hp";
}
