// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation's control flow (from_ir/cf.rs) against Mesa's own NIR,
//! and the shapes it refuses by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, as in from_ir_tests.rs, with the other stage
//! from_ir_tests.rs's `hand_partner`. The texts are compared after
//! from_ir_tests.rs's normalisation.

extern crate std;
use std::format;
use std::string::String;

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::SHC_STAGE_FRAGMENT;

const CASES: &[Case] = &[
    /* an if and an else: an assignment in each branch, the else's through a swizzle; the read after the if in the block that follows */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u; varying vec4 v; void main(){ vec4 c = v; if (v.x > u) { c = v * 2.0; } else { c.y = 3.0; } gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40400000 = 3.000000)
                @store_deref (%2, %3 (3.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &c (function_temp highp vec4)
    32     %5 = deref_var &v (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &u (uniform highp float)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.x
    1     %12 = flt %8, %11 // preserve:inf
                // succs: b1 b2
    if %12 {
        block b1:   // preds: b0
        32    %13 = deref_var &c (function_temp highp vec4)
        32    %14 = deref_var &v (shader_in highp vec4)
        32x4  %15 = @load_deref (%14) (access=none)
        32    %16 = deref_var &const_temp (function_temp float)
        32    %17 = @load_deref (%16) (access=none)
        32x4  %18 = fmul %15, %17.xxxx
                    @store_deref (%13, %18) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %19 = deref_var &c (function_temp highp vec4)
        32    %20 = deref_var &const_temp#0 (function_temp float)
        32    %21 = @load_deref (%20) (access=none)
        32x4  %22 = mov %21.xxxx
        32    %23 = mov %22.y
        32x4  %24 = mov %23.xxxx
                    @store_deref (%19, %24) (wrmask=y, access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %25 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %26 = deref_var &c (function_temp highp vec4)
    32x4  %27 = @load_deref (%26) (access=none)
                @store_deref (%25, %27) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* opt_flatten_nested_if_blocks (`if (a) { if (b) .. }` is `if (a && b)`), do_if_simplification (an empty then takes the else under `inot`), tree grafting into a condition read whole (`if (b)`) and not into a condition's expression (`t > u`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u; uniform bool ub; varying vec4 v; void main(){ vec4 c = v; if (v.x > u) { if (ub) { c.x = u; } } if (v.y < u) {} else { c.z = 1.0; } bool b = v.w > u; if (b) { c.w = 0.5; } float t = v.x * 2.0; if (t > u) { c.y = t; } gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float t
    decl_var  INTERP_MODE_NONE none bool b
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp bool assignment_tmp#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp#2
    decl_var  INTERP_MODE_NONE none float const_temp#3
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x3f000000 = 0.500000)
                @store_deref (%2, %3 (0.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#3 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &c (function_temp highp vec4)
    32     %7 = deref_var &v (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &u (uniform highp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &v (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = mov %12.x
    1     %14 = flt %10, %13 // preserve:inf
    32    %15 = deref_var &ub (uniform bool)
    1     %16 = @load_deref (%15) (access=none)
    1     %17 = iand %14, %16
                // succs: b1 b2
    if %17 {
        block b1:   // preds: b0
        32    %18 = deref_var &c (function_temp highp vec4)
        32    %19 = deref_var &u (uniform highp float)
        32    %20 = @load_deref (%19) (access=none)
        32x4  %21 = mov %20.xxxx
        32    %22 = mov %21.x
        32x4  %23 = mov %22.xxxx
                    @store_deref (%18, %23) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %24 = deref_var &v (shader_in highp vec4)
    32x4  %25 = @load_deref (%24) (access=none)
    32    %26 = mov %25.y
    32    %27 = deref_var &u (uniform highp float)
    32    %28 = @load_deref (%27) (access=none)
    1     %29 = flt %26, %28 // preserve:inf
    1     %30 = inot %29
                // succs: b4 b5
    if %30 {
        block b4:   // preds: b3
        32    %31 = deref_var &c (function_temp highp vec4)
        32    %32 = deref_var &const_temp (function_temp float)
        32    %33 = @load_deref (%32) (access=none)
        32x4  %34 = mov %33.xxxx
        32    %35 = mov %34.z
        32x4  %36 = mov %35.xxxx
                    @store_deref (%31, %36) (wrmask=z, access=none)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %37 = deref_var &u (uniform highp float)
    32    %38 = @load_deref (%37) (access=none)
    32    %39 = deref_var &v (shader_in highp vec4)
    32x4  %40 = @load_deref (%39) (access=none)
    32    %41 = mov %40.w
    1     %42 = flt %38, %41 // preserve:inf
                // succs: b7 b8
    if %42 {
        block b7:   // preds: b6
        32    %43 = deref_var &c (function_temp highp vec4)
        32    %44 = deref_var &const_temp#1 (function_temp float)
        32    %45 = @load_deref (%44) (access=none)
        32x4  %46 = mov %45.xxxx
        32    %47 = mov %46.w
        32x4  %48 = mov %47.xxxx
                    @store_deref (%43, %48) (wrmask=w, access=none)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:   // preds: b7 b8
    32    %49 = deref_var &t (function_temp highp float)
    32    %50 = deref_var &v (shader_in highp vec4)
    32x4  %51 = @load_deref (%50) (access=none)
    32    %52 = mov %51.x
    32    %53 = deref_var &const_temp#3 (function_temp float)
    32    %54 = @load_deref (%53) (access=none)
    32    %55 = fmul %52, %54
                @store_deref (%49, %55) (wrmask=x, access=none)
    32    %56 = deref_var &u (uniform highp float)
    32    %57 = @load_deref (%56) (access=none)
    32    %58 = deref_var &t (function_temp highp float)
    32    %59 = @load_deref (%58) (access=none)
    1     %60 = flt %57, %59 // preserve:inf
                // succs: b10 b11
    if %60 {
        block b10:  // preds: b9
        32    %61 = deref_var &c (function_temp highp vec4)
        32    %62 = deref_var &t (function_temp highp float)
        32    %63 = @load_deref (%62) (access=none)
        32x4  %64 = mov %63.xxxx
        32    %65 = mov %64.y
        32x4  %66 = mov %65.xxxx
                    @store_deref (%61, %66) (wrmask=y, access=none)
                    // succs: b12
    } else {
        block b11:  // preds: b9, succs: b12
    }
    block b12:  // preds: b10 b11
    32    %67 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %68 = deref_var &c (function_temp highp vec4)
    32x4  %69 = @load_deref (%68) (access=none)
                @store_deref (%67, %69) (wrmask=xyzw, access=none)
                // succs: b13
    block b13:
}
",
    },
    /* `?:` (conditional_tmp, each operand in its branch, a constructor's statements with it), `&&` and `||` whose right operand needs statements (and_tmp, or_tmp) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u; uniform bool ub; varying vec4 v; void main(){ float x = u * (v.x > u ? v.y * 2.0 : v.z); vec2 w = ub ? vec2(v.x, 1.0) : v.zw; bool b = v.x > 0.5 && all(lessThan(v.xy, vec2(u))); bool o = ub || length(v.xy) > u; gl_FragColor = vec4(x, w, float(b) + float(o)); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none bool o
    decl_var  INTERP_MODE_NONE none bool b
    decl_var  INTERP_MODE_NONE none highp vec2 w
    decl_var  INTERP_MODE_NONE none highp float x
    decl_var  INTERP_MODE_NONE none highp float conditional_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp
    decl_var  INTERP_MODE_NONE none highp vec2 conditional_tmp#0
    decl_var  INTERP_MODE_NONE none highp vec2 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none highp vec2 assignment_tmp#2
    decl_var  INTERP_MODE_NONE none highp bool and_tmp
    decl_var  INTERP_MODE_NONE none float const_temp#3
    decl_var  INTERP_MODE_NONE none highp bvec2 lessThan_retval
    decl_var  INTERP_MODE_NONE none highp bool all_retval
    decl_var  INTERP_MODE_NONE none bvec2 const_temp#4
    decl_var  INTERP_MODE_NONE none bool const_temp#5
    decl_var  INTERP_MODE_NONE none highp bool assignment_tmp#6
    decl_var  INTERP_MODE_NONE none highp bool or_tmp
    decl_var  INTERP_MODE_NONE none bool const_temp#7
    decl_var  INTERP_MODE_NONE none highp float length_retval
    decl_var  INTERP_MODE_NONE none highp bool assignment_tmp#8
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#9
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp float)
    32      %1 = load_const (0x40000000 = 2.000000)
                 @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#1 (function_temp float)
    32      %3 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%2, %3 (1.000000)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#3 (function_temp float)
    32      %5 = load_const (0x3f000000 = 0.500000)
                 @store_deref (%4, %5 (0.500000)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#4 (function_temp bvec2)
    1x2     %7 = load_const (true, true)
                 @store_deref (%6, %7 (true, true)) (wrmask=xy, access=none)
    32      %8 = deref_var &const_temp#5 (function_temp bool)
    1       %9 = load_const (false)
                 @store_deref (%8, %9 (false)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#7 (function_temp bool)
    1      %11 = load_const (true)
                 @store_deref (%10, %11 (true)) (wrmask=x, access=none)
    32     %12 = deref_var &u (uniform highp float)
    32     %13 = @load_deref (%12) (access=none)
    32     %14 = deref_var &v (shader_in highp vec4)
    32x4   %15 = @load_deref (%14) (access=none)
    32     %16 = mov %15.x
    1      %17 = flt %13, %16 // preserve:inf
                 // succs: b1 b2
    if %17 {
        block b1:    // preds: b0
        32     %18 = deref_var &conditional_tmp (function_temp highp float)
        32     %19 = deref_var &v (shader_in highp vec4)
        32x4   %20 = @load_deref (%19) (access=none)
        32     %21 = mov %20.y
        32     %22 = deref_var &const_temp (function_temp float)
        32     %23 = @load_deref (%22) (access=none)
        32     %24 = fmul %21, %23
                     @store_deref (%18, %24) (wrmask=x, access=none)
                     // succs: b3
    } else {
        block b2:    // preds: b0
        32     %25 = deref_var &conditional_tmp (function_temp highp float)
        32     %26 = deref_var &v (shader_in highp vec4)
        32x4   %27 = @load_deref (%26) (access=none)
        32     %28 = mov %27.z
                     @store_deref (%25, %28) (wrmask=x, access=none)
                     // succs: b3
    }
    block b3:    // preds: b1 b2
    32     %29 = deref_var &x (function_temp highp float)
    32     %30 = deref_var &u (uniform highp float)
    32     %31 = @load_deref (%30) (access=none)
    32     %32 = deref_var &conditional_tmp (function_temp highp float)
    32     %33 = @load_deref (%32) (access=none)
    32     %34 = fmul %31, %33
                 @store_deref (%29, %34) (wrmask=x, access=none)
    32     %35 = deref_var &ub (uniform bool)
    1      %36 = @load_deref (%35) (access=none)
                 // succs: b4 b5
    if %36 {
        block b4:    // preds: b3
        32     %37 = deref_var &vec_ctor (function_temp highp vec2)
        32     %38 = deref_var &const_temp#1 (function_temp float)
        32     %39 = @load_deref (%38) (access=none)
        32x2   %40 = mov %39.xx
                     @store_deref (%37, %40) (wrmask=y, access=none)
        32     %41 = deref_var &vec_ctor (function_temp highp vec2)
        32     %42 = deref_var &v (shader_in highp vec4)
        32x4   %43 = @load_deref (%42) (access=none)
        32     %44 = mov %43.x
        32x2   %45 = mov %44.xx
                     @store_deref (%41, %45) (wrmask=x, access=none)
        32     %46 = deref_var &conditional_tmp#0 (function_temp highp vec2)
        32     %47 = deref_var &vec_ctor (function_temp highp vec2)
        32x2   %48 = @load_deref (%47) (access=none)
                     @store_deref (%46, %48) (wrmask=xy, access=none)
                     // succs: b6
    } else {
        block b5:    // preds: b3
        32     %49 = deref_var &conditional_tmp#0 (function_temp highp vec2)
        32     %50 = deref_var &v (shader_in highp vec4)
        32x4   %51 = @load_deref (%50) (access=none)
        32x2   %52 = mov %51.zw
                     @store_deref (%49, %52) (wrmask=xy, access=none)
                     // succs: b6
    }
    block b6:    // preds: b4 b5
    32     %53 = deref_var &w (function_temp highp vec2)
    32     %54 = deref_var &conditional_tmp#0 (function_temp highp vec2)
    32x2   %55 = @load_deref (%54) (access=none)
                 @store_deref (%53, %55) (wrmask=xy, access=none)
    32     %56 = deref_var &const_temp#3 (function_temp float)
    32     %57 = @load_deref (%56) (access=none)
    32     %58 = deref_var &v (shader_in highp vec4)
    32x4   %59 = @load_deref (%58) (access=none)
    32     %60 = mov %59.x
    1      %61 = flt %57, %60 // preserve:inf
                 // succs: b7 b8
    if %61 {
        block b7:    // preds: b6
        32     %62 = deref_var &and_tmp (function_temp highp bool)
        32     %63 = deref_var &v (shader_in highp vec4)
        32x4   %64 = @load_deref (%63) (access=none)
        32x2   %65 = mov %64.xy
        32     %66 = deref_var &u (uniform highp float)
        32     %67 = @load_deref (%66) (access=none)
        32x2   %68 = mov %67.xx
        1x2    %69 = flt %65, %68 // preserve:inf
        32     %70 = deref_var &const_temp#4 (function_temp bvec2)
        1x2    %71 = @load_deref (%70) (access=none)
        1      %72 = ball_iequal2 %69, %71
                     @store_deref (%62, %72) (wrmask=x, access=none)
                     // succs: b9
    } else {
        block b8:    // preds: b6
        32     %73 = deref_var &and_tmp (function_temp highp bool)
        32     %74 = deref_var &const_temp#5 (function_temp bool)
        1      %75 = @load_deref (%74) (access=none)
                     @store_deref (%73, %75) (wrmask=x, access=none)
                     // succs: b9
    }
    block b9:    // preds: b7 b8
    32     %76 = deref_var &b (function_temp bool)
    32     %77 = deref_var &and_tmp (function_temp highp bool)
    1      %78 = @load_deref (%77) (access=none)
                 @store_deref (%76, %78) (wrmask=x, access=none)
    32     %79 = deref_var &ub (uniform bool)
    1      %80 = @load_deref (%79) (access=none)
                 // succs: b10 b11
    if %80 {
        block b10:   // preds: b9
        32     %81 = deref_var &or_tmp (function_temp highp bool)
        32     %82 = deref_var &const_temp#7 (function_temp bool)
        1      %83 = @load_deref (%82) (access=none)
                     @store_deref (%81, %83) (wrmask=x, access=none)
                     // succs: b12
    } else {
        block b11:   // preds: b9
        32     %84 = deref_var &or_tmp (function_temp highp bool)
        32     %85 = deref_var &u (uniform highp float)
        32     %86 = @load_deref (%85) (access=none)
        32     %87 = deref_var &v (shader_in highp vec4)
        32x4   %88 = @load_deref (%87) (access=none)
        32x2   %89 = mov %88.xy
        32     %90 = deref_var &v (shader_in highp vec4)
        32x4   %91 = @load_deref (%90) (access=none)
        32x2   %92 = mov %91.xy
        32     %93 = fdot2 %89, %92
        32     %94 = fsqrt %93
        1      %95 = flt %86, %94 // preserve:inf
                     @store_deref (%84, %95) (wrmask=x, access=none)
                     // succs: b12
    }
    block b12:   // preds: b10 b11
    32     %96 = deref_var &vec_ctor#9 (function_temp highp vec4)
    32     %97 = deref_var &x (function_temp highp float)
    32     %98 = @load_deref (%97) (access=none)
    32x4   %99 = mov %98.xxxx
                 @store_deref (%96, %99) (wrmask=x, access=none)
    32    %100 = deref_var &vec_ctor#9 (function_temp highp vec4)
    32    %101 = deref_var &w (function_temp highp vec2)
    32x2  %102 = @load_deref (%101) (access=none)
    32x4  %103 = mov %102.xxyx
                 @store_deref (%100, %103) (wrmask=yz, access=none)
    32    %104 = deref_var &vec_ctor#9 (function_temp highp vec4)
    32    %105 = deref_var &b (function_temp bool)
    1     %106 = @load_deref (%105) (access=none)
    32    %107 = b2f32 %106
    32    %108 = deref_var &or_tmp (function_temp highp bool)
    1     %109 = @load_deref (%108) (access=none)
    32    %110 = b2f32 %109
    32    %111 = fadd %107, %110
    32x4  %112 = mov %111.xxxx
                 @store_deref (%104, %112) (wrmask=w, access=none)
    32    %113 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %114 = deref_var &vec_ctor#9 (function_temp highp vec4)
    32x4  %115 = @load_deref (%114) (access=none)
                 @store_deref (%113, %115) (wrmask=xyzw, access=none)
                 // succs: b13
    block b13:
}
",
    },
    /* a `?:` argument of a constructor: its if before the constructor's stores, the other arguments' values after it */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u; varying vec4 v; void main(){ float t = v.y; gl_FragColor = vec4(v.x / 8.0, 0.0, t > u ? 1.0 : 0.0, 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float t
    decl_var  INTERP_MODE_NONE none highp float assignment_tmp
    decl_var  INTERP_MODE_NONE none float conditional_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#0
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec2 const_temp#1
    decl_var  INTERP_MODE_NONE none float const_temp#2
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x00000000 = 0.000000)
                @store_deref (%2, %3 (0.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp vec2)
    32x2   %5 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
                @store_deref (%4, %5 (0.000000, 1.000000)) (wrmask=xy, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp float)
    32     %7 = load_const (0x41000000 = 8.000000)
                @store_deref (%6, %7 (8.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &t (function_temp highp float)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.y
                @store_deref (%8, %11) (wrmask=x, access=none)
    32    %12 = deref_var &u (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &t (function_temp highp float)
    32    %15 = @load_deref (%14) (access=none)
    1     %16 = flt %13, %15 // preserve:inf
                // succs: b1 b2
    if %16 {
        block b1:   // preds: b0
        32    %17 = deref_var &conditional_tmp (function_temp float)
        32    %18 = deref_var &const_temp (function_temp float)
        32    %19 = @load_deref (%18) (access=none)
                    @store_deref (%17, %19) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %20 = deref_var &conditional_tmp (function_temp float)
        32    %21 = deref_var &const_temp#0 (function_temp float)
        32    %22 = @load_deref (%21) (access=none)
                    @store_deref (%20, %22) (wrmask=x, access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %23 = deref_var &vec_ctor (function_temp highp vec4)
    32    %24 = deref_var &const_temp#1 (function_temp vec2)
    32x2  %25 = @load_deref (%24) (access=none)
    32x4  %26 = mov %25.xxxy
                @store_deref (%23, %26) (wrmask=yw, access=none)
    32    %27 = deref_var &vec_ctor (function_temp highp vec4)
    32    %28 = deref_var &v (shader_in highp vec4)
    32x4  %29 = @load_deref (%28) (access=none)
    32    %30 = mov %29.x
    32    %31 = deref_var &const_temp#2 (function_temp float)
    32    %32 = @load_deref (%31) (access=none)
    32    %33 = fdiv %30, %32
    32x4  %34 = mov %33.xxxx
                @store_deref (%27, %34) (wrmask=x, access=none)
    32    %35 = deref_var &vec_ctor (function_temp highp vec4)
    32    %36 = deref_var &conditional_tmp (function_temp float)
    32    %37 = @load_deref (%36) (access=none)
    32x4  %38 = mov %37.xxxx
                @store_deref (%35, %38) (wrmask=z, access=none)
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %40 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %41 = @load_deref (%40) (access=none)
                @store_deref (%39, %41) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
];

/// Each case is Mesa's NIR before `nir_lower_vars_to_ssa`, line for line
/// after the normalisation.
#[test]
fn control_flow_is_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// The control flow the translation does not build is refused by name.
#[test]
fn control_flow_shapes_outside_the_rules_are_refused_by_name() {
    let fs = |body: &str| {
        format!(
            "precision highp float; precision highp int; uniform float u; varying vec4 v; void main() {{ vec4 c = v; \
             {body} gl_FragColor = c; }}"
        )
    };
    let cases: &[(String, &str)] = &[
        /* nir_lower_returns' flag */
        (fs("if (c.x > u) { gl_FragColor = c; return; }"), "a return before the end of main"),
        /* no graft into a condition's expression: the call's _retval stays */
        (fs("if (length(c.xy) > u) c.x = 0.0;"), "a built-in's call inside an if's condition"),
        /* `vec2(-0.0).x`: Mesa reads the vector and swizzles it */
        (
            fs("if (c.x == vec2(-0.0).x) c.y = 1.0; if (c.z == vec2(-0.0).y) c.w = 1.0;"),
            "a vector constant read in one lane",
        ),
    ];
    for (src, want) in cases {
        let got = nir_text(SHC_STAGE_FRAGMENT, src, Some(&hand_partner(SHC_STAGE_FRAGMENT, src)));
        match got {
            Err(super::PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming \"{want}\", got {other:?}"),
        }
    }
}
