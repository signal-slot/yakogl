// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pan_nir_lower_bool_to_bitsize` (lower_bool_to_bitsize.rs).

extern crate std;
use super::super::{parse, Stage};
use super::lower_bool_to_bitsize::lower_bool_to_bitsize;

/// A 1-bit loop header phi: its source from before the loop, a
/// constant already made 32-bit, gives the size; the back-edge
/// source, still 1-bit, becomes an `i2i32` of it at the end of the
/// loop body (`lower_phi_instr`, pan_nir_lower_bool_to_bitsize.c:
/// 233-267), which then reads the 32-bit `ieq_pan`. Traced by hand
/// through Mesa 26.2.1's source.
#[test]
fn a_boolean_loop_phi_takes_its_first_sized_source() {
    const BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    1     %1 = load_const (false)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        1     %2 = phi b0: %1 (false), b4: %3
                   // succs: b2 b3
        if %2 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        1     %3 = ieq %0 (0x0), %0 (0x0)
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
    const AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000000)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %2 = phi b0: %1 (0x0), b4: %4
                   // succs: b2 b3
        if %2 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %3 = ieq_pan %0 (0x0), %0 (0x0)
        32    %4 = i2i32 %3
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
    parse::check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_bool_to_bitsize);
}

/// A 32-bit `bcsel` of a 16-bit comparison takes an `i2i32` of it
/// (`resize_bool_alu_source`). deqp_arith_op_selection_select_fs_highp
/// (fragment), its pan_nir_lower_bool_to_bitsize.
#[test]
fn a_bcsel_condition_takes_the_size_of_its_value() {
    const BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xy, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x2   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x4   %4 = @load_var_buf_pan (%3 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %5 = f2f16 %4.z
    16     %6 = load_const (0x0000 = 0.000000)
    1      %7 = flt %6 (0.000000), %5 // preserve:inf
    32     %8 = bcsel %7, %2.x, %2.y
    16     %9 = f2f16 %8
    16    %10 = load_const (0x3c00 = 1.000000)
    16x2  %11 = vec2 %9, %6 (0x0)
    16    %12 = load_const (0x3800 = 0.500000)
    16x2  %13 = ffma %11, %12 (0.500000).xx, %12 (0.500000).xx
    32    %14 = @load_cumulative_coverage_pan
    32    %15 = @atest_pan (%14, %10 (1.000000))
    16x4  %16 = vec4 %13.x, %13.y, %12 (0x3800), %10 (0x3c00)
    64    %17 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%15, %17, %16) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const AFTER: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xy, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x2   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x4   %4 = @load_var_buf_pan (%3 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %5 = f2f16 %4.z
    16     %6 = load_const (0x0000 = 0.000000)
    16     %7 = flt_pan %6 (0.000000), %5 // preserve:inf
    32     %8 = i2i32 %7
    32     %9 = bcsel_pan %8, %2.x, %2.y
    16    %10 = f2f16 %9
    16    %11 = load_const (0x3c00 = 1.000000)
    16x2  %12 = vec2 %10, %6 (0x0)
    16    %13 = load_const (0x3800 = 0.500000)
    16x2  %14 = ffma %12, %13 (0.500000).xx, %13 (0.500000).xx
    32    %15 = @load_cumulative_coverage_pan
    32    %16 = @atest_pan (%15, %11 (1.000000))
    16x4  %17 = vec4 %14.x, %14.y, %13 (0x3800), %11 (0x3c00)
    64    %18 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%16, %18, %17) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    parse::check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_bool_to_bitsize);
}
