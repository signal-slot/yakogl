// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes of the link's and the driver's loops on shaders with loops
//! (step S7x): each case is Mesa 26.2.1's NIR before and after the pass in
//! a pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run).

use super::parse::check;
use super::Stage;
use super::{
    lower_phis_to_scalar, lower_vars_to_ssa, opt_constant_folding, opt_dce, opt_dead_cf, opt_if, opt_loop,
    opt_loop_unroll, Shader,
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

/// A loop whose count is known only from the array it stores to (a
/// `mat2` indexed by the counter: 2) is copied twice as a ladder of `if`s
/// and a new loop follows in the innermost continue branch; there the
/// store, out of bounds from the start value 0 plus 2, goes
/// (`partial_unroll`, `remove_out_of_bounds_induction_use`).
/// deqp_idxloc_fs_mat2_dd (fragment), the 1st nir_opt_loop_unroll.
#[test]
fn a_loop_of_a_guessed_count_is_partly_unrolled() {
    check(Stage::Fragment, PARTIAL_BEFORE, Some(PARTIAL_AFTER), &mut opt_loop_unroll::opt_loop_unroll);
}

/// The same for a loop that loads from the array: in the new loop the
/// load, out of bounds, is read as an undef made at the top of the impl
/// (`remove_out_of_bounds_induction_use`, `nir_undef`).
/// deqp_gaps_loops_fs_kept_for_index (fragment), the 2nd
/// nir_opt_loop_unroll.
#[test]
fn an_out_of_bounds_load_of_a_partly_unrolled_loop_is_an_undef() {
    check(Stage::Fragment, PARTIAL_LOAD_BEFORE, Some(PARTIAL_LOAD_AFTER), &mut opt_loop_unroll::opt_loop_unroll);
}

/// A dead loop goes, and then each deref is copied into every block that
/// uses it: the `deref_var` of the array, used by the `deref_array`s of
/// the nested `if`s, gets a copy in each of their blocks
/// (`nir_rematerialize_derefs_in_use_blocks_impl` after a change).
/// deqp_idxloc_fs_uni_vec3 (fragment), the nir_opt_dead_cf that removes
/// the loop the partial unroll left.
#[test]
fn derefs_are_copied_into_their_use_blocks_after_dead_cf() {
    check(Stage::Fragment, REMAT_BEFORE, Some(REMAT_AFTER), &mut opt_dead_cf::opt_dead_cf);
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
const PARTIAL_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_zero (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_one (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_two (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    16     %1 = load_const (0x3800 = 0.500000)
    32     %2 = load_const (0x00000001)
    32     %3 = deref_var &v_coords (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        16x4   %6 = phi b0: %5, b4: %15
        32     %7 = phi b0: %0 (0x0), b4: %16
        32     %8 = deref_var &ui_two (uniform mediump int)
        32     %9 = @load_deref (%8) (access=none)
        1     %10 = ilt %7, %9
        1     %11 = ige %7, %9
                    // succs: b2 b3
        if %11 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %12 = deref_var &tmp (function_temp mediump f16mat2)
        32    %13 = deref_array &(*%12)[%7] (function_temp mediump f16vec2)  // &tmp[%7]
        16x2  %14 = mov %6.xy
                    @store_deref (%13, %14) (wrmask=xy, access=none)
        16x4  %15 = fmul %6.yzwx, %1 (0.500000).xxxx
        32    %16 = iadd %7, %2 (0x1)
                    // succs: b1
    }
    block b5:   // preds: b2
    16x2  %17 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    32    %18 = deref_var &ui_zero (uniform mediump int)
    32    %19 = @load_deref (%18) (access=none)
    32    %20 = deref_var &tmp (function_temp mediump f16mat2)
    32    %21 = deref_array &(*%20)[%19] (function_temp mediump f16vec2)  // &tmp[%19]
    16x2  %22 = @load_deref (%21) (access=none)
    16x2  %23 = fadd %17 (0.000000, 0.000000), %22
    32    %24 = deref_var &ui_one (uniform mediump int)
    32    %25 = @load_deref (%24) (access=none)
    32    %26 = deref_array &(*%20)[%25] (function_temp mediump f16vec2)  // &tmp[%25]
    16x2  %27 = @load_deref (%26) (access=none)
    16x2  %28 = fadd %23, %27
    16x2  %29 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32    %30 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %31 = vec4 %28.x, %28.y, %29 (0x0, 0x3c00).x, %29 (0x0, 0x3c00).y
    32x4  %32 = f2f32 %31
                @store_deref (%30, %32) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
";
const PARTIAL_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_zero (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_one (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_two (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    block b0:   // preds:
    32     %0 = undefined
    16x4   %1 = undefined
    16x2   %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    1      %5 = undefined
    1      %6 = undefined
    32     %7 = undefined
    32     %8 = undefined
    32     %9 = undefined
    16x4  %10 = undefined
    32    %11 = load_const (0x00000000)
    16    %12 = load_const (0x3800 = 0.500000)
    32    %13 = load_const (0x00000001)
    32    %14 = deref_var &v_coords (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
    32    %17 = deref_var &ui_two (uniform mediump int)
    32    %18 = @load_deref (%17) (access=none)
    1     %19 = ilt %11 (0x0), %18
    1     %20 = ige %11 (0x0), %18
                // succs: b1 b2
    if %20 {
        block b1:  // preds: b0, succs: b11
    } else {
        block b2:   // preds: b0
        32    %21 = deref_var &tmp (function_temp mediump f16mat2)
        32    %22 = deref_array &(*%21)[0] (function_temp mediump f16vec2)  // &tmp[0]
        16x2  %23 = mov %16.xy
                    @store_deref (%22, %23) (wrmask=xy, access=none)
        16x4  %24 = fmul %16.yzwx, %12 (0.500000).xxxx
        32    %25 = iadd %11 (0x0), %13 (0x1)
        32    %26 = deref_var &ui_two (uniform mediump int)
        32    %27 = @load_deref (%26) (access=none)
        1     %28 = ilt %25, %27
        1     %29 = ige %25, %27
                    // succs: b3 b4
        if %29 {
            block b3:  // preds: b2, succs: b10
        } else {
            block b4:   // preds: b2
            32    %30 = deref_var &tmp (function_temp mediump f16mat2)
            32    %31 = deref_array &(*%30)[%25] (function_temp mediump f16vec2)  // &tmp[%25]
            16x2  %32 = mov %24.xy
                        @store_deref (%31, %32) (wrmask=xy, access=none)
            16x4  %33 = fmul %24.yzwx, %12 (0.500000).xxxx
            32    %34 = iadd %25, %13 (0x1)
                        // succs: b5
            loop {
                block b5:   // preds: b4 b8
                16x4  %35 = phi b4: %33, b8: %44
                32    %36 = phi b4: %34, b8: %45
                32    %37 = deref_var &ui_two (uniform mediump int)
                32    %38 = @load_deref (%37) (access=none)
                1     %39 = ilt %36, %38
                1     %40 = ige %36, %38
                            // succs: b6 b7
                if %40 {
                    block b6:// preds: b5
                    break
                    // succs: b9
                } else {
                    block b7:   // preds: b5
                    32    %41 = deref_var &tmp (function_temp mediump f16mat2)
                    32    %42 = deref_array &(*%41)[%36] (function_temp mediump f16vec2)  // &tmp[%36]
                    16x2  %43 = mov %35.xy
                    16x4  %44 = fmul %35.yzwx, %12 (0.500000).xxxx
                    32    %45 = iadd %36, %13 (0x1)
                                // succs: b8
                }
                block b8:  // preds: b7, succs: b5
            }
            block b9:  // preds: b6, succs: b10
        }
        block b10:  // preds: b3 b9, succs: b11
    }
    block b11:  // preds: b1 b10
    16x2  %46 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    32    %47 = deref_var &ui_zero (uniform mediump int)
    32    %48 = @load_deref (%47) (access=none)
    32    %49 = deref_var &tmp (function_temp mediump f16mat2)
    32    %50 = deref_array &(*%49)[%48] (function_temp mediump f16vec2)  // &tmp[%48]
    16x2  %51 = @load_deref (%50) (access=none)
    16x2  %52 = fadd %46 (0.000000, 0.000000), %51
    32    %53 = deref_var &ui_one (uniform mediump int)
    32    %54 = @load_deref (%53) (access=none)
    32    %55 = deref_array &(*%49)[%54] (function_temp mediump f16vec2)  // &tmp[%54]
    16x2  %56 = @load_deref (%55) (access=none)
    16x2  %57 = fadd %52, %56
    16x2  %58 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32    %59 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %60 = vec4 %57.x, %57.y, %58 (0x0, 0x3c00).x, %58 (0x0, 0x3c00).y
    32x4  %61 = f2f32 %60
                @store_deref (%59, %61) (wrmask=xyzw, access=none)
                // succs: b12
    block b12:
}
";
const PARTIAL_LOAD_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_two (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    16     %1 = load_const (0x3800 = 0.500000)
    32     %2 = load_const (0x00000001)
    32     %3 = deref_var &v_coords (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    32     %6 = deref_var &ui_two (uniform mediump int)
    32     %7 = @load_deref (%6) (access=none)
    1      %8 = ige %0 (0x0), %7
    1      %9 = ilt %0 (0x0), %7
                // succs: b1 b10
    if %9 {
        block b1:   // preds: b0
        32    %10 = deref_var &tmp (function_temp mediump f16mat2)
        32    %11 = deref_array &(*%10)[0] (function_temp mediump f16vec2)  // &tmp[0]
        16x2  %12 = mov %5.xy
                    @store_deref (%11, %12) (wrmask=xy, access=none)
        16x4  %13 = fmul %5.yzwx, %1 (0.500000).xxxx
        1     %14 = ige %2 (0x1), %7
        1     %15 = ilt %2 (0x1), %7
                    // succs: b2 b8
        if %15 {
            block b2:   // preds: b1
            32    %16 = deref_array &(*%10)[1] (function_temp mediump f16vec2)  // &tmp[1]
            16x2  %17 = mov %13.xy
                        @store_deref (%16, %17) (wrmask=xy, access=none)
            32    %18 = load_const (0x00000002 = 0.000000)
            32    %19 = load_const (0x00000002)
                        // succs: b3
            loop {
                block b3:   // preds: b2 b6
                32    %20 = phi b2: %19 (0x2), b6: %22
                1     %21 = ige %20, %7
                            // succs: b4 b5
                if %21 {
                    block b4:// preds: b3
                    break
                    // succs: b7
                } else {
                    block b5:  // preds: b3, succs: b6
                }
                block b6:   // preds: b5
                32    %22 = iadd %20, %2 (0x1)
                            // succs: b3
            }
            block b7:  // preds: b4, succs: b9
        } else {
            block b8:  // preds: b1, succs: b9
        }
        block b9:   // preds: b7 b8
        32    %23 = phi b7: %7, b8: %7
                    // succs: b11
    } else {
        block b10:  // preds: b0, succs: b11
    }
    block b11:  // preds: b9 b10
    32    %24 = phi b9: %23, b10: %7
    16x2  %25 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
                // succs: b12
    loop {
        block b12:  // preds: b11 b15
        16x2  %26 = phi b11: %25 (0.000000, 0.000000), b15: %32
        32    %27 = phi b11: %0 (0x0), b15: %33
        1     %28 = ige %27, %24
                    // succs: b13 b14
        if %28 {
            block b13:// preds: b12
            break
            // succs: b16
        } else {
            block b14:  // preds: b12, succs: b15
        }
        block b15:  // preds: b14
        32    %29 = deref_var &tmp (function_temp mediump f16mat2)
        32    %30 = deref_array &(*%29)[%27] (function_temp mediump f16vec2)  // &tmp[%27]
        16x2  %31 = @load_deref (%30) (access=none)
        16x2  %32 = fadd %26, %31
        32    %33 = iadd %27, %2 (0x1)
                    // succs: b12
    }
    block b16:  // preds: b13
    16x2  %34 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32    %35 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %36 = vec4 %26.x, %26.y, %34 (0x0, 0x3c00).x, %34 (0x0, 0x3c00).y
    32x4  %37 = f2f32 %36
                @store_deref (%35, %37) (wrmask=xyzw, access=none)
                // succs: b17
    block b17:
}
";
const PARTIAL_LOAD_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_two (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    block b0:   // preds:
    32     %0 = undefined
    16x2   %1 = undefined
    16x2   %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    1      %5 = undefined
    32     %6 = undefined
    16x2   %7 = undefined
    16x2   %8 = undefined
    32     %9 = load_const (0x00000000)
    16    %10 = load_const (0x3800 = 0.500000)
    32    %11 = load_const (0x00000001)
    32    %12 = deref_var &v_coords (shader_in mediump vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    16x4  %14 = f2fmp %13
    32    %15 = deref_var &ui_two (uniform mediump int)
    32    %16 = @load_deref (%15) (access=none)
    1     %17 = ige %9 (0x0), %16
    1     %18 = ilt %9 (0x0), %16
                // succs: b1 b10
    if %18 {
        block b1:   // preds: b0
        32    %19 = deref_var &tmp (function_temp mediump f16mat2)
        32    %20 = deref_array &(*%19)[0] (function_temp mediump f16vec2)  // &tmp[0]
        16x2  %21 = mov %14.xy
                    @store_deref (%20, %21) (wrmask=xy, access=none)
        16x4  %22 = fmul %14.yzwx, %10 (0.500000).xxxx
        1     %23 = ige %11 (0x1), %16
        1     %24 = ilt %11 (0x1), %16
                    // succs: b2 b8
        if %24 {
            block b2:   // preds: b1
            32    %25 = deref_var &tmp (function_temp mediump f16mat2)
            32    %26 = deref_array &(*%25)[1] (function_temp mediump f16vec2)  // &tmp[1]
            16x2  %27 = mov %22.xy
                        @store_deref (%26, %27) (wrmask=xy, access=none)
            32    %28 = load_const (0x00000002 = 0.000000)
            32    %29 = load_const (0x00000002)
                        // succs: b3
            loop {
                block b3:   // preds: b2 b6
                32    %30 = phi b2: %29 (0x2), b6: %32
                1     %31 = ige %30, %16
                            // succs: b4 b5
                if %31 {
                    block b4:// preds: b3
                    break
                    // succs: b7
                } else {
                    block b5:  // preds: b3, succs: b6
                }
                block b6:   // preds: b5
                32    %32 = iadd %30, %11 (0x1)
                            // succs: b3
            }
            block b7:  // preds: b4, succs: b9
        } else {
            block b8:  // preds: b1, succs: b9
        }
        block b9:   // preds: b7 b8
        32    %33 = phi b7: %9 (0x0), b8: %9 (0x0)
        32    %34 = phi b7: %16, b8: %16
                    // succs: b11
    } else {
        block b10:  // preds: b0, succs: b11
    }
    block b11:  // preds: b9 b10
    32    %35 = phi b9: %33, b10: %9 (0x0)
    32    %36 = phi b9: %34, b10: %16
    16x2  %37 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    1     %38 = ige %35, %36
                // succs: b12 b13
    if %38 {
        block b12:  // preds: b11, succs: b22
    } else {
        block b13:  // preds: b11
        32    %39 = deref_var &tmp (function_temp mediump f16mat2)
        32    %40 = deref_array &(*%39)[%35] (function_temp mediump f16vec2)  // &tmp[%35]
        16x2  %41 = @load_deref (%40) (access=none)
        16x2  %42 = fadd %37 (0.000000, 0.000000), %41
        32    %43 = iadd %35, %11 (0x1)
        1     %44 = ige %43, %36
                    // succs: b14 b15
        if %44 {
            block b14:  // preds: b13, succs: b21
        } else {
            block b15:  // preds: b13
            32    %45 = deref_var &tmp (function_temp mediump f16mat2)
            32    %46 = deref_array &(*%45)[%43] (function_temp mediump f16vec2)  // &tmp[%43]
            16x2  %47 = @load_deref (%46) (access=none)
            16x2  %48 = fadd %42, %47
            32    %49 = iadd %43, %11 (0x1)
                        // succs: b16
            loop {
                block b16:  // preds: b15 b19
                16x2  %50 = phi b15: %48, b19: %56
                32    %51 = phi b15: %49, b19: %57
                1     %52 = ige %51, %36
                            // succs: b17 b18
                if %52 {
                    block b17:// preds: b16
                    break
                    // succs: b20
                } else {
                    block b18:  // preds: b16
                    32    %53 = deref_var &tmp (function_temp mediump f16mat2)
                    32    %54 = deref_array &(*%53)[%51] (function_temp mediump f16vec2)  // &tmp[%51]
                    16x2  %55 = @load_deref (%54) (access=none)
                    16x2  %56 = fadd %50, %8
                    32    %57 = iadd %51, %11 (0x1)
                                // succs: b19
                }
                block b19:  // preds: b18, succs: b16
            }
            block b20:  // preds: b17, succs: b21
        }
        block b21:  // preds: b14 b20
        16x2  %58 = phi b14: %42, b20: %50
                    // succs: b22
    }
    block b22:  // preds: b12 b21
    16x2  %59 = phi b12: %37 (0.000000, 0.000000), b21: %58
    16x2  %60 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32    %61 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %62 = vec4 %59.x, %59.y, %60 (0x0, 0x3c00).x, %60 (0x0, 0x3c00).y
    32x4  %63 = f2f32 %62
                @store_deref (%61, %63) (wrmask=xyzw, access=none)
                // succs: b23
    block b23:
}
";
const REMAT_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_four (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec3[4] u_arr (1, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = deref_var &ui_four (uniform mediump int)
    32     %3 = @load_deref (%2) (access=none)
    1      %4 = ilt %0 (0x0), %3
                // succs: b1 b19
    if %4 {
        block b1:   // preds: b0
        32     %5 = deref_var &u_arr (uniform mediump f16vec3[4])
        32     %6 = deref_array &(*%5)[0] (uniform mediump f16vec3)  // &u_arr[0]
        16x3   %7 = @load_deref (%6) (access=none)
        1      %8 = ilt %1 (0x1), %3
                    // succs: b2 b17
        if %8 {
            block b2:   // preds: b1
            32     %9 = deref_array &(*%5)[1] (uniform mediump f16vec3)  // &u_arr[1]
            16x3  %10 = @load_deref (%9) (access=none)
            16x3  %11 = fadd %7, %10
            32    %12 = load_const (0x00000002)
            1     %13 = ilt %12 (0x2), %3
                        // succs: b3 b15
            if %13 {
                block b3:   // preds: b2
                32    %14 = deref_array &(*%5)[2] (uniform mediump f16vec3)  // &u_arr[2]
                16x3  %15 = @load_deref (%14) (access=none)
                16x3  %16 = fadd %11, %15
                32    %17 = load_const (0x00000003)
                1     %18 = ilt %17 (0x3), %3
                            // succs: b4 b13
                if %18 {
                    block b4:   // preds: b3
                    32    %19 = deref_array &(*%5)[3] (uniform mediump f16vec3)  // &u_arr[3]
                    16x3  %20 = @load_deref (%19) (access=none)
                    16x3  %21 = fadd %16, %20
                    32    %22 = load_const (0x00000004)
                    1     %23 = ilt %22 (0x4), %3
                                // succs: b5 b11
                    if %23 {
                        block b5:  // preds: b4, succs: b6
                        loop {
                            block b6:   // preds: b5 b9
                            32    %24 = phi b5: %22 (0x4), b9: %25
                            32    %25 = iadd %24, %1 (0x1)
                            1     %26 = ige %25, %3
                                        // succs: b7 b8
                            if %26 {
                                block b7:// preds: b6
                                break
                                // succs: b10
                            } else {
                                block b8:  // preds: b6, succs: b9
                            }
                            block b9:  // preds: b8, succs: b6
                        }
                        block b10:  // preds: b7
                        16    %27 = load_const (0x7e00 = nan)
                        16    %28 = load_const (0x7e00 = nan)
                        16    %29 = load_const (0x7e00 = nan)
                                    // succs: b12
                    } else {
                        block b11:  // preds: b4
                        16    %30 = mov %21.x
                        16    %31 = mov %21.y
                        16    %32 = mov %21.z
                                    // succs: b12
                    }
                    block b12:  // preds: b10 b11
                    16    %33 = phi b10: %27 (nan), b11: %30
                    16    %34 = phi b10: %28 (nan), b11: %31
                    16    %35 = phi b10: %29 (nan), b11: %32
                                // succs: b14
                } else {
                    block b13:  // preds: b3
                    16    %36 = mov %16.x
                    16    %37 = mov %16.y
                    16    %38 = mov %16.z
                                // succs: b14
                }
                block b14:  // preds: b12 b13
                16    %39 = phi b12: %33, b13: %36
                16    %40 = phi b12: %34, b13: %37
                16    %41 = phi b12: %35, b13: %38
                            // succs: b16
            } else {
                block b15:  // preds: b2
                16    %42 = mov %11.x
                16    %43 = mov %11.y
                16    %44 = mov %11.z
                            // succs: b16
            }
            block b16:  // preds: b14 b15
            16    %45 = phi b14: %39, b15: %42
            16    %46 = phi b14: %40, b15: %43
            16    %47 = phi b14: %41, b15: %44
                        // succs: b18
        } else {
            block b17:  // preds: b1
            16    %48 = mov %7.x
            16    %49 = mov %7.y
            16    %50 = mov %7.z
                        // succs: b18
        }
        block b18:  // preds: b16 b17
        16    %51 = phi b16: %45, b17: %48
        16    %52 = phi b16: %46, b17: %49
        16    %53 = phi b16: %47, b17: %50
                    // succs: b20
    } else {
        block b19:  // preds: b0
        16    %54 = load_const (0x0000 = 0.000000)
        16    %55 = load_const (0x0000 = 0.000000)
        16    %56 = load_const (0x0000 = 0.000000)
                    // succs: b20
    }
    block b20:  // preds: b18 b19
    16    %57 = phi b18: %51, b19: %54 (0.000000)
    16    %58 = phi b18: %52, b19: %55 (0.000000)
    16    %59 = phi b18: %53, b19: %56 (0.000000)
    16    %60 = load_const (0x3c00 = 1.000000)
    16x4  %61 = vec4 %57, %58, %59, %60 (0x3c00)
    32x4  %62 = f2f32 %61
                @store_output (%62, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b21
    block b21:
}
";
const REMAT_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_four (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump f16vec3[4] u_arr (1, 0, 0)
impl main {
    block b0:   // preds:
    1      %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000001)
    32     %5 = deref_var &ui_four (uniform mediump int)
    32     %6 = @load_deref (%5) (access=none)
    1      %7 = ilt %3 (0x0), %6
                // succs: b1 b14
    if %7 {
        block b1:   // preds: b0
        32     %8 = deref_var &u_arr (uniform mediump f16vec3[4])
        32     %9 = deref_array &(*%8)[0] (uniform mediump f16vec3)  // &u_arr[0]
        16x3  %10 = @load_deref (%9) (access=none)
        1     %11 = ilt %4 (0x1), %6
                    // succs: b2 b12
        if %11 {
            block b2:   // preds: b1
            32    %12 = deref_var &u_arr (uniform mediump f16vec3[4])
            32    %13 = deref_array &(*%12)[1] (uniform mediump f16vec3)  // &u_arr[1]
            16x3  %14 = @load_deref (%13) (access=none)
            16x3  %15 = fadd %10, %14
            32    %16 = load_const (0x00000002)
            1     %17 = ilt %16 (0x2), %6
                        // succs: b3 b10
            if %17 {
                block b3:   // preds: b2
                32    %18 = deref_var &u_arr (uniform mediump f16vec3[4])
                32    %19 = deref_array &(*%18)[2] (uniform mediump f16vec3)  // &u_arr[2]
                16x3  %20 = @load_deref (%19) (access=none)
                16x3  %21 = fadd %15, %20
                32    %22 = load_const (0x00000003)
                1     %23 = ilt %22 (0x3), %6
                            // succs: b4 b8
                if %23 {
                    block b4:   // preds: b3
                    32    %24 = deref_var &u_arr (uniform mediump f16vec3[4])
                    32    %25 = deref_array &(*%24)[3] (uniform mediump f16vec3)  // &u_arr[3]
                    16x3  %26 = @load_deref (%25) (access=none)
                    16x3  %27 = fadd %21, %26
                    32    %28 = load_const (0x00000004)
                    1     %29 = ilt %28 (0x4), %6
                                // succs: b5 b6
                    if %29 {
                        block b5:   // preds: b4
                        16    %30 = load_const (0x7e00 = nan)
                        16    %31 = load_const (0x7e00 = nan)
                        16    %32 = load_const (0x7e00 = nan)
                                    // succs: b7
                    } else {
                        block b6:   // preds: b4
                        16    %33 = mov %27.x
                        16    %34 = mov %27.y
                        16    %35 = mov %27.z
                                    // succs: b7
                    }
                    block b7:   // preds: b5 b6
                    16    %36 = phi b5: %30 (nan), b6: %33
                    16    %37 = phi b5: %31 (nan), b6: %34
                    16    %38 = phi b5: %32 (nan), b6: %35
                                // succs: b9
                } else {
                    block b8:   // preds: b3
                    16    %39 = mov %21.x
                    16    %40 = mov %21.y
                    16    %41 = mov %21.z
                                // succs: b9
                }
                block b9:   // preds: b7 b8
                16    %42 = phi b7: %36, b8: %39
                16    %43 = phi b7: %37, b8: %40
                16    %44 = phi b7: %38, b8: %41
                            // succs: b11
            } else {
                block b10:  // preds: b2
                16    %45 = mov %15.x
                16    %46 = mov %15.y
                16    %47 = mov %15.z
                            // succs: b11
            }
            block b11:  // preds: b9 b10
            16    %48 = phi b9: %42, b10: %45
            16    %49 = phi b9: %43, b10: %46
            16    %50 = phi b9: %44, b10: %47
                        // succs: b13
        } else {
            block b12:  // preds: b1
            16    %51 = mov %10.x
            16    %52 = mov %10.y
            16    %53 = mov %10.z
                        // succs: b13
        }
        block b13:  // preds: b11 b12
        16    %54 = phi b11: %48, b12: %51
        16    %55 = phi b11: %49, b12: %52
        16    %56 = phi b11: %50, b12: %53
                    // succs: b15
    } else {
        block b14:  // preds: b0
        16    %57 = load_const (0x0000 = 0.000000)
        16    %58 = load_const (0x0000 = 0.000000)
        16    %59 = load_const (0x0000 = 0.000000)
                    // succs: b15
    }
    block b15:  // preds: b13 b14
    16    %60 = phi b13: %54, b14: %57 (0.000000)
    16    %61 = phi b13: %55, b14: %58 (0.000000)
    16    %62 = phi b13: %56, b14: %59 (0.000000)
    16    %63 = load_const (0x3c00 = 1.000000)
    16x4  %64 = vec4 %60, %61, %62, %63 (0x3c00)
    32x4  %65 = f2f32 %64
                @store_output (%65, %3 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b16
    block b16:
}
";
