// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes of the link's and the driver's loops on shaders with loops
//! (step S7x): each case is Mesa 26.2.1's NIR before and after the pass in
//! a pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run).

use super::parse::check;
use super::Stage;
use super::{opt_constant_folding, opt_dce, opt_if, opt_loop, Shader};

/// deqp_loops2_fs_disc_always (fragment), the 2nd nir_opt_dce.
#[test]
fn a_dead_compare_in_a_loop_goes() {
    check(Stage::Fragment, DCE_LOOP_BEFORE, Some(DCE_LOOP_AFTER), &mut opt_dce::opt_dce);
}

/// nir_opt_loop.
#[test]
fn two_terminators_merge() {
    check(Stage::Fragment, MERGE_BEFORE, Some(MERGE_AFTER), &mut opt_loop::opt_loop);
}

/// 1st nir_opt_loop.
#[test]
fn the_initial_break_is_peeled() {
    check(Stage::Fragment, PEEL_BEFORE, Some(PEEL_AFTER), &mut opt_loop::opt_loop);
}

/// (fragment), the 1st nir_opt_if (`gl_nir_opts`, no option).
#[test]
fn an_alu_of_a_header_phi_is_split() {
    check(Stage::Fragment, SPLIT_BEFORE, Some(SPLIT_AFTER), &mut |sh: &mut Shader| opt_if::opt_if(sh, 0));
}

/// 2nd nir_opt_constant_folding (after the loop's unroll).
#[test]
fn a_constant_demote_if_folds() {
    check(Stage::Fragment, DEMOTE_BEFORE, Some(DEMOTE_AFTER), &mut opt_constant_folding::opt_constant_folding);
}

