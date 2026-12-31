// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_ctrlflow_*` (plan #387, item
//! ctrlflow-ref): the dEQP-GLES2 cases whose first refusal at the
//! integration tip `5cb80624` is `MaliError::ControlFlow` ("control flow
//! (if, a loop, a return before the end)", 73 cases) or
//! `MaliError::DiscardForm` ("a discard other than a highp fragment
//! shader's `if (a < b) discard;`", 16 cases); see
//! `docs/notes/mali-deqp-ctrlflow.md`. One test per reference, the name
//! without `deqp_ctrlflow_`, then the dEQP case (under
//! `dEQP-GLES2.functional.`) it is verbatim from:
//!
//! - `disc_basic_always`: `shaders.discard.basic_always`
//! - `disc_basic_dynamic`: `shaders.discard.basic_dynamic`
//! - `disc_basic_never`: `shaders.discard.basic_never`
//! - `disc_basic_uniform`: `shaders.discard.basic_uniform`
//! - `disc_function_dynamic`: `shaders.discard.function_dynamic`
//! - `disc_function_static_loop_always`: `shaders.discard.function_static_loop_always`
//! - `disc_static_loop_uniform`: `shaders.discard.static_loop_uniform`
//! - `fs_cond14`: `shaders.random.conditionals.fragment.14`
//! - `fs_cond28_link`: `shaders.random.conditionals.combined.28`
//! - `fs_float_cond_colour_read`: `fragment_ops.interaction.basic_shader.24`
//! - `fs_float_cond_varying`: `shaders.random.conditionals.fragment.51`
//! - `fs_frontfacing`: `shaders.builtin_variable.frontfacing`
//! - `fs_int_cond`: `fragment_ops.interaction.basic_shader.69`
//! - `fs_int_cond_colour`: `shaders.random.conditionals.fragment.79`
//! - `fs_ivec_eq_comb23`: `shaders.random.conditionals.combined.23`
//! - `fs_ivec_ne_comb12`: `shaders.random.conditionals.combined.12`
//! - `fs_loop_break_continue`: `shaders.loops.do_while_uniform_iterations.mixed_break_continue_fragment`
//! - `fs_return_static_loop`: `shaders.return.return_in_static_loop_dynamic_fragment`
//! - `fs_shaderlib_and`: `shaders.conditionals.if.compound_statement_vertex`
//! - `fs_side_effect_or`: `shaders.operator.sequence.side_effects.affect_or`
//! - `fs_side_effect_ternary`: `shaders.operator.sequence.side_effects.affect_ternary`
//! - `fs_struct_select`: `shaders.struct.local.conditional_assignment_fragment`
//! - `fs_vec_cond`: `shaders.random.conditionals.fragment.28`
//! - `vs_elseif`: `shaders.conditionals.if.if_elseif_vertex`
//! - `vs_nested`: `shaders.random.conditionals.vertex.10`
//! - `vs_nested_combined`: `shaders.random.conditionals.combined.41`
//! - `vs_nested_hsl`: `shaders.algorithm.hsl_to_rgb_vertex`
//! - `vs_statement_side`: `shaders.random.conditionals.vertex.90`
//! - `vs_varying_else_side`: `shaders.random.conditionals.vertex.59`
//! - `vs_varying_one_side`: `shaders.linkage.varying_5`
//! - `vs_varying_select`: `shaders.random.conditionals.vertex.1`
//!
//! Two shapes already have a reference elsewhere and are not drawn again:
//! `loops.do_while_uniform_iterations.conditional_body_fragment` is
//! `deqp_loops_fs_dowhile_if` (`tests/mali_deqp_d/mali_deqp_loops.rs`, the same pair and
//! the same words), and `deqp_varylink_discard` (`tests/mali_deqp_e/mali_deqp_varylink.rs`)
//! has the words of `disc_basic_dynamic`.
//!
//! The pairs are verbatim from the `.qpa` of
//! `tools/mali/deqp-host-measure.sh` (VK-GL-CTS 93bca018), drawn once on
//! Mesa's drm-shim with `--uniform-values` (`tools/mali/deqp_ref.sh
//! --instrument shim`).
//!
//! `vs_nested` compiles byte-equal (the constrnd lowering's `if` of a constant
//! condition), and so does `fs_int_cond`: its `if` sets the dead `bvec4 h` or
//! stores the colour unchanged, so with the dead values left out of the walk
//! (`nir_fs.rs` `ir_live`) the colour's last store is all that is left, as
//! after Mesa's `nir_opt_dce` and `nir_opt_dead_cf`. A test the old walks
//! do not pass is ignored on them alone (`cfg(not(mali_snir))`); the
//! references only the shader NIR path makes byte-equal are
//! [`SNIR_MATCHED`]. `contract` checks every `deqp_ctrlflow_*` reference on
//! disk (`mali_ref::assert_contract`): [`MATCHED`] (and on the shader NIR
//! path [`SNIR_MATCHED`]) stays byte-equal, and every other
//! one compiles or is refused as a gap, never a back-end defect or a panic.
//!
//! Plan #494 ctrl-fs-select32 joins a mediump fragment `if` on an fp16
//! compare whose side writes a varying's lane or an integer's float to the
//! colour at 32 bits (walk_if.rs `sel32`: `S16_TO_S32` of the mask, a
//! `CSEL.u32.eq` per lane, each narrowed at the store). `fs_cond28_link`
//! (`fs_vec_cond`'s fragment shader beside a vertex shader of constants)
//! folds its `if` at the link and is byte-equal; on the old walks
//! `fs_vec_cond` reaches the link's refusal (its `bool(e == e)` of a vec3 is no one compare),
//! `fs_float_cond_varying` the algebraic rules' (`d + 0.001 >= 1.25`), and
//! `fs_cond14` (drawn for this item) the pair path's operand refusal (the
//! join is read by fp16 arithmetic after the `if`).
//!
//! Plan #494 ctrl-fs-intcond flattens a mediump fragment `if` on an integer
//! compare's 32-bit mask, or on the `ior` / `iand` chain of an `ivec`'s
//! `!=` / `==` (nir_fs `Fs::mask32`), its colour joined at 32 bits with no
//! `S16_TO_S32` (walk_if.rs `sel32_lanes`: each side's conversions where
//! that side stored the colour, then a `CSEL.u32.eq` per lane).
//! `fs_ivec_eq_comb23` and `fs_ivec_ne_comb12` were drawn for it from the
//! dEQP-GLES2 program index (`tools/cts/deqp-es2-programs.sh`, VK-GL-CTS
//! 93bca01) with `tools/mali/deqp_ref.sh --instrument shim`.
//! `fs_ivec_eq_comb23` is byte-equal. So is `fs_ivec_ne_comb12`, whose
//! `FMA.v2f16` reads a uniform and two words of an fp16 `vec4` constant,
//! which Mesa keeps as `IADD_IMM.i32` moves (`bi_opt_copy_prop.c:90`
//! propagates no constant into an instruction that reads the FAU): nir_fs
//! `move_wide_constants` keeps them as moves too, the addend's words before
//! the product's as Mesa's NIR orders their `load_const`s.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_b mali_deqp_ctrlflow::
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
use crate::mali_ref;

