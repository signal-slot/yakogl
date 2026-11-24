// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes of the link's and the driver's loops on shaders with loops
//! (step S7x): each case is Mesa 26.2.1's NIR before and after the pass in
//! a pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run).

use super::parse::check;
use super::Stage;
use super::{
    lower_phis_to_scalar, lower_vars_to_ssa, opt_constant_folding, opt_dce, opt_if, opt_loop, opt_loop_unroll, Shader,
};

/// A compare nothing reads goes from a loop body; the counter's `iadd`,
/// read only by the header phi through the back edge, stays because the
/// walk repeats until the header phis mark nothing new.
/// deqp_loops2_fs_disc_always (fragment), the 2nd nir_opt_dce.
#[test]
fn a_dead_compare_in_a_loop_goes() {
    check(Stage::Fragment, DCE_LOOP_BEFORE, Some(DCE_LOOP_AFTER), &mut opt_dce::opt_dce);
}

/// Two `if`s in a row that each only break become one on the `ior` of
/// their conditions; the compare between them moves into the first's
/// else side, read after it through a phi of it and an undef
/// (`opt_loop_merge_terminators`). deadloop_mul2 (fragment), the 1st
/// nir_opt_loop.
#[test]
fn two_terminators_merge() {
    check(Stage::Fragment, MERGE_BEFORE, Some(MERGE_AFTER), &mut opt_loop::opt_loop);
}

/// A loop's first test of its counter is peeled before it: the loop goes
/// into the else side of an `if` on that test and becomes a do-while
/// whose test comes last (`opt_loop_peel_initial_break`, through
/// LCSSA phis and registers). deqp_loops3_fs_for_highp_40 (fragment), the
/// 1st nir_opt_loop.
#[test]
fn the_initial_break_is_peeled() {
    check(Stage::Fragment, PEEL_BEFORE, Some(PEEL_AFTER), &mut opt_loop::opt_loop);
}

/// An `iadd` of the header that reads a header phi is split: one copy
/// before the loop (its first value), one at the end of the body (the
/// next), and a new header phi of the two takes its uses
/// (`opt_split_alu_of_phi`). deqp_loops2_fs_wh_uni_conditional_body
/// (fragment), the 1st nir_opt_if (`gl_nir_opts`, no option).
#[test]
fn an_alu_of_a_header_phi_is_split() {
    check(Stage::Fragment, SPLIT_BEFORE, Some(SPLIT_AFTER), &mut |sh: &mut Shader| opt_if::opt_if(sh, 0));
}

/// A loop of a known trip count (one iteration) is copied out and goes;
/// the original body's defs leave undefs at the top
/// (`simple_unroll`, `nir_cf_delete`). negzero_loop_neg1 (fragment),
/// the 1st nir_opt_loop_unroll.
#[test]
fn a_loop_of_one_iteration_is_unrolled() {
    check(Stage::Fragment, UNROLL_BEFORE, Some(UNROLL_AFTER), &mut opt_loop_unroll::opt_loop_unroll);
}

/// A `demote_if` of a constant goes, a `demote` in its place when the
/// constant is true; the folded `ilt` and the dead constants go with
/// it. deqp_ctrlflow_disc_function_static_loop_always (fragment), the
/// 2nd nir_opt_constant_folding (after the loop's unroll).
#[test]
fn a_constant_demote_if_folds() {
    check(Stage::Fragment, DEMOTE_BEFORE, Some(DEMOTE_AFTER), &mut opt_constant_folding::opt_constant_folding);
}

/// Locals stored in a loop become header phis, placed by the phi builder
/// at the iterated dominance frontier of their stores; each load becomes
/// a `mov`. deqp_loops3_fs_for_highp_40 (fragment), the 1st
/// nir_lower_vars_to_ssa (before the link); the locals Mesa prints as
/// `const_temp#1` and `const_temp#2` are named apart for the test reader,
/// and the unused `assignment_tmp#0` is left out.
#[test]
fn locals_stored_in_a_loop_become_phis() {
    check(Stage::Fragment, VARS_BEFORE, Some(VARS_AFTER), &mut lower_vars_to_ssa::lower_vars_to_ssa);
}

