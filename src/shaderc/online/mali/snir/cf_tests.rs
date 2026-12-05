// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes of the link's and the driver's loops on shaders with
//! control flow (step S7g): each case is Mesa 26.2.1's NIR before and after
//! the pass in a pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run).

use super::parse::check;
use super::{opt_cse, opt_if, opt_move_to_top, opt_peephole_select, opt_phi_precision, opt_remove_phis, Shader, Stage};

/// `gl_nir_opts`'s first `nir_opt_peephole_select` (gl_nir_linker.c:91-96).
const GL_LIMIT_8: opt_peephole_select::Options =
    opt_peephole_select::Options { limit: 8, indirect_load_ok: true, expensive_alu_ok: true, discard_ok: false };

/// An input load in a side of an `if` moves to the end of the start
/// block with its sources, the barycentric first, then the offset, in
/// the order the load reads them (`nir_opt_move_to_top` with
/// `nir_move_to_entry_block_only | nir_move_to_top_input_loads_simple`).
/// deqp_ctrlflow_fs_float_cond_varying (fragment), the nir_opt_move_to_top
/// of `nir_opt_varyings_bulk`.
#[test]
fn an_input_load_moves_to_the_start_block() {
    check(Stage::Fragment, TOP_BEFORE, Some(TOP_AFTER), &mut opt_move_to_top::opt_move_to_top);
}

/// Two phis of equal `mov`s of one constant become one `mov` made again at
/// the end of the block that dominates them (`needs_remat`); the phi
/// of the two loads stays. negcmp_branch (fragment), the 1st
/// nir_opt_remove_phis, its texture reads cut to uniform loads.
#[test]
fn equal_sources_are_rematerialized() {
    check(Stage::Fragment, PHIS_BEFORE, Some(PHIS_AFTER), &mut opt_remove_phis::opt_remove_phis);
}

/// Loads in the two sides of an `if` equal to loads before it take their
/// uses (the block before dominates both sides). alu_armselect
/// (fragment), the 1st nir_opt_cse.
#[test]
fn a_dominating_instruction_takes_the_uses_in_both_sides() {
    check(Stage::Fragment, CSE_BEFORE, Some(CSE_AFTER), &mut opt_cse::opt_cse);
}

/// An `if` with empty sides and a phi after it becomes a `bcsel` in one
/// block. alu_armselect (fragment), the 1st nir_opt_peephole_select
/// (limit 8).
#[test]
fn an_if_of_empty_sides_becomes_a_bcsel() {
    check(Stage::Fragment, PEEPHOLE_BEFORE, Some(PEEPHOLE_AFTER), &mut |sh: &mut Shader| {
        opt_peephole_select::opt_peephole_select(sh, &GL_LIMIT_8)
    });
}

/// An `if` with an empty then side takes the inverted condition and swaps
/// its sides (`opt_if_simplification`), the phi's sources with them.
/// deqp_ctrlflow_fs_side_effect_ternary (fragment), the 1st nir_opt_if.
#[test]
fn an_empty_then_side_swaps_the_sides() {
    check(Stage::Fragment, SWAP_BEFORE, Some(SWAP_AFTER), &mut |sh: &mut Shader| opt_if::opt_if(sh, 0));
}

/// A 32-bit phi only narrowed by `f2fmp` takes narrowed sources
/// (`try_move_narrowing_dst`). gm2_cf_earlyret_fs (fragment), the 1st
/// nir_opt_phi_precision.
#[test]
fn a_phi_only_narrowed_is_narrowed() {
    check(Stage::Fragment, PRECISION_BEFORE, Some(PRECISION_AFTER), &mut opt_phi_precision::opt_phi_precision);
}

