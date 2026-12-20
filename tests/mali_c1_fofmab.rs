// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of contract F-FO-FMAB (plan #494, item fix-c1-fofmab;
//! `src/shaderc/online/mali/nir_fs/fo_fmab.rs`): a two-lane `ffma` whose
//! second source is a `vec2` the pair graph built of two lanes (the
//! production `Mk@FmaB`, shape MF of `docs/notes/mali-fsopform-lowering.md`),
//! which the operand-form gate of `select` refused (`FsOperandForm`).
//!
//! Where the `ffma`'s other sources are lanes of one load that stand in two
//! words (`mix`'s `v_in0.zxy`, `reflect`'s `I` and `N`), Mesa's
//! `nir_opt_vectorize` pairs none of its lanes: each lane is an operation
//! of its own and only the results are a `vec2`. `mix(a, b, c)` is flrp's
//! `ffma(c, b - a, a)` per lane (`FMA.v2f16 r1, r5.h11, r6^.h00, r1^.h00`,
//! then `MKVEC.v2i16 r1, r1^.h0, r3^.h0`); `reflect`'s `I - d * N` is the
//! product per lane, their `vec2` negated as a source modifier of the
//! difference per lane (`FMA.v2f16 r5, r4.h00, r2.h11, 0x0.neg`, `MKVEC`,
//! `FADD.v2f16 r1, r1^.h00, r3.neg.h00`, then the second `MKVEC`).
//!
//! The highp variants then stop at the mixed-precision refusal
//! ([`MIXED_PRECISION`]). The other `Mk@FmaB` programs at the tip keep the
//! operand-form text ([`OPERAND_FORM`]): their `vec2` is a lane beside a
//! constant, and their words differ from Mesa's elsewhere (Mesa folds
//! `ffma(a, b, #c) + #d` and orders the FAU words otherwise: fsopform step
//! FO2a), or a uniform `mat4` division whose columns Mesa splits per lane
//! (the matrix step).
//!
//! The `deqp_c1_fofmab_*` references are the dEQP programs of the host run
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`), drawn with
//! `tools/mali/deqp_ref.sh` (the shim, `--uniform-values`) twice with the
//! same bytes. The other ten are committed references of the same
//! programs, byte for byte (a redraw of each gave the same regions).
//! `degrees_vec3_mp` compiled before this item: it pins the `vec2` of a
//! lane and 1.0 first in the colour's `ffma`, which the split leaves alone.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fofmab
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`,
//! the second gate row) the programs of `snir_equal!` compile byte-equal
//! to their references; the old walks alone still refuse them. The highp
//! `mix` pair joined them when the path grafted a local read once inside a
//! built-in's argument (plan #494 item snir-vertex-g3).
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// What every `MaliError::FsOperandForm` refusal says.
const OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws";

/// What every `MaliError::MixedPrecision` refusal says.
const MIXED_PRECISION: &str = "a fragment shader that mixes highp and mediump or lowp float values";

/// The `deqp_c1_fofmab_*` references that compile byte-equal to Mesa's.
const LOWERED: &[&str] = &["mix_vec3_lp", "mix_vec3_float_lp"];

/// One test per case lowered: the test's name, then the reference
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

/// One test per case left: refused, and the refusal says the text.
macro_rules! refused {
    ($($(#[$doc:meta])* $test:ident => $name:literal, $text:expr;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                let r = mali_ref::Reference::load($name);
                mali_ref::assert_refused(&r.vs, &r.fs, $text);
            }
        )*
    };
}

/// One test per case the old walks refuse with the text and the shader
/// NIR path (`mali-shader-nir`) compiles byte-equal to its reference.
macro_rules! snir_equal {
    ($($(#[$doc:meta])* $test:ident => $name:literal, $text:expr;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                #[cfg(feature = "mali-shader-nir")]
                {
                    let _ = $text;
                    mali_ref::assert_matches($name);
                }
                #[cfg(not(feature = "mali-shader-nir"))]
                {
                    let r = mali_ref::Reference::load($name);
                    mali_ref::assert_refused(&r.vs, &r.fs, $text);
                }
            }
        )*
    };
}

pinned! {
    /// `common_functions.mix.mediump_vec3_fragment`: `mix(vec3, vec3,
    /// vec3)`, three `FMA.v2f16` of single halves, then the `MKVEC.v2i16`.
    mix_vec3_mp => "deqp_fsopform_mbf_mix_vec3";
    /// `common_functions.mix.lowp_vec3_fragment`.
    mix_vec3_lp => "deqp_c1_fofmab_mix_vec3_lp";
    /// `common_functions.mix.mediump_vec3_float_fragment`: the float
    /// `in2` read as `r4.h00` by each lane's `FMA.v2f16`.
    mix_vec3_float_mp => "deqp_arith_op_common_mix_fs_mediump";
    /// `common_functions.mix.lowp_vec3_float_fragment`.
    mix_vec3_float_lp => "deqp_c1_fofmab_mix_vec3_float_lp";
    /// `geometric.reflect.mediump_vec3_fragment`: the products per lane,
    /// their `vec2`, the differences per lane reading its halves negated.
    reflect_vec3_mp => "deqp_arith_op_geometric_reflect_fs_mediump";
    /// `angle_and_trigonometry.degrees.mediump_vec3_fragment`: compiled
    /// before; the split leaves `color * 0.04 + 0.5` of `vec2(res.z, 1.0)`
    /// alone.
    degrees_vec3_mp => "deqp_regdeg_degrees_mediump_vec3_fs";
}

snir_equal! {
    /// `common_functions.mix.highp_vec3_fragment`: the gate takes it, the
    /// highp `mix` then stops at the mixed-precision refusal.
    mix_vec3_hp => "deqp_c1_fofmab_mix_vec3_hp", MIXED_PRECISION;
    /// `common_functions.mix.highp_vec3_float_fragment`.
    mix_vec3_float_hp => "deqp_varyres_st_mix_vec3", MIXED_PRECISION;
    /// `geometric.reflect.highp_vec3_fragment`.
    reflect_vec3_hp => "deqp_arith_op_geometric_reflect_fs_highp", MIXED_PRECISION;
    /// `shaders.random.basic_expression.fragment.51`: a lane beside a
    /// constant second in an `ffma` of constants; Mesa adds the next
    /// constant into the `ffma`'s addend (fsopform step FO2a).
    rnd_expr51 => "deqp_fsopform_mbf_rnd_expr51", OPERAND_FORM;
    /// `shaders.random.comparison_ops.fragment.13`: the same `vec2` of a
    /// lane and a constant; Mesa's constant sums and FAU words differ
    /// (step FO2a).
    cmp_rnd13 => "deqp_misc2_algebraic_random13", OPERAND_FORM;
    /// `shaders.matrix.div.uniform_mediump_mat4_mat4_fragment`: the
    /// reciprocals' `vec2` second in a column's `ffma`; Mesa splits the
    /// columns' products per lane otherwise (the matrix step).
    matdiv_uniform_mat4_mp => "deqp_fsunires_mat4_div_mat4", OPERAND_FORM;
    /// `shaders.matrix.div.uniform_lowp_mat4_mat4_fragment`.
    matdiv_uniform_mat4_lp => "deqp_fsunif6_mat4_div_mat4_lowp", OPERAND_FORM;
}

/// The contract of every `deqp_c1_fofmab_*` reference
/// (`mali_ref::assert_contract`): [`LOWERED`] stays byte-equal, and every
/// other one compiles or is refused as a gap.
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_c1_fofmab_", LOWERED, &[]);
}
