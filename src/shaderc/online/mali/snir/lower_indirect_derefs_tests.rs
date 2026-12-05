// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `nir_lower_indirect_derefs_to_if_else_trees` (lower_indirect_derefs.rs)
//! on Mesa 26.2.1's prints of the vertex shader of
//! deqp_posvaryres_mat2_dyn (tools/mali/testdata), drawn on the drm-shim
//! with `NIR_DEBUG=print_vs`: the call of bifrost_nir.c:981 (locals of up
//! to 8 elements) in the varying variant's `bifrost_postprocess_nir`.
//!
//! ```glsl
//! attribute highp vec4 a_position;
//! attribute highp vec4 a_coords;
//! varying mediump vec4 v_color;
//! uniform mediump int ui_zero, ui_one;
//!
//! void main()
//! {
//!     gl_Position = a_position;
//!     mediump vec4 coords = a_coords;
//!     mediump mat2 tmp;
//!     tmp[ui_zero]  = vec2(coords);
//!     tmp[ui_one]   = vec2(coords.yzwx) * 0.5;
//!     mediump vec2 res = vec2(0.0);
//!     res += tmp[ui_zero];
//!     res += tmp[ui_one];
//!     v_color = vec4(res, 0.0, 1.0);
//! }
//! ```
//!
//! `tmp[ui_zero]` and `tmp[ui_one]` are stored and loaded through an index
//! known only at run time: each access becomes an `if` on `ilt` of the
//! index against 1, with the access of element 0 and of element 1 in its
//! arms, and a phi after the `if` of a load.

use super::lower_indirect_derefs::lower_indirect_derefs_to_if_else_trees;
use super::parse::check;
use super::{mode, Stage};

#[test]
fn the_run_time_indices_of_a_local_become_if_trees() {
    check(Stage::Vertex, BEFORE, Some(AFTER), &mut |sh| {
        lower_indirect_derefs_to_if_else_trees(sh, mode::FUNCTION_TEMP, 8)
    });
}

#[test]
fn the_inputs_and_outputs_call_leaves_the_local() {
    check(Stage::Vertex, BEFORE, None, &mut |sh| {
        lower_indirect_derefs_to_if_else_trees(sh, mode::SHADER_IN | mode::SHADER_OUT, u32::MAX)
    });
}

const BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_zero (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_one (1, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#0
    block b0:   // preds:
    32     %0 = deref_var &a_position (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %3 = deref_var &a_coords (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_coords
    16     %6 = f2fmp %5.x
    16     %7 = f2fmp %5.y
    16     %8 = f2fmp %5.z
    32     %9 = deref_var &tmp (function_temp mediump f16mat2)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = @load_ubo (%10 (0x0), %10 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %12 = deref_array &(*%9)[%11] (function_temp mediump f16vec2)  // &tmp[%11]
    16x2  %13 = vec2 %6, %7
                @store_deref (%12, %13) (wrmask=xy, access=none)
    32    %14 = load_const (0x00000004)
    32    %15 = @load_ubo (%10 (0x0), %14 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32    %16 = deref_array &(*%9)[%15] (function_temp mediump f16vec2)  // &tmp[%15]
    16    %17 = load_const (0x3800 = 0.500000)
    16    %18 = fmul %7, %17 (0.500000)
    16    %19 = fmul %8, %17 (0.500000)
    16x2  %20 = vec2 %18, %19
                @store_deref (%16, %20) (wrmask=xy, access=none)
    16x2  %21 = @load_deref (%12) (access=none)
    16x2  %22 = fadd %21, %20
    32    %23 = f2f32 %22.x
    32    %24 = f2f32 %22.y
    32    %25 = deref_var &gl_Position (shader_out highp vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32x3  %27 = @load_viewport_scale
    32x3  %28 = @load_viewport_offset
    32    %29 = mov %2.w
    32    %30 = frcp %29
    32    %31 = load_const (0x47000000 = 32768.000000)
    32    %32 = load_const (0xc7000000 = -32768.000000)
    32    %33 = fmax %30, %32 (-32768.000000)
    32    %34 = fmin %33, %31 (32768.000000)
    32x3  %35 = mov %2.xyz
    32x3  %36 = fmul %35, %34.xxx
    32x3  %37 = fmul %36, %27
    32x3  %38 = fadd %37, %28
    32    %39 = mov %38.z
    32    %40 = mov %38.y
    32    %41 = mov %38.x
    32x4  %42 = vec4 %41, %40, %39, %34
    32    %43 = mov %42.w
    32    %44 = frcp %43
    32    %45 = @load_noperspective_varyings_pan
    32    %46 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%46, %42) (wrmask=xyzw, access=none)
    32    %47 = deref_var &v_color (shader_out mediump vec4)
    32    %48 = load_const (0x00000000 = 0.000000)
    32    %49 = load_const (0x3f800000 = 1.000000)
    32x4  %50 = vec4 %23, %24, %10 (0x0), %49 (0x3f800000)
    32    %51 = load_const (0x00000001)
    32    %52 = iand %45, %51 (0x1)
    32    %53 = load_const (0x00000000)
    1     %54 = ine %52, %53 (0x0)
    32x4  %55 = fmul %50, %44.xxxx
    32x4  %56 = bcsel %54.xxxx, %55, %50
    32    %57 = deref_var &vs_out_tmp#0 (function_temp vec4)
                @store_deref (%57, %56) (wrmask=xyzw, access=none)
    32    %58 = @load_shader_output_pan
    32    %59 = load_const (0x00000001)
    32    %60 = iand %58, %59 (0x1)
    32    %61 = load_const (0x00000000)
    1     %62 = ine %60, %61 (0x0)
                // succs: b1 b2
    if %62 {
        block b1:   // preds: b0
        32    %63 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %64 = @load_deref (%63) (access=none)
        32    %65 = @load_idvs_output_buf_index_pan
        32    %66 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %67 = @lea_buf_pan (%66 (0x3d000000), %65)
        64    %68 = pack_64_2x32 %67
        64    %69 = load_const (0x0000000000000000)
        64    %70 = iadd %68, %69 (0x0)
                    @store_global (%64, %70) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %71 = load_const (0x00000004)
    32    %72 = iand %58, %71 (0x4)
    32    %73 = load_const (0x00000000)
    1     %74 = ine %72, %73 (0x0)
                // succs: b4 b5
    if %74 {
        block b4:   // preds: b3
        32    %75 = deref_var &vs_out_tmp#0 (function_temp vec4)
        32x4  %76 = @load_deref (%75) (access=none)
        32    %77 = @load_idvs_output_buf_index_pan
        32    %78 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %79 = @lea_buf_pan (%78 (0x3d000000), %77)
        64    %80 = pack_64_2x32 %79
        64    %81 = load_const (0x0000000000000000)
        64    %82 = iadd %80, %81 (0x0)
                    @store_global (%76, %82) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";

const AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none mediump int ui_zero (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump int ui_one (1, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump f16mat2 tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#0
    block b0:    // preds:
    32      %0 = deref_var &a_position (shader_in highp vec4)
    32      %1 = load_const (0x00000000)
    32x4    %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32      %3 = deref_var &a_coords (shader_in highp vec4)
    32      %4 = load_const (0x00000000)
    32x4    %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_coords
    16      %6 = f2fmp %5.x
    16      %7 = f2fmp %5.y
    16      %8 = f2fmp %5.z
    32      %9 = deref_var &tmp (function_temp mediump f16mat2)
    32     %10 = load_const (0x00000000 = 0.000000)
    32     %11 = @load_ubo (%10 (0x0), %10 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %12 = deref_array &(*%9)[%11] (function_temp mediump f16vec2)  // &tmp[%11]
    16x2   %13 = vec2 %6, %7
    32     %14 = load_const (0x00000001)
    1      %15 = ilt %11, %14 (0x1)
                 // succs: b1 b2
    if %15 {
        block b1:    // preds: b0
        32     %16 = load_const (0x00000000 = 0.000000)
        32     %17 = deref_array &(*%9)[0] (function_temp mediump f16vec2)  // &tmp[0]
                     @store_deref (%17, %13) (wrmask=xy, access=none)
                     // succs: b3
    } else {
        block b2:    // preds: b0
        32     %18 = load_const (0x00000001 = 0.000000)
        32     %19 = deref_array &(*%9)[1] (function_temp mediump f16vec2)  // &tmp[1]
                     @store_deref (%19, %13) (wrmask=xy, access=none)
                     // succs: b3
    }
    block b3:    // preds: b1 b2
    32     %20 = load_const (0x00000004)
    32     %21 = @load_ubo (%10 (0x0), %20 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32     %22 = deref_array &(*%9)[%21] (function_temp mediump f16vec2)  // &tmp[%21]
    16     %23 = load_const (0x3800 = 0.500000)
    16     %24 = fmul %7, %23 (0.500000)
    16     %25 = fmul %8, %23 (0.500000)
    16x2   %26 = vec2 %24, %25
    32     %27 = load_const (0x00000001)
    1      %28 = ilt %21, %27 (0x1)
                 // succs: b4 b5
    if %28 {
        block b4:    // preds: b3
        32     %29 = load_const (0x00000000 = 0.000000)
        32     %30 = deref_array &(*%9)[0] (function_temp mediump f16vec2)  // &tmp[0]
                     @store_deref (%30, %26) (wrmask=xy, access=none)
                     // succs: b6
    } else {
        block b5:    // preds: b3
        32     %31 = load_const (0x00000001 = 0.000000)
        32     %32 = deref_array &(*%9)[1] (function_temp mediump f16vec2)  // &tmp[1]
                     @store_deref (%32, %26) (wrmask=xy, access=none)
                     // succs: b6
    }
    block b6:    // preds: b4 b5
    32     %33 = load_const (0x00000001)
    1      %34 = ilt %11, %33 (0x1)
                 // succs: b7 b8
    if %34 {
        block b7:    // preds: b6
        32     %35 = load_const (0x00000000 = 0.000000)
        32     %36 = deref_array &(*%9)[0] (function_temp mediump f16vec2)  // &tmp[0]
        16x2   %37 = @load_deref (%36) (access=none)
                     // succs: b9
    } else {
        block b8:    // preds: b6
        32     %38 = load_const (0x00000001 = 0.000000)
        32     %39 = deref_array &(*%9)[1] (function_temp mediump f16vec2)  // &tmp[1]
        16x2   %40 = @load_deref (%39) (access=none)
                     // succs: b9
    }
    block b9:    // preds: b7 b8
    16x2   %41 = phi b7: %37, b8: %40
    16x2   %42 = fadd %41, %26
    32     %43 = f2f32 %42.x
    32     %44 = f2f32 %42.y
    32     %45 = deref_var &gl_Position (shader_out highp vec4)
    32     %46 = load_const (0x00000000 = 0.000000)
    32x3   %47 = @load_viewport_scale
    32x3   %48 = @load_viewport_offset
    32     %49 = mov %2.w
    32     %50 = frcp %49
    32     %51 = load_const (0x47000000 = 32768.000000)
    32     %52 = load_const (0xc7000000 = -32768.000000)
    32     %53 = fmax %50, %52 (-32768.000000)
    32     %54 = fmin %53, %51 (32768.000000)
    32x3   %55 = mov %2.xyz
    32x3   %56 = fmul %55, %54.xxx
    32x3   %57 = fmul %56, %47
    32x3   %58 = fadd %57, %48
    32     %59 = mov %58.z
    32     %60 = mov %58.y
    32     %61 = mov %58.x
    32x4   %62 = vec4 %61, %60, %59, %54
    32     %63 = mov %62.w
    32     %64 = frcp %63
    32     %65 = @load_noperspective_varyings_pan
    32     %66 = deref_var &vs_out_tmp (function_temp vec4)
                 @store_deref (%66, %62) (wrmask=xyzw, access=none)
    32     %67 = deref_var &v_color (shader_out mediump vec4)
    32     %68 = load_const (0x00000000 = 0.000000)
    32     %69 = load_const (0x3f800000 = 1.000000)
    32x4   %70 = vec4 %43, %44, %10 (0x0), %69 (0x3f800000)
    32     %71 = load_const (0x00000001)
    32     %72 = iand %65, %71 (0x1)
    32     %73 = load_const (0x00000000)
    1      %74 = ine %72, %73 (0x0)
    32x4   %75 = fmul %70, %64.xxxx
    32x4   %76 = bcsel %74.xxxx, %75, %70
    32     %77 = deref_var &vs_out_tmp#0 (function_temp vec4)
                 @store_deref (%77, %76) (wrmask=xyzw, access=none)
    32     %78 = @load_shader_output_pan
    32     %79 = load_const (0x00000001)
    32     %80 = iand %78, %79 (0x1)
    32     %81 = load_const (0x00000000)
    1      %82 = ine %80, %81 (0x0)
                 // succs: b10 b11
    if %82 {
        block b10:   // preds: b9
        32     %83 = deref_var &vs_out_tmp (function_temp vec4)
        32x4   %84 = @load_deref (%83) (access=none)
        32     %85 = @load_idvs_output_buf_index_pan
        32     %86 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %87 = @lea_buf_pan (%86 (0x3d000000), %85)
        64     %88 = pack_64_2x32 %87
        64     %89 = load_const (0x0000000000000000)
        64     %90 = iadd %88, %89 (0x0)
                     @store_global (%84, %90) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                     // succs: b12
    } else {
        block b11:  // preds: b9, succs: b12
    }
    block b12:   // preds: b10 b11
    32     %91 = load_const (0x00000004)
    32     %92 = iand %78, %91 (0x4)
    32     %93 = load_const (0x00000000)
    1      %94 = ine %92, %93 (0x0)
                 // succs: b13 b14
    if %94 {
        block b13:   // preds: b12
        32     %95 = deref_var &vs_out_tmp#0 (function_temp vec4)
        32x4   %96 = @load_deref (%95) (access=none)
        32     %97 = @load_idvs_output_buf_index_pan
        32     %98 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %99 = @lea_buf_pan (%98 (0x3d000000), %97)
        64    %100 = pack_64_2x32 %99
        64    %101 = load_const (0x0000000000000000)
        64    %102 = iadd %100, %101 (0x0)
                     @store_global (%96, %102) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                     // succs: b15
    } else {
        block b14:  // preds: b12, succs: b15
    }
    block b15:  // preds: b13 b14, succs: b16
    block b16:
}
";