#[test]
fn ctrlflow_disc_basic_always() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_basic_always");
}

#[test]
fn ctrlflow_disc_basic_dynamic() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_basic_dynamic");
}

#[test]
fn ctrlflow_disc_basic_never() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_basic_never");
}

#[test]
fn ctrlflow_disc_basic_uniform() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_basic_uniform");
}

#[test]
fn ctrlflow_disc_function_dynamic() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_function_dynamic");
}

#[test]
fn ctrlflow_disc_function_static_loop_always() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_function_static_loop_always");
}

#[test]
fn ctrlflow_disc_static_loop_uniform() {
    mali_ref::assert_matches("deqp_ctrlflow_disc_static_loop_uniform");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_cond14() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_cond14");
}

/// Its `if (bool(e == e))` folds at the link with the vertex shader's
/// constant `e`, Mesa's seven words (plan #494 ctrl-fs-select32).
#[test]
fn ctrlflow_fs_cond28_link() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_cond28_link");
}

#[test]
fn ctrlflow_fs_float_cond_colour_read() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_float_cond_colour_read");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_float_cond_varying() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_float_cond_varying");
}

/// `if (gl_FrontFacing)` of two constant colours: the 32-bit mask's
/// `CSEL.u32.eq` per lane (plan #494 ctrl-fs-intcond).
#[test]
fn ctrlflow_fs_frontfacing() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_frontfacing");
}

#[test]
fn ctrlflow_fs_int_cond() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_int_cond");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_int_cond_colour() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_int_cond_colour");
}

/// `ivec4 - ivec4(i, i, h, g) == f`, the varyings constants at the link:
/// Mesa's 30 words (plan #494 ctrl-fs-intcond).
#[test]
fn ctrlflow_fs_ivec_eq_comb23() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_ivec_eq_comb23");
}

/// `ivec2 !=` of an `ivec2` uniform: the fp16 `vec4` constants' words
/// moved with `IADD_IMM.i32` beside the uniform, as Mesa's.
#[test]
fn ctrlflow_fs_ivec_ne_comb12() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_ivec_ne_comb12");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: differs in fs.fragment; checked by contract")]
fn ctrlflow_fs_loop_break_continue() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_loop_break_continue");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_return_static_loop() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_return_static_loop");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: differs in vs.varying; checked by contract")]
fn ctrlflow_fs_shaderlib_and() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_shaderlib_and");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_side_effect_or() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_side_effect_or");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_side_effect_ternary() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_side_effect_ternary");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_fs_struct_select() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_struct_select");
}

#[test]
fn ctrlflow_fs_vec_cond() {
    mali_ref::assert_matches("deqp_ctrlflow_fs_vec_cond");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_vs_elseif() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_elseif");
}

/// Its inner `if (false)` is the taken side, inline (nir.rs `vs_const_cond`,
/// as Mesa's GLSL optimizer removes it): byte-equal.
#[test]
fn ctrlflow_vs_nested() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_nested");
}

