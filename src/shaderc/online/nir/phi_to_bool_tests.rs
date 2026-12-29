// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `nir_opt_phi_to_bool` on Mesa 26.2.1's NIR before and after it in a
//! pair's `NIR_DEBUG=print_fs` stream (drm_shim_ref.sh run), its first
//! run that changes the shader.

use super::opt_phi_to_bool::opt_phi_to_bool;
use super::parse::check;
use super::Stage;

/// `float m = 1.0; if (..) m = c.r > 0.5 ? 1.0 : 0.0;`: a phi of a `b2f32`
/// and 1.0 is one of `fneu` with 0, read through a `b2f32`.
/// snir_phb/mask_h (fragment).
#[test]
fn a_phi_of_zero_and_one_as_floats_is_one_of_booleans() {
    check(Stage::Fragment, MASK_BEFORE, Some(MASK_AFTER), &mut opt_phi_to_bool);
}

/// `int hit = 0; for (..) if (..) { hit = 1; break; }`: the phi after the
/// loop, whose sources come from blocks that end in a `break`: each `ine`
/// goes before the jump. The loop's counter, 0 from before the loop and an
/// `iadd` from its end, stays. snir_phb/flag_h (fragment).
#[test]
fn a_flag_set_before_a_break_is_a_boolean() {
    check(Stage::Fragment, FLAG_BEFORE, Some(FLAG_AFTER), &mut opt_phi_to_bool);
}

const MASK_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float e (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D t (1, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32     %1 = load_const (0x3f000000 = 0.500000)
    32     %2 = load_const (0x00000000)
    32     %3 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %4 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    1      %6 = flt %3, %5.x // preserve:inf
                // succs: b1 b2
    if %6 {
        block b1:   // preds: b0
        32x2   %7 = vec2 %5.x, %5.y
        16x4   %8 = (float16)tex %7 (coord), 0 (texture), 0 (sampler), 2D
        32     %9 = f2f32 %8.x
        32    %10 = f2f32 %8.w
        1     %11 = flt %10, %1 (0.500000) // preserve:inf
                    @demote_if (%11)
        1     %12 = flt %1 (0.500000), %9 // preserve:inf
        32    %13 = b2f32 %12 // preserve:sz
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %14 = phi b1: %13, b2: %0 (1.000000)
    32    %15 = fmul %5.x, %14
    32    %16 = fmul %5.y, %14
    32    %17 = fmul %5.z, %14
    32    %18 = fmul %5.w, %14
    32x4  %19 = vec4 %15, %16, %17, %18
    32    %20 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%20, %19) (wrmask=xyzw, access=none)
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%21, %19) (wrmask=xyzw, access=none)
    32    %22 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%22, %19) (wrmask=xyzw, access=none)
    32    %23 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%23, %19) (wrmask=xyzw, access=none)
    32    %24 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%24, %19) (wrmask=xyzw, access=none)
    32    %25 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%25, %19) (wrmask=xyzw, access=none)
    32    %26 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%26, %19) (wrmask=xyzw, access=none)
    32    %27 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%27, %19) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";
const MASK_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32     %1 = load_const (0x3f000000 = 0.500000)
    32     %2 = load_const (0x00000000)
    32     %3 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %4 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    1      %6 = flt %3, %5.x // preserve:inf
                // succs: b1 b2
    if %6 {
        block b1:   // preds: b0
        32x2   %7 = vec2 %5.x, %5.y
        16x4   %8 = (float16)tex %7 (coord), 0 (texture), 0 (sampler), 2D
        32     %9 = f2f32 %8.x
        32    %10 = f2f32 %8.w
        1     %11 = flt %10, %1 (0.500000) // preserve:inf
                    @demote_if (%11)
        1     %12 = flt %1 (0.500000), %9 // preserve:inf
        32    %13 = b2f32 %12 // preserve:sz
        32    %14 = load_const (0x00000000 = 0.000000)
        1     %15 = fneu %13, %14 (0.000000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %16 = load_const (0x00000000 = 0.000000)
        1     %17 = fneu %0 (1.000000), %16 (0.000000)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    1     %18 = phi b1: %15, b2: %17
    32    %19 = b2f32 %18
    32    %20 = fmul %5.x, %19
    32    %21 = fmul %5.y, %19
    32    %22 = fmul %5.z, %19
    32    %23 = fmul %5.w, %19
    32x4  %24 = vec4 %20, %21, %22, %23
    32    %25 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%25, %24) (wrmask=xyzw, access=none)
    32    %26 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%26, %24) (wrmask=xyzw, access=none)
    32    %27 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%27, %24) (wrmask=xyzw, access=none)
    32    %28 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%28, %24) (wrmask=xyzw, access=none)
    32    %29 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%29, %24) (wrmask=xyzw, access=none)
    32    %30 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%30, %24) (wrmask=xyzw, access=none)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%31, %24) (wrmask=xyzw, access=none)
    32    %32 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%32, %24) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