/// A vector header phi becomes scalar phis, each source a `mov` of its
/// channel at the end of its predecessor, and a `vec4` after the phis
/// takes its uses (the state tracker's default filter).
/// deqp_loops3_fs_for_highp_40 (fragment), the 1st nir_lower_phis_to_scalar
/// (st_glsl_to_nir.cpp:326).
#[test]
fn a_vector_header_phi_is_scalarized() {
    check(Stage::Fragment, PHIS_BEFORE, Some(PHIS_AFTER), &mut |sh: &mut Shader| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Default)
    });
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
const UNROLL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec2 a2 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = load_const (0x3e800000 = 0.250000)
    32x2   %4 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    1      %5 = load_const (true)
    1      %6 = load_const (false)
                // succs: b1 b7
    if %5 (true) {
        block b1:  // preds: b0, succs: b2
        loop {
            block b2:   // preds: b1 b5
            32     %7 = phi b1: %0 (0x0), b5: %9
            32     %8 = phi b1: %0 (0x0), b5: %10
            32     %9 = fneg %7 // preserve:inf
            32    %10 = iadd %8, %1 (0x1)
            1     %11 = ilt %10, %1 (0x1)
            1     %12 = ige %10, %1 (0x1)
                        // succs: b3 b4
            if %12 {
                block b3:// preds: b2
                break
                // succs: b6
            } else {
                block b4:  // preds: b2, succs: b5
            }
            block b5:  // preds: b4, succs: b2
        }
        block b6:  // preds: b3, succs: b8
    } else {
        block b7:  // preds: b0, succs: b8
    }
    block b8:   // preds: b6 b7
    32    %13 = phi b6: %9, b7: %0 (0x0)
    32    %14 = deref_var &a2 (shader_in highp vec2)
    32x2  %15 = @load_deref (%14) (access=none)
    1     %16 = flt %15.x, %13 // preserve:inf
    32    %17 = bcsel %16, %2 (0x3f800000), %3 (0x3e800000)
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %19 = vec4 %17, %15.y, %4 (0x0, 0x3f800000).x, %4 (0x0, 0x3f800000).y
                @store_deref (%18, %19) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
