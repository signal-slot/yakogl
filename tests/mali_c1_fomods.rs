// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against Mesa 26.2.1 for the
//! dEQP-GLES2 cases of contracts F-FO-SPLAT, F-FO-NEG and F-FO-ABS (plan
//! #494, item fix-c1-fomods; `src/shaderc/online/mali/nir_fs/fo_mods.rs`):
//! the `fneg` or `fabs` of a `vec2` the pair graph built of two lanes of one
//! load in two words (productions `Mk@NegSrc`, `Splat@AddA`, `Mk@AbsSrc`,
//! `Abs@FmaA`, `Neg@FmaC`; shapes NS, SA, AB and NF of
//! `docs/notes/mali-fsopform-lowering.md`), which the operand-form gate of
//! `select` refused (`FsOperandForm`).
//!
//! Mesa's `nir_opt_vectorize` pairs no two lanes of those words. `-v.zxy`
//! and `f - v.yzx` keep a `vec2` of the lanes' `fneg`s, which the late
//! rules `vec2(fneg a, b)` -> `fmul(vec2(a, b), vec2(-1.0, 1.0))` and its
//! mirror make two products by ±1.0 pairs, the second fused into the sum
//! that reads it (`FMA.v2f16 r1, r1^, u2.w0, 0x0.neg`, `FMA.v2f16 r1, r1^,
//! u2.w1, 0x0.neg`; for `sub`, `FMA.v2f16 r2, r2^, u2.w1, r0.h00`).
//! `abs(v.zxy)` is the `fabs` of the lone lane, the one of the other
//! word's pair, then the `vec2`s of their halves.
//!
//! Left refused with the operand-form text ([`OPERAND_FORM`]):
//! `geometric.cross.highp_vec3_fragment` (a highp shader: with the gate off
//! it stops at the mixed-precision refusal, fsopform step FO4) and
//! `random.basic_expression.fragment.40` (its second word's negated
//! product as the `ffma`'s addend is Mesa's, its first word is not: Mesa
//! keeps `ffma(#-4.0|#g, #0.75|#-1.0, fneg(b.xy * a.xy))` where ours folds
//! the constants' product and negates `b`, step FO2).
//!
//! The references are committed: the mediump `deqp_arith_*` and
//! `deqp_highpfs_*` ones, and the lowp `deqp_fsopform2_*` ones (plan #435's
//! fsopform2-refs), each the dEQP program of its case byte for byte
//! (`$CONNECTED_DEPS_DIR/deqp-es2-programs-da11eb6b`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_c1_fomods
//! ```
//!
//! With the shader NIR path in the product (feature `mali-shader-nir`, the
//! second gate row) the three programs of `refused!` compile byte-equal to
//! their references; the old walks alone still refuse them.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// What every `MaliError::FsOperandForm` refusal says.
const OPERAND_FORM: &str = "a fragment shader operand of a form or in a place no reference draws";

/// One test per case lowered: the test's name, then the reference.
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

/// One test per case left: held back on the old walks
/// (`mali_ref::assert_held`: refused as a gap, the text expected; admitted
/// with other words than Mesa's it fails, byte-equal it is printed), and
/// byte-equal on the shader NIR path.
macro_rules! refused {
    ($($(#[$doc:meta])* $test:ident => $name:literal, $text:expr;)*) => {
        $(
            $(#[$doc])*
            #[test]
            fn $test() {
                if cfg!(mali_snir) {
                    let _ = $text;
                    mali_ref::assert_matches($name);
                    return;
                }
                mali_ref::assert_held($name, $text);
            }
        )*
    };
}

pinned! {
    /// `operator.binary_operator.sub.mediump_float_vec3_fragment` (F-FO-SPLAT):
    /// `MKVEC.v2i16 r2, r1.h1, r2^.h0`, `FMA.v2f16 r2, r2^, u2.w0, 0x0.neg`,
    /// `FMA.v2f16 r2, r2^, u2.w1, r0.h00`.
    sub_float_vec3_mp => "deqp_arith_op_binary_sub_fs_mediump";
    /// `operator.binary_operator.sub.lowp_float_vec3_fragment` (F-FO-SPLAT).
    sub_float_vec3_lp => "deqp_fsopform2_splat_adda";
    /// `operator.binary_operator.sub.mediump_float_vec4_fragment`: compiled
    /// before (each pair one word, `FADD.v2f16 r2, r0.h00, r2^.neg.h10`);
    /// the rewrite leaves it alone.
    sub_float_vec4_mp => "deqp_highpfs_pt_sub_float_vec4";
    /// `operator.unary_operator.minus.mediump_vec3_fragment` (F-FO-NEG): the
    /// (z, x) pair times (1.0, -1.0) then (-1.0, 1.0), the (y, 1.0) pair
    /// times (-1.0, 1.0).
    minus_vec3_mp => "deqp_arith_op_unary_unary_minus_fs_mediump";
    /// `operator.unary_operator.minus.lowp_vec3_fragment` (F-FO-NEG).
    minus_vec3_lp => "deqp_fsopform2_mk_negsrc";
    /// `operator.common_functions.abs.mediump_vec3_fragment` (F-FO-ABS):
    /// `FADD.v2f16 r1, r1^.abs.h00, 0x0.neg`, `FADD.v2f16 r0, r0^.abs,
    /// 0x0.neg`, `MKVEC.v2i16 r1, r1^.h0, r0.h0`.
    abs_vec3_mp => "deqp_arith_op_common_abs_fs_mediump";
    /// `operator.common_functions.abs.lowp_vec3_fragment` (F-FO-ABS).
    abs_vec3_lp => "deqp_fsopform2_abs_fmaa";
}

refused! {
    /// `operator.geometric.cross.highp_vec3_fragment` (F-FO-NEG): the
    /// negated `vec2` of two one-lane products as an `ffma`'s addend
    /// (`Mk@NegSrc`, `Neg@FmaC`) of a highp shader, which Mesa computes at
    /// fp32; with the gate off it stops at the mixed-precision refusal.
    cross_highp => "deqp_fsopform_nf_cross_highp", OPERAND_FORM;
    /// `random.basic_expression.fragment.40` (F-FO-NEG, `Neg@FmaC`): Mesa's
    /// first word is `ffma` of two constant pairs and the negated product,
    /// ours the constants' product folded (step FO2).
    rnd_expr40 => "deqp_fsopform_nf_rnd_expr40", OPERAND_FORM;
    /// gm2_varylink_pack_v2v3's `N - T - B`: the `vec2` of two lanes whose
    /// pairs are both converted is negated as a source modifier in Mesa
    /// (`FADD.v2f16 r2, r2^, r5^.neg`), not taken apart: the rewrite leaves
    /// it, and it keeps its refusal.
    varylink_pack_v2v3 => "gm2_varylink_pack_v2v3", OPERAND_FORM;
}

/// Two-load column negations keep the source modifier (`FADD.v2f16 r0,
/// r0^.neg, r5^.neg` of a cross-slot `MKVEC`): byte-equal as before.
#[test]
fn matneg_mat3_unchanged() {
    mali_ref::assert_matches("deqp_opform_matneg_mat3");
    mali_ref::assert_matches("deqp_fclane3_mat_negation_dynamic_mediump_mat3");
}