";
const FLAG_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float e (0, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x3f666666 = 0.900000)
    32     %3 = load_const (0x00000001)
    32     %4 = load_const (0x00000002)
    32     %5 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = mov %6.x
                // succs: b1
    loop {
        block b1:   // preds: b0 b7
        32     %8 = phi b0: %7, b7: %12
        32     %9 = phi b0: %0 (0x0), b7: %15
        32    %10 = fmul %8, %2 (0.900000)
        32    %11 = fsin %8
        32    %12 = fadd %10, %11
        32    %13 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
        1     %14 = flt %12, %13 // preserve:inf
                    // succs: b2 b3
        if %14 {
            block b2:// preds: b1
            break
            // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %15 = iadd %9, %3 (0x1)
        1     %16 = ige %15, %1 (0x28)
                    // succs: b5 b6
        if %16 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:  // preds: b6, succs: b1
    }
    block b8:   // preds: b2 b5
    32    %17 = phi b2: %3 (0x1), b5: %0 (0x0)
    1     %18 = ieq %17, %3 (0x1)
    32    %19 = iadd %17, %4 (0x2)
    32    %20 = i2f32 %19
    32    %21 = fmul %6.x, %20
    32    %22 = fmul %6.y, %20
    32    %23 = fmul %6.z, %20
    32    %24 = fmul %6.w, %20
    32    %25 = bcsel %18, %12, %21
    32    %26 = bcsel %18, %12, %22
    32    %27 = bcsel %18, %12, %23
    32    %28 = bcsel %18, %12, %24
    32x4  %29 = vec4 %25, %26, %27, %28
    32    %30 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%30, %29) (wrmask=xyzw, access=none)
    32    %31 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%31, %29) (wrmask=xyzw, access=none)
    32    %32 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%32, %29) (wrmask=xyzw, access=none)
    32    %33 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%33, %29) (wrmask=xyzw, access=none)
    32    %34 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%34, %29) (wrmask=xyzw, access=none)
    32    %35 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%35, %29) (wrmask=xyzw, access=none)
    32    %36 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%36, %29) (wrmask=xyzw, access=none)
    32    %37 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%37, %29) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
const FLAG_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000028 = 40)
    32     %2 = load_const (0x3f666666 = 0.900000)
    32     %3 = load_const (0x00000001)
    32     %4 = load_const (0x00000002)
    32     %5 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = mov %6.x
                // succs: b1
    loop {
        block b1:   // preds: b0 b7
        32     %8 = phi b0: %7, b7: %12
        32     %9 = phi b0: %0 (0x0), b7: %17
        32    %10 = fmul %8, %2 (0.900000)
        32    %11 = fsin %8
        32    %12 = fadd %10, %11
        32    %13 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
        1     %14 = flt %12, %13 // preserve:inf
                    // succs: b2 b3
        if %14 {
            block b2:   // preds: b1
            32    %15 = load_const (0x00000000)
            1     %16 = ine %3 (0x1), %15 (0x0)
                        break
                        // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %17 = iadd %9, %3 (0x1)
        1     %18 = ige %17, %1 (0x28)
                    // succs: b5 b6
        if %18 {
            block b5:   // preds: b4
            32    %19 = load_const (0x00000000)
            1     %20 = ine %0 (0x0), %19 (0x0)
                        break
                        // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:  // preds: b6, succs: b1
    }
    block b8:   // preds: b2 b5
    1     %21 = phi b2: %16, b5: %20
    32    %22 = b2i32 %21
    1     %23 = ieq %22, %3 (0x1)
    32    %24 = iadd %22, %4 (0x2)
    32    %25 = i2f32 %24
    32    %26 = fmul %6.x, %25
    32    %27 = fmul %6.y, %25
    32    %28 = fmul %6.z, %25
    32    %29 = fmul %6.w, %25
    32    %30 = bcsel %23, %12, %26
    32    %31 = bcsel %23, %12, %27
    32    %32 = bcsel %23, %12, %28
    32    %33 = bcsel %23, %12, %29
    32x4  %34 = vec4 %30, %31, %32, %33
    32    %35 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%35, %34) (wrmask=xyzw, access=none)
    32    %36 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%36, %34) (wrmask=xyzw, access=none)
    32    %37 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%37, %34) (wrmask=xyzw, access=none)
    32    %38 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%38, %34) (wrmask=xyzw, access=none)
    32    %39 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%39, %34) (wrmask=xyzw, access=none)
    32    %40 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%40, %34) (wrmask=xyzw, access=none)
    32    %41 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%41, %34) (wrmask=xyzw, access=none)
    32    %42 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%42, %34) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
";