const UNROLL_AFTER: &str = r"impl main {
    block b0:   // preds:
    1      %0 = undefined
    1      %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = load_const (0x00000001)
    32     %8 = load_const (0x3f800000 = 1.000000)
    32     %9 = load_const (0x3e800000 = 0.250000)
    32x2  %10 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    1     %11 = load_const (true)
    1     %12 = load_const (false)
                // succs: b1 b2
    if %11 (true) {
        block b1:   // preds: b0
        32    %13 = fneg %6 (0.000000) // preserve:inf
        32    %14 = iadd %6 (0x0), %7 (0x1)
        1     %15 = ilt %14, %7 (0x1)
        1     %16 = ige %14, %7 (0x1)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %17 = phi b1: %13, b2: %6 (0x0)
    32    %18 = deref_var &a2 (shader_in highp vec2)
    32x2  %19 = @load_deref (%18) (access=none)
    1     %20 = flt %19.x, %17 // preserve:inf
    32    %21 = bcsel %20, %8 (0x3f800000), %9 (0x3e800000)
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %23 = vec4 %21, %19.y, %10 (0x0, 0x3f800000).x, %10 (0x0, 0x3f800000).y
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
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
const VARS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_limit
    decl_var  INTERP_MODE_NONE none int const_step
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_limit (function_temp int)
    32     %5 = load_const (0x00000028 = 40)
                @store_deref (%4, %5 (0x28)) (wrmask=x, access=none)
    32     %6 = deref_var &const_step (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &c (function_temp highp vec4)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_var &i (function_temp mediump int)
    32    %12 = deref_var &const_temp (function_temp int)
    32    %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %14 = deref_var &i (function_temp mediump int)
        32    %15 = @load_deref (%14) (access=none)
        32    %16 = deref_var &const_limit (function_temp int)
        32    %17 = @load_deref (%16) (access=none)
        1     %18 = ilt %15, %17
        1     %19 = inot %18
                    // succs: b2 b3
        if %19 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %20 = deref_var &c (function_temp highp vec4)
        32    %21 = deref_var &c (function_temp highp vec4)
        32x4  %22 = @load_deref (%21) (access=none)
        32    %23 = deref_var &v (shader_in highp vec4)
        32x4  %24 = @load_deref (%23) (access=none)
        32x4  %25 = fmul %22, %24
                    @store_deref (%20, %25) (wrmask=xyzw, access=none)
        32    %26 = deref_var &i (function_temp mediump int)
        32    %27 = deref_var &i (function_temp mediump int)
        32    %28 = @load_deref (%27) (access=none)
        32    %29 = deref_var &const_step (function_temp int)
        32    %30 = @load_deref (%29) (access=none)
        32    %31 = iadd %28, %30
                    @store_deref (%26, %31) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %32 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %33 = deref_var &c (function_temp highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
                @store_deref (%32, %34) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const VARS_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_limit
    decl_var  INTERP_MODE_NONE none int const_step
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
    32     %4 = deref_var &const_limit (function_temp int)
    32     %5 = load_const (0x00000028 = 40)
    32     %6 = deref_var &const_step (function_temp int)
    32     %7 = load_const (0x00000001)
    32     %8 = deref_var &c (function_temp highp vec4)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &i (function_temp mediump int)
    32    %12 = deref_var &const_temp (function_temp int)
    32    %13 = mov %3 (0x0)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32x4  %14 = phi b0: %10, b4: %27
        32    %15 = phi b0: %13, b4: %33
        32    %16 = deref_var &i (function_temp mediump int)
        32    %17 = mov %15
        32    %18 = deref_var &const_limit (function_temp int)
        32    %19 = mov %5 (0x28)
        1     %20 = ilt %17, %19
        1     %21 = inot %20
                    // succs: b2 b3
        if %21 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %22 = deref_var &c (function_temp highp vec4)
        32    %23 = deref_var &c (function_temp highp vec4)
        32x4  %24 = mov %14
        32    %25 = deref_var &v (shader_in highp vec4)
        32x4  %26 = @load_deref (%25) (access=none)
        32x4  %27 = fmul %24, %26
        32    %28 = deref_var &i (function_temp mediump int)
        32    %29 = deref_var &i (function_temp mediump int)
        32    %30 = mov %15
        32    %31 = deref_var &const_step (function_temp int)
        32    %32 = mov %7 (0x1)
        32    %33 = iadd %30, %32
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %34 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %35 = deref_var &c (function_temp highp vec4)
    32x4  %36 = mov %14
                @store_deref (%34, %36) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const PHIS_BEFORE: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x00000001)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x4   %4 = @load_interpolated_input (%3, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32     %7 = mov %4.z
    32     %8 = mov %4.w
    32x4   %9 = vec4 %5, %6, %7, %8
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32x4  %10 = phi b0: %9, b4: %12
        32    %11 = phi b0: %0 (0x0), b4: %13
        32x4  %12 = fmul %10, %9
        32    %13 = iadd %11, %2 (0x1)
        1     %14 = ige %13, %1 (0x28)
                    // succs: b2 b3
        if %14 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3, succs: b1
    }
    block b5:// preds: b2
    @store_output (%12, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
    // succs: b6
    block b6:
}
";
const PHIS_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x00000001)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x4   %4 = @load_interpolated_input (%3, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32     %7 = mov %4.z
    32     %8 = mov %4.w
    32x4   %9 = vec4 %5, %6, %7, %8
    32    %10 = mov %9.x
    32    %11 = mov %9.y
    32    %12 = mov %9.z
    32    %13 = mov %9.w
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %14 = phi b0: %10, b4: %23
        32    %15 = phi b0: %11, b4: %24
        32    %16 = phi b0: %12, b4: %25
        32    %17 = phi b0: %13, b4: %26
        32    %18 = phi b0: %0 (0x0), b4: %21
        32x4  %19 = vec4 %14, %15, %16, %17
        32x4  %20 = fmul %19, %9
        32    %21 = iadd %18, %2 (0x1)
        1     %22 = ige %21, %1 (0x28)
                    // succs: b2 b3
        if %22 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %23 = mov %20.x
        32    %24 = mov %20.y
        32    %25 = mov %20.z
        32    %26 = mov %20.w
                    // succs: b1
    }
    block b5:// preds: b2
    @store_output (%20, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
    // succs: b6
    block b6:
}
";