const PHIS_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 ta (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 tb (1, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u (2, 0, 0)
impl main {
    block b0:   // preds:
    16x3   %0 = load_const (0x0000, 0x0000, 0x0000) = (0.000000, 0.000000, 0.000000)
    32     %1 = deref_var &u (uniform mediump f16vec4)
    16x4   %2 = @load_deref (%1) (access=none)
    16     %3 = load_const (0xb800 = -0.500000)
    1      %4 = flt %2.x, %3 (-0.500000) // preserve:inf
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        32     %5 = deref_var &ta (uniform mediump f16vec4)
        16x4   %6 = @load_deref (%5) (access=none)
        16     %7 = mov %6.x
        16     %8 = mov %0 (0x0, 0x0, 0x0).y
        16     %9 = mov %0 (0x0, 0x0, 0x0).z
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %10 = deref_var &tb (uniform mediump f16vec4)
        16x4  %11 = @load_deref (%10) (access=none)
        16    %12 = mov %11.x
        16    %13 = mov %0 (0x0, 0x0, 0x0).y
        16    %14 = mov %0 (0x0, 0x0, 0x0).z
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16    %15 = phi b1: %7, b2: %12
    16    %16 = phi b1: %8, b2: %13
    16    %17 = phi b1: %9, b2: %14
    16    %18 = load_const (0x3c00 = 1.000000)
    16x4  %19 = vec4 %15, %16, %17, %18 (0x3c00)
    32x4  %20 = f2f32 %19
    32    %21 = load_const (0x00000000)
                @store_output (%20, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b4
    block b4:
}
";

const PHIS_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 ta (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 tb (1, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u (2, 0, 0)
impl main {
    block b0:   // preds:
    16x3   %0 = load_const (0x0000, 0x0000, 0x0000) = (0.000000, 0.000000, 0.000000)
    32     %1 = deref_var &u (uniform mediump f16vec4)
    16x4   %2 = @load_deref (%1) (access=none)
    16     %3 = load_const (0xb800 = -0.500000)
    1      %4 = flt %2.x, %3 (-0.500000) // preserve:inf
    16     %5 = mov %0 (0x0, 0x0, 0x0).y
    16     %6 = mov %0 (0x0, 0x0, 0x0).z
                // succs: b1 b2
    if %4 {
        block b1:   // preds: b0
        32     %7 = deref_var &ta (uniform mediump f16vec4)
        16x4   %8 = @load_deref (%7) (access=none)
        16     %9 = mov %8.x
        16    %10 = mov %0 (0x0, 0x0, 0x0).y
        16    %11 = mov %0 (0x0, 0x0, 0x0).z
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %12 = deref_var &tb (uniform mediump f16vec4)
        16x4  %13 = @load_deref (%12) (access=none)
        16    %14 = mov %13.x
        16    %15 = mov %0 (0x0, 0x0, 0x0).y
        16    %16 = mov %0 (0x0, 0x0, 0x0).z
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16    %17 = phi b1: %9, b2: %14
    16    %18 = load_const (0x3c00 = 1.000000)
    16x4  %19 = vec4 %17, %5, %6, %18 (0x3c00)
    32x4  %20 = f2f32 %19
    32    %21 = load_const (0x00000000)
                @store_output (%20, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b4
    block b4:
}
";

const CSE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_a (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_b (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_flag (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3800 = 0.500000)
    16     %2 = load_const (0x3800 = 0.500000)
    32     %3 = deref_var &u_a (uniform mediump f16vec4)
    16x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_b (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &u_flag (uniform mediump f16vec4)
    16x4   %8 = @load_deref (%7) (access=none)
    1      %9 = flt %0 (0.500000), %8.x // preserve:inf
                // succs: b1 b2
    if %9 {
        block b1:   // preds: b0
        32    %10 = deref_var &u_b (uniform mediump f16vec4)
        16x4  %11 = @load_deref (%10) (access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %12 = deref_var &u_a (uniform mediump f16vec4)
        16x4  %13 = @load_deref (%12) (access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16x4  %14 = phi b1: %6, b2: %13
    16x4  %15 = phi b1: %11, b2: %4
    32    %16 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %17 = fmul %15, %1 (0.500000).xxxx
    16x4  %18 = fmul %14, %2 (0.500000).xxxx
    16x4  %19 = fadd %17, %18
    32x4  %20 = f2f32 %19
                @store_deref (%16, %20) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";

const CSE_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_a (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_b (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_flag (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = deref_var &u_a (uniform mediump f16vec4)
    16x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u_b (uniform mediump f16vec4)
    16x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_flag (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    1      %7 = flt %0 (0.500000), %6.x // preserve:inf
                // succs: b1 b2
    if %7 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    16x4   %8 = phi b1: %4, b2: %2
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %10 = fmul %8, %0 (0.500000).xxxx
    16x4  %11 = fadd %10, %10
    32x4  %12 = f2f32 %11
                @store_deref (%9, %12) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";

const PEEPHOLE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_a (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_b (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_flag (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = deref_var &u_a (uniform mediump f16vec4)
    16x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u_b (uniform mediump f16vec4)
    16x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_flag (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    1      %7 = flt %0 (0.500000), %6.x // preserve:inf
                // succs: b1 b2
    if %7 {
        block b1:  // preds: b0, succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    16x4   %8 = phi b1: %4, b2: %2
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %10 = fmul %8, %0 (0.500000).xxxx
    16x4  %11 = fadd %10, %10
    32x4  %12 = f2f32 %11
                @store_deref (%9, %12) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";

const PEEPHOLE_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_a (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_b (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_flag (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    32     %1 = deref_var &u_a (uniform mediump f16vec4)
    16x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &u_b (uniform mediump f16vec4)
    16x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_flag (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    1      %7 = flt %0 (0.500000), %6.x // preserve:inf
    16x4   %8 = bcsel %7.xxxx, %4, %2
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %10 = fmul %8, %0 (0.500000).xxxx
    16x4  %11 = fadd %10, %10
    32x4  %12 = f2f32 %11
                @store_deref (%9, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const SWAP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump float16_t u_zero (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3c00 = 1.000000)
    16     %2 = load_const (0x0000 = 0.000000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    1      %6 = load_const (true)
    32     %7 = deref_var &u_zero (uniform mediump float16_t)
    16     %8 = @load_deref (%7) (access=none)
    16     %9 = fsub %8, %0 (0.500000)
    16    %10 = fadd %9, %1 (1.000000)
    1     %11 = flt %2 (0.000000), %10 // preserve:inf
                // succs: b1 b2
    if %11 {
        block b1:   // preds: b0
        16    %12 = f2fmp %3 (1.000000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        1     %13 = load_const (false)
        32    %14 = load_const (0x00000000 = 0.000000)
        16    %15 = f2fmp %14 (0.000000)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16    %16 = phi b1: %12, b2: %15
    1     %17 = phi b1: %6 (true), b2: %13 (false)
                // succs: b4 b5
    if %17 {
        block b4:  // preds: b3, succs: b6
    } else {
        block b5:   // preds: b3
        16    %18 = f2fmp %4 (0.000000)
                    // succs: b6
    }
    block b6:   // preds: b4 b5
    16    %19 = phi b4: %16, b5: %18
    16x3  %20 = f2fmp %5 (0.000000, 0.000000, 1.000000)
    32    %21 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %22 = vec4 %20.x, %19, %20.y, %20.z
    32x4  %23 = f2f32 %22
                @store_deref (%21, %23) (wrmask=xyzw, access=none)
                // succs: b7
    block b7:
}
";

const SWAP_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump float16_t u_zero (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3c00 = 1.000000)
    16     %2 = load_const (0x0000 = 0.000000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    1      %6 = load_const (true)
    32     %7 = deref_var &u_zero (uniform mediump float16_t)
    16     %8 = @load_deref (%7) (access=none)
    16     %9 = fsub %8, %0 (0.500000)
    16    %10 = fadd %9, %1 (1.000000)
    1     %11 = flt %2 (0.000000), %10 // preserve:inf
                // succs: b1 b2
    if %11 {
        block b1:   // preds: b0
        16    %12 = f2fmp %3 (1.000000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        1     %13 = load_const (false)
        32    %14 = load_const (0x00000000 = 0.000000)
        16    %15 = f2fmp %14 (0.000000)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    16    %16 = phi b1: %12, b2: %15
    1     %17 = phi b1: %6 (true), b2: %13 (false)
    1     %18 = inot %17
                // succs: b4 b5
    if %18 {
        block b4:   // preds: b3
        16    %19 = f2fmp %4 (0.000000)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    16    %20 = phi b4: %19, b5: %16
    16x3  %21 = f2fmp %5 (0.000000, 0.000000, 1.000000)
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %23 = vec4 %21.x, %20, %21.y, %21.z
    32x4  %24 = f2f32 %23
                @store_deref (%22, %24) (wrmask=xyzw, access=none)
                // succs: b7
    block b7:
}
";

const PRECISION_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_light (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 v_nrm (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_eye (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 v_dir (VARYING_SLOT_VAR2.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16x4   %0 = load_const (0x3800, 0x3666, 0x399a, 0x3c00) = (0.500000, 0.399902, 0.700195, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    16     %2 = load_const (0x4000 = 2.000000)
    32     %3 = deref_var &v_eye (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_light (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = f2f32 %6
    16     %8 = load_const (0x0000 = 0.000000)
    16x4   %9 = f2fmp %4
    1     %10 = feq %9.w, %8 (0.000000) // preserve:inf,nan
    16x4  %11 = f2fmp %7
    1     %12 = feq %11.w, %8 (0.000000) // preserve:inf,nan
    1     %13 = iand %10, %12
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        16x4  %14 = fsub %11, %9
        32x3  %15 = f2f32 %14.xyz
                    // succs: b3
    } else {
        block b2:   // preds: b0
        16x4  %16 = fneg %9 // preserve:inf
        32x3  %17 = f2f32 %16.xyz
        32x3  %18 = f2f32 %11.xyz
        16x3  %19 = fdiv %11.xyz, %11.www
        16x3  %20 = fdiv %9.xyz, %9.www
        16x3  %21 = fsub %19, %20
        32x3  %22 = f2f32 %21
        32x3  %23 = bcsel %12.xxx, %18, %22
        32x3  %24 = bcsel %10.xxx, %17, %23
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32x3  %25 = phi b1: %15, b2: %24
    16x3  %26 = f2fmp %25
    16    %27 = fdot3 %26, %26
    16    %28 = frsq %27
    16x3  %29 = fmul %26, %28.xxx
    32    %30 = deref_var &v_nrm (shader_in mediump vec3)
    32x3  %31 = @load_deref (%30) (access=none)
    16x3  %32 = f2fmp %31
    16    %33 = fdot3 %32, %32
    16    %34 = frsq %33
    16x3  %35 = fmul %32, %34.xxx
    32    %36 = deref_var &gl_FragColor (shader_out mediump vec4)
    16    %37 = f2fmp %1 (0.000000)
    16    %38 = fdot3 %35, %29
    16    %39 = fmax %37, %38 // preserve:inf,nan
    16x4  %40 = fmul %0 (0.500000, 0.399902, 0.700195, 1.000000), %39.xxxx
    16x3  %41 = fneg %29 // preserve:inf
    32x3  %42 = f2f32 %41
    16x3  %43 = f2fmp %42
    16    %44 = fdot3 %35, %43
    16x3  %45 = fmul %44.xxx, %35
    16x3  %46 = fmul %2 (2.000000).xxx, %45
    16x3  %47 = fsub %43, %46
    32    %48 = deref_var &v_dir (shader_in mediump vec3)
    32x3  %49 = @load_deref (%48) (access=none)
    16x3  %50 = f2fmp %49
    16    %51 = fdot3 %47, %50
    16    %52 = fmax %37, %51 // preserve:inf,nan
    16x4  %53 = fadd %40, %52.xxxx
    32x4  %54 = f2f32 %53
                @store_deref (%36, %54) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";

const PRECISION_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_light (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 v_nrm (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_eye (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 v_dir (VARYING_SLOT_VAR2.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16x4   %0 = load_const (0x3800, 0x3666, 0x399a, 0x3c00) = (0.500000, 0.399902, 0.700195, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    16     %2 = load_const (0x4000 = 2.000000)
    32     %3 = deref_var &v_eye (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &u_light (uniform mediump f16vec4)
    16x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = f2f32 %6
    16     %8 = load_const (0x0000 = 0.000000)
    16x4   %9 = f2fmp %4
    1     %10 = feq %9.w, %8 (0.000000) // preserve:inf,nan
    16x4  %11 = f2fmp %7
    1     %12 = feq %11.w, %8 (0.000000) // preserve:inf,nan
    1     %13 = iand %10, %12
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        16x4  %14 = fsub %11, %9
        32x3  %15 = f2f32 %14.xyz
        16x3  %16 = f2fmp %15
                    // succs: b3
    } else {
        block b2:   // preds: b0
        16x4  %17 = fneg %9 // preserve:inf
        32x3  %18 = f2f32 %17.xyz
        32x3  %19 = f2f32 %11.xyz
        16x3  %20 = fdiv %11.xyz, %11.www
        16x3  %21 = fdiv %9.xyz, %9.www
        16x3  %22 = fsub %20, %21
        32x3  %23 = f2f32 %22
        32x3  %24 = bcsel %12.xxx, %19, %23
        32x3  %25 = bcsel %10.xxx, %18, %24
        16x3  %26 = f2fmp %25
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32x3  %27 = phi b1: %15, b2: %25
    16x3  %28 = phi b1: %16, b2: %26
    16x3  %29 = mov %28
    16    %30 = fdot3 %29, %29
    16    %31 = frsq %30
    16x3  %32 = fmul %29, %31.xxx
    32    %33 = deref_var &v_nrm (shader_in mediump vec3)
    32x3  %34 = @load_deref (%33) (access=none)
    16x3  %35 = f2fmp %34
    16    %36 = fdot3 %35, %35
    16    %37 = frsq %36
    16x3  %38 = fmul %35, %37.xxx
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    16    %40 = f2fmp %1 (0.000000)
    16    %41 = fdot3 %38, %32
    16    %42 = fmax %40, %41 // preserve:inf,nan
    16x4  %43 = fmul %0 (0.500000, 0.399902, 0.700195, 1.000000), %42.xxxx
    16x3  %44 = fneg %32 // preserve:inf
    32x3  %45 = f2f32 %44
    16x3  %46 = f2fmp %45
    16    %47 = fdot3 %38, %46
    16x3  %48 = fmul %47.xxx, %38
    16x3  %49 = fmul %2 (2.000000).xxx, %48
    16x3  %50 = fsub %46, %49
    32    %51 = deref_var &v_dir (shader_in mediump vec3)
    32x3  %52 = @load_deref (%51) (access=none)
    16x3  %53 = f2fmp %52
    16    %54 = fdot3 %50, %53
    16    %55 = fmax %40, %54 // preserve:inf,nan
    16x4  %56 = fadd %43, %55.xxxx
    32x4  %57 = f2f32 %56
                @store_deref (%39, %57) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";
const TOP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int e (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 c (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float d (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float f (VARYING_SLOT_VAR1.y, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float g (VARYING_SLOT_VAR1.z, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000005)
    16x4   %1 = load_const (0x4000, 0xbe00, 0xbc00, 0xbc00) = (2.000000, -1.500000, -1.000000, -1.000000)
    16x4   %2 = load_const (0x3c00, 0xc740, 0x4480, 0xb800) = (1.000000, -7.250000, 4.500000, -0.500000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %6 = @load_interpolated_input (%5, %4 (0x0)) (base=1, component=2, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // g
    32     %7 = load_const (0x00000000)
    32x2   %8 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %9 = @load_interpolated_input (%8, %7 (0x0)) (base=1, component=1, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // f
    32    %10 = ftrunc %9
    32    %11 = deref_var &e (uniform mediump int)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = iadd %0 (0x5), %12
    32    %14 = i2f32 %13
    32x4  %15 = vec4 %3 (0x3f800000), %6, %10, %14
    32    %16 = load_const (0x00000000)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %18 = @load_interpolated_input (%17, %16 (0x0)) (base=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // d
    16    %19 = f2fmp %18
    16    %20 = load_const (0x3cff = 1.249023)
    1     %21 = fge %19, %20 (1.249023) // preserve:inf
                // succs: b1 b2
    if %21 {
        block b1:   // preds: b0
        32    %22 = load_const (0x00000000)
        32x2  %23 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
        32x4  %24 = @load_interpolated_input (%23, %22 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // c
        16x4  %25 = f2fmp %24
        16x4  %26 = fmul %25, %1 (2.000000, -1.500000, -1.000000, -1.000000)
        16x4  %27 = fadd %26, %2 (1.000000, -7.250000, 4.500000, -0.500000)
        32x4  %28 = f2f32 %27
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32x4  %29 = phi b1: %28, b2: %15
    32x4  %30 = mov %29
    32    %31 = load_const (0x00000000)
                @store_output (%30, %31 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b4
    block b4:
}
";
const TOP_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int e (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 c (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float d (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float f (VARYING_SLOT_VAR1.y, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float g (VARYING_SLOT_VAR1.z, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000005)
    16x4   %1 = load_const (0x4000, 0xbe00, 0xbc00, 0xbc00) = (2.000000, -1.500000, -1.000000, -1.000000)
    16x4   %2 = load_const (0x3c00, 0xc740, 0x4480, 0xb800) = (1.000000, -7.250000, 4.500000, -0.500000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %6 = @load_interpolated_input (%5, %4 (0x0)) (base=1, component=2, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // g
    32     %7 = load_const (0x00000000)
    32x2   %8 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %9 = @load_interpolated_input (%8, %7 (0x0)) (base=1, component=1, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // f
    32    %10 = ftrunc %9
    32    %11 = deref_var &e (uniform mediump int)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = iadd %0 (0x5), %12
    32    %14 = i2f32 %13
    32x4  %15 = vec4 %3 (0x3f800000), %6, %10, %14
    32    %16 = load_const (0x00000000)
    32x2  %17 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %18 = @load_interpolated_input (%17, %16 (0x0)) (base=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // d
    16    %19 = f2fmp %18
    16    %20 = load_const (0x3cff = 1.249023)
    1     %21 = fge %19, %20 (1.249023) // preserve:inf
    32x2  %22 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %23 = load_const (0x00000000)
    32x4  %24 = @load_interpolated_input (%22, %23 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // c
                // succs: b1 b2
    if %21 {
        block b1:   // preds: b0
        16x4  %25 = f2fmp %24
        16x4  %26 = fmul %25, %1 (2.000000, -1.500000, -1.000000, -1.000000)
        16x4  %27 = fadd %26, %2 (1.000000, -7.250000, 4.500000, -0.500000)
        32x4  %28 = f2f32 %27
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32x4  %29 = phi b1: %28, b2: %15
    32x4  %30 = mov %29
    32    %31 = load_const (0x00000000)
                @store_output (%30, %31 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b4
    block b4:
}
";
