// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes of the link's and the driver's loops on shaders with loops
//! (step S7x): each case is Mesa 26.2.1's NIR before and after the pass in
//! a pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run).

use super::opt_dce;
use super::parse::check;
use super::Stage;

/// A compare nothing reads goes from a loop body; the counter's `iadd`,
/// read only by the header phi through the back edge, stays because the
/// walk repeats until the header phis mark nothing new.
/// deqp_loops2_fs_disc_always (fragment), the 2nd nir_opt_dce.
#[test]
fn a_dead_compare_in_a_loop_goes() {
    check(Stage::Fragment, DCE_LOOP_BEFORE, Some(DCE_LOOP_AFTER), &mut opt_dce::opt_dce);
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