const DCE_LOOP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_two (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v_color (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32     %5 = phi b0: %0 (0x0), b4: %11
        32     %6 = deref_var &ui_two (uniform mediump int)
        32     %7 = @load_deref (%6) (access=none)
        1      %8 = ilt %5, %7
        1      %9 = ige %5, %7
                    // succs: b2 b3
        if %9 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        1     %10 = ilt %0 (0x0), %5
                    @demote_if (%10)
        32    %11 = iadd %5, %1 (0x1)
                    // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
const DCE_LOOP_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &v_color (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32     %5 = phi b0: %0 (0x0), b4: %10
        32     %6 = deref_var &ui_two (uniform mediump int)
        32     %7 = @load_deref (%6) (access=none)
        1      %8 = ige %5, %7
                    // succs: b2 b3
        if %8 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        1      %9 = ilt %0 (0x0), %5
                    @demote_if (%9)
        32    %10 = iadd %5, %1 (0x1)
                    // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
const MERGE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump f16vec4 u_k (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x4000 = 2.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    16     %3 = load_const (0x4800 = 8.000000)
    16     %4 = load_const (0x3c00 = 1.000000)
    32x3   %5 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32     %6 = deref_var &u_k (uniform mediump f16vec4)
    16x4   %7 = @load_deref (%6) (access=none)
    16     %8 = fmul %7.x, %0 (2.000000)
    32     %9 = f2f32 %8
    16    %10 = f2fmp %9
    16    %11 = fceil %10
    16    %12 = f2fmp %1 (0.000000)
    16    %13 = f2fmp %2 (0.000000)
                // succs: b1
    loop {
        block b1:   // preds: b0 b7
        16    %14 = phi b0: %12, b7: %21
        16    %15 = phi b0: %13, b7: %22
        1     %16 = flt %15, %3 (8.000000) // preserve:inf
        1     %17 = inot %16
                    // succs: b2 b3
        if %17 {
            block b2:// preds: b1
            break
            // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        1     %18 = fge %15, %11 // preserve:inf
                    // succs: b5 b6
        if %18 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:   // preds: b6
        32    %19 = deref_var &u_k (uniform mediump f16vec4)
        16x4  %20 = @load_deref (%19) (access=none)
        16    %21 = fadd %14, %20.y
        16    %22 = fadd %15, %4 (1.000000)
                    // succs: b1
    }
    block b8:   // preds: b2 b5
    16x3  %23 = f2fmp %5 (0.000000, 0.000000, 1.000000)
    32    %24 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %25 = vec4 %14, %23.x, %23.y, %23.z
    32x4  %26 = f2f32 %25
                @store_deref (%24, %26) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
const MERGE_AFTER: &str = r"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x4000 = 2.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    16     %3 = load_const (0x4800 = 8.000000)
    16     %4 = load_const (0x3c00 = 1.000000)
    32x3   %5 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32     %6 = deref_var &u_k (uniform mediump f16vec4)
    16x4   %7 = @load_deref (%6) (access=none)
    16     %8 = fmul %7.x, %0 (2.000000)
    32     %9 = f2f32 %8
    16    %10 = f2fmp %9
    16    %11 = fceil %10
    16    %12 = f2fmp %1 (0.000000)
    16    %13 = f2fmp %2 (0.000000)
                // succs: b1
    loop {
        block b1:   // preds: b0 b7
        16    %14 = phi b0: %12, b7: %24
        16    %15 = phi b0: %13, b7: %25
        1     %16 = flt %15, %3 (8.000000) // preserve:inf
        1     %17 = inot %16
                    // succs: b2 b3
        if %17 {
            block b2:   // preds: b1
            1     %18 = undefined
                        // succs: b4
        } else {
            block b3:   // preds: b1
            1     %19 = fge %15, %11 // preserve:inf
                        // succs: b4
        }
        block b4:   // preds: b2 b3
        1     %20 = phi b2: %18, b3: %19
        1     %21 = ior %20, %17
                    // succs: b5 b6
        if %21 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:   // preds: b6
        32    %22 = deref_var &u_k (uniform mediump f16vec4)
        16x4  %23 = @load_deref (%22) (access=none)
        16    %24 = fadd %14, %23.y
        16    %25 = fadd %15, %4 (1.000000)
                    // succs: b1
    }
    block b8:   // preds: b5
    16x3  %26 = f2fmp %5 (0.000000, 0.000000, 1.000000)
    32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %28 = vec4 %14, %26.x, %26.y, %26.z
    32x4  %29 = f2f32 %28
                @store_deref (%27, %29) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
const PEEL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x00000001)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32x4   %5 = phi b0: %4, b4: %11
        32     %6 = phi b0: %0 (0x0), b4: %12
        1      %7 = ilt %6, %1 (0x28)
        1      %8 = inot %7
                    // succs: b2 b3
        if %8 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32     %9 = deref_var &v (shader_in highp vec4)
        32x4  %10 = @load_deref (%9) (access=none)
        32x4  %11 = fmul %5, %10
        32    %12 = iadd %6, %2 (0x1)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
                @store_deref (%13, %5) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const PEEL_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x00000001)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    1      %5 = ilt %0 (0x0), %1 (0x28)
    1      %6 = inot %5
                // succs: b1 b2
    if %6 {
        block b1:  // preds: b0, succs: b8
    } else {
        block b2:  // preds: b0, succs: b3
        loop {
            block b3:   // preds: b2 b6
            32x4   %7 = phi b2: %4, b6: %11
            32     %8 = phi b2: %0 (0x0), b6: %12
            32     %9 = deref_var &v (shader_in highp vec4)
            32x4  %10 = @load_deref (%9) (access=none)
            32x4  %11 = fmul %7, %10
            32    %12 = iadd %8, %2 (0x1)
            1     %13 = ilt %12, %1 (0x28)
            1     %14 = inot %13
                        // succs: b4 b5
            if %14 {
                block b4:// preds: b3
                break
                // succs: b7
            } else {
                block b5:  // preds: b3, succs: b6
            }
            block b6:  // preds: b5, succs: b3
        }
        block b7:  // preds: b4, succs: b8
    }
    block b8:   // preds: b1 b7
    32x4  %15 = phi b1: %4, b7: %11
    32    %16 = deref_var &gl_FragColor (shader_out mediump vec4)
                @store_deref (%16, %15) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
const SPLIT_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_three (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = load_const (0x00000002)
    32     %3 = deref_var &v_coords (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16x4   %6 = phi b0: %5, b4: %13
        32     %7 = phi b0: %0 (0x0), b4: %8
        32     %8 = iadd %7, %1 (0x1)
        32     %9 = deref_var &ui_three (uniform mediump int)
        32    %10 = @load_deref (%9) (access=none)
        1     %11 = ige %7, %10
                    // succs: b2 b3
        if %11 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        1     %12 = ilt %8, %2 (0x2)
        16x4  %13 = bcsel %12.xxxx, %6.yzwx, %6
                    // succs: b1
    }
    block b5:   // preds: b2
    16    %14 = load_const (0x3c00 = 1.000000)
    32    %15 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %16 = vec4 %6.x, %6.y, %6.z, %14 (0x3c00)
    32x4  %17 = f2f32 %16
                @store_deref (%15, %17) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const SPLIT_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = load_const (0x00000002)
    32     %3 = deref_var &v_coords (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32     %6 = iadd %0 (0x0), %1 (0x1)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16x4   %7 = phi b0: %5, b4: %14
        32     %8 = phi b0: %0 (0x0), b4: %9
        32     %9 = phi b0: %6, b4: %15
        32    %10 = deref_var &ui_three (uniform mediump int)
        32    %11 = @load_deref (%10) (access=none)
        1     %12 = ige %8, %11
                    // succs: b2 b3
        if %12 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        1     %13 = ilt %9, %2 (0x2)
        16x4  %14 = bcsel %13.xxxx, %7.yzwx, %7
        32    %15 = iadd %9, %1 (0x1)
                    // succs: b1
    }
    block b5:   // preds: b2
    16    %16 = load_const (0x3c00 = 1.000000)
    32    %17 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %18 = vec4 %7.x, %7.y, %7.z, %16 (0x3c00)
    32x4  %19 = f2f32 %18
                @store_deref (%17, %19) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const DEMOTE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v_color (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32    %3 = load_const (0x00000000)
    32    %4 = load_const (0x00000001)
    1     %5 = load_const (true)
    1     %6 = load_const (false)
               @demote_if (%6 (false))
    1     %7 = ilt %3 (0x0), %4 (0x1)
               @demote_if (%7)
               // succs: b1
    block b1:
}
";
const DEMOTE_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v_color (shader_in mediump vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
    1     %3 = load_const (true)
               @demote
               // succs: b1
    block b1:
}
";