#[test]
fn ctrlflow_vs_nested_combined() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_nested_combined");
}

#[test]
#[cfg_attr(not(mali_snir), ignore = "old walks: refused as a gap; checked by contract")]
fn ctrlflow_vs_nested_hsl() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_nested_hsl");
}

#[test]
fn ctrlflow_vs_statement_side() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_statement_side");
}

#[test]
fn ctrlflow_vs_varying_else_side() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_varying_else_side");
}

#[test]
fn ctrlflow_vs_varying_one_side() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_varying_one_side");
}

/// Byte-equal since plan #387 mali-train-fsunires, step FR1: cfdead.rs
/// folds its `if (n > n)` (`flt a, a` is false, nir_opt_algebraic.py:1710).
#[test]
fn ctrlflow_vs_varying_select() {
    mali_ref::assert_matches("deqp_ctrlflow_vs_varying_select");
}

/// The references that compile byte-equal (their tests run): `vs_nested`'s
/// `if` of a constant condition, and `fs_int_cond`'s `if` whose sides store
/// nothing live (nir_fs.rs `ir_live`); and the `if`s Mesa leaves no trace
/// of, removed before the walks (cfdead.rs, plan #387 mali-train-4):
/// `disc_basic_never`'s `if (false) discard;`, and the `if`s whose sides
/// store only what nothing reads after them; `vs_varying_select`'s `if (n >
/// n)`, a float less than itself (plan #387 mali-train-fsunires).
const MATCHED: &[&str] = &[
    "deqp_ctrlflow_vs_nested",
    "deqp_ctrlflow_fs_int_cond",
    "deqp_ctrlflow_disc_basic_never",
    "deqp_ctrlflow_fs_float_cond_colour_read",
    "deqp_ctrlflow_vs_statement_side",
    "deqp_ctrlflow_vs_varying_else_side",
    "deqp_ctrlflow_vs_varying_one_side",
    "deqp_ctrlflow_vs_varying_select",
    /* CT-2 disc-forms (plan #387 mali-train-5e): `demote`'s `DISCARD.f32.eq
     * 0x0, 0x0`, the unfused `DISCARD.f32.ne` of an integer compare's mask
     * and `DISCARD.f32.lt r0.neg.h0, r0.h1` of `0.0 < x + y` (nir_fs.rs
     * `Fs::discard`, `select`) */
    "deqp_ctrlflow_disc_basic_always",
    "deqp_ctrlflow_disc_basic_dynamic",
    "deqp_ctrlflow_disc_basic_uniform",
    "deqp_ctrlflow_disc_function_dynamic",
    "deqp_ctrlflow_disc_function_static_loop_always",
    "deqp_ctrlflow_disc_static_loop_uniform",
    /* plan #494 fix-cond37: a varying's store keeps only its declared lanes
     * (nir.rs `StoreOutput`), so the link's constant pass folds the
     * varyings stored on one side of an `if` */
    "deqp_ctrlflow_vs_nested_combined",
    /* plan #494 ctrl-fs-select32: the fragment shader's retry with its
     * varyings as undefs compiles (`feq(undef, undef)` folds, instr_float.rs),
     * so the link folds the `if` on the vertex shader's constants */
    "deqp_ctrlflow_fs_cond28_link",
    /* plan #494 ctrl-fs-intcond: an `if` on an `ivec`'s `==`, joined at
     * 32 bits on the integer mask */
    "deqp_ctrlflow_fs_ivec_eq_comb23",
    "deqp_ctrlflow_fs_frontfacing",
    /* fs-fau-copyprop: the words of the fp16 `vec4` constants beside the
     * uniform stay moves (nir_fs `move_wide_constants`) */
    "deqp_ctrlflow_fs_ivec_ne_comb12",
];

/// The references the shader NIR path (`cfg(mali_snir)`, the default Mali
/// build) compiles byte-equal to Mesa's and the old walks
/// (`mali-old-walks`) do not: their tests are ignored on the old walks only.
const SNIR_MATCHED: &[&str] = &[
    "deqp_ctrlflow_fs_cond14",
    "deqp_ctrlflow_fs_float_cond_varying",
    "deqp_ctrlflow_fs_int_cond_colour",
    "deqp_ctrlflow_fs_loop_break_continue",
    "deqp_ctrlflow_fs_return_static_loop",
    "deqp_ctrlflow_fs_shaderlib_and",
    "deqp_ctrlflow_fs_side_effect_or",
    "deqp_ctrlflow_fs_side_effect_ternary",
    "deqp_ctrlflow_fs_struct_select",
    "deqp_ctrlflow_vs_elseif",
    "deqp_ctrlflow_vs_nested_hsl",
];

/// [`MATCHED`], and [`SNIR_MATCHED`] on the shader NIR path.
fn matched() -> Vec<&'static str> {
    let mut v = MATCHED.to_vec();
    if cfg!(mali_snir) {
        v.extend_from_slice(SNIR_MATCHED);
    }
    v
}

/// The contract of every `deqp_ctrlflow_*` reference (`mali_ref::assert_contract`).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_ctrlflow_", &matched(), &[]);
}
