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
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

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
    /* a for loop with a break (its test `if (!c) break`, its step `i++` an `iadd` of a scalar one), a do-while of `++j < n` (assignment_tmp) and a while of `k++ < n` (_post_incdec_tmp); the locals' initializers where glsl_to_nir declares them */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "precision highp float; precision highp int; attribute vec4 a; uniform int n; uniform float u; void main(){ vec4 c = a; for (int i = 0; i < n; i++) { c = c * u; if (c.x > 2.0) break; } int j = 0; do { c.y += 1.0; } while (++j < n); int k = 0; while (k++ < n) { c.z -= 1.0; } gl_Position = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp int k
    decl_var  INTERP_MODE_NONE none highp int j
    decl_var  INTERP_MODE_NONE none highp int i
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    decl_var  INTERP_MODE_NONE none int assignment_tmp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none float const_temp#5
    decl_var  INTERP_MODE_NONE none highp int assignment_tmp#6
    decl_var  INTERP_MODE_NONE none int const_temp#7
    decl_var  INTERP_MODE_NONE none int assignment_tmp#8
    decl_var  INTERP_MODE_NONE none int const_temp#9
    decl_var  INTERP_MODE_NONE none highp int _post_incdec_tmp
    decl_var  INTERP_MODE_NONE none int const_temp#10
    decl_var  INTERP_MODE_NONE none float const_temp#11
    block b0:    // preds:
    32      %0 = deref_var &k (function_temp highp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &j (function_temp highp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &i (function_temp highp int)
    32      %5 = load_const (0x00000000)
                 @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp (function_temp int)
    32      %7 = load_const (0x00000000)
                 @store_deref (%6, %7 (0x0)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#1 (function_temp float)
    32      %9 = load_const (0x40000000 = 2.000000)
                 @store_deref (%8, %9 (2.000000)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#2 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#4 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#5 (function_temp float)
    32     %15 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%14, %15 (1.000000)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#7 (function_temp int)
    32     %17 = load_const (0x00000001)
                 @store_deref (%16, %17 (0x1)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#9 (function_temp int)
    32     %19 = load_const (0x00000000)
                 @store_deref (%18, %19 (0x0)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#10 (function_temp int)
    32     %21 = load_const (0x00000001)
                 @store_deref (%20, %21 (0x1)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#11 (function_temp float)
    32     %23 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%22, %23 (1.000000)) (wrmask=x, access=none)
    32     %24 = deref_var &c (function_temp highp vec4)
    32     %25 = deref_var &a (shader_in highp vec4)
    32x4   %26 = @load_deref (%25) (access=none)
                 @store_deref (%24, %26) (wrmask=xyzw, access=none)
    32     %27 = deref_var &i (function_temp highp int)
    32     %28 = deref_var &const_temp (function_temp int)
    32     %29 = @load_deref (%28) (access=none)
                 @store_deref (%27, %29) (wrmask=x, access=none)
                 // succs: b1
    loop {
        block b1:    // preds: b0 b7
        32     %30 = deref_var &i (function_temp highp int)
        32     %31 = @load_deref (%30) (access=none)
        32     %32 = deref_var &n (uniform highp int)
        32     %33 = @load_deref (%32) (access=none)
        1      %34 = ilt %31, %33
        1      %35 = inot %34
                     // succs: b2 b3
        if %35 {
            block b2:// preds: b1
            break
            // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:    // preds: b3
        32     %36 = deref_var &c (function_temp highp vec4)
        32     %37 = deref_var &c (function_temp highp vec4)
        32x4   %38 = @load_deref (%37) (access=none)
        32     %39 = deref_var &u (uniform highp float)
        32     %40 = @load_deref (%39) (access=none)
        32x4   %41 = fmul %38, %40.xxxx
                     @store_deref (%36, %41) (wrmask=xyzw, access=none)
        32     %42 = deref_var &const_temp#1 (function_temp float)
        32     %43 = @load_deref (%42) (access=none)
        32     %44 = deref_var &c (function_temp highp vec4)
        32x4   %45 = @load_deref (%44) (access=none)
        32     %46 = mov %45.x
        1      %47 = flt %43, %46 // preserve:inf
                     // succs: b5 b6
        if %47 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:    // preds: b6
        32     %48 = deref_var &i (function_temp highp int)
        32     %49 = deref_var &i (function_temp highp int)
        32     %50 = @load_deref (%49) (access=none)
        32     %51 = deref_var &const_temp#2 (function_temp int)
        32     %52 = @load_deref (%51) (access=none)
        32     %53 = iadd %50, %52
                     @store_deref (%48, %53) (wrmask=x, access=none)
                     // succs: b1
    }
    block b8:    // preds: b2 b5
    32     %54 = deref_var &j (function_temp highp int)
    32     %55 = deref_var &const_temp#4 (function_temp int)
    32     %56 = @load_deref (%55) (access=none)
                 @store_deref (%54, %56) (wrmask=x, access=none)
                 // succs: b9
    loop {
        block b9:    // preds: b8 b12
        32     %57 = deref_var &c (function_temp highp vec4)
        32     %58 = deref_var &c (function_temp highp vec4)
        32x4   %59 = @load_deref (%58) (access=none)
        32     %60 = mov %59.y
        32     %61 = deref_var &const_temp#5 (function_temp float)
        32     %62 = @load_deref (%61) (access=none)
        32     %63 = fadd %60, %62
        32x4   %64 = mov %63.xxxx
        32     %65 = mov %64.y
        32x4   %66 = mov %65.xxxx
                     @store_deref (%57, %66) (wrmask=y, access=none)
        32     %67 = deref_var &assignment_tmp#6 (function_temp highp int)
        32     %68 = deref_var &j (function_temp highp int)
        32     %69 = @load_deref (%68) (access=none)
        32     %70 = deref_var &const_temp#7 (function_temp int)
        32     %71 = @load_deref (%70) (access=none)
        32     %72 = iadd %69, %71
                     @store_deref (%67, %72) (wrmask=x, access=none)
        32     %73 = deref_var &j (function_temp highp int)
        32     %74 = deref_var &assignment_tmp#6 (function_temp highp int)
        32     %75 = @load_deref (%74) (access=none)
                     @store_deref (%73, %75) (wrmask=x, access=none)
        32     %76 = deref_var &assignment_tmp#6 (function_temp highp int)
        32     %77 = @load_deref (%76) (access=none)
        32     %78 = deref_var &n (uniform highp int)
        32     %79 = @load_deref (%78) (access=none)
        1      %80 = ilt %77, %79
        1      %81 = inot %80
                     // succs: b10 b11
        if %81 {
            block b10:// preds: b9
            break
            // succs: b13
        } else {
            block b11:  // preds: b9, succs: b12
        }
        block b12:  // preds: b11, succs: b9
    }
    block b13:   // preds: b10
    32     %82 = deref_var &k (function_temp highp int)
    32     %83 = deref_var &const_temp#9 (function_temp int)
    32     %84 = @load_deref (%83) (access=none)
                 @store_deref (%82, %84) (wrmask=x, access=none)
                 // succs: b14
    loop {
        block b14:   // preds: b13 b17
        32     %85 = deref_var &_post_incdec_tmp (function_temp highp int)
        32     %86 = deref_var &k (function_temp highp int)
        32     %87 = @load_deref (%86) (access=none)
                     @store_deref (%85, %87) (wrmask=x, access=none)
        32     %88 = deref_var &k (function_temp highp int)
        32     %89 = deref_var &k (function_temp highp int)
        32     %90 = @load_deref (%89) (access=none)
        32     %91 = deref_var &const_temp#10 (function_temp int)
        32     %92 = @load_deref (%91) (access=none)
        32     %93 = iadd %90, %92
                     @store_deref (%88, %93) (wrmask=x, access=none)
        32     %94 = deref_var &_post_incdec_tmp (function_temp highp int)
        32     %95 = @load_deref (%94) (access=none)
        32     %96 = deref_var &n (uniform highp int)
        32     %97 = @load_deref (%96) (access=none)
        1      %98 = ilt %95, %97
        1      %99 = inot %98
                     // succs: b15 b16
        if %99 {
            block b15:// preds: b14
            break
            // succs: b18
        } else {
            block b16:  // preds: b14, succs: b17
        }
        block b17:   // preds: b16
        32    %100 = deref_var &c (function_temp highp vec4)
        32    %101 = deref_var &c (function_temp highp vec4)
        32x4  %102 = @load_deref (%101) (access=none)
        32    %103 = mov %102.z
        32    %104 = deref_var &const_temp#11 (function_temp float)
        32    %105 = @load_deref (%104) (access=none)
        32    %106 = fsub %103, %105
        32x4  %107 = mov %106.xxxx
        32    %108 = mov %107.z
        32x4  %109 = mov %108.xxxx
                     @store_deref (%100, %109) (wrmask=z, access=none)
                     // succs: b14
    }
    block b18:   // preds: b15
    32    %110 = deref_var &gl_Position (shader_out highp vec4)
    32    %111 = deref_var &c (function_temp highp vec4)
    32x4  %112 = @load_deref (%111) (access=none)
                 @store_deref (%110, %112) (wrmask=xyzw, access=none)
                 // succs: b19
    block b19:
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
    /* discard (demote on panfrost) in an if; `while (true)`, whose test do_if_simplification removes */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float u; varying vec4 v; void main(){ if (v.x > u) discard; vec4 c = v; while (true) { c *= 0.5; if (c.x < u) break; } gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f000000 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &u (uniform highp float)
    32     %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &v (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = mov %5.x
    1      %7 = flt %3, %6 // preserve:inf
                // succs: b1 b2
    if %7 {
        block b1:// preds: b0
        @demote
        // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32     %8 = deref_var &c (function_temp highp vec4)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
                // succs: b4
    loop {
        block b4:   // preds: b3 b7
        32    %11 = deref_var &c (function_temp highp vec4)
        32    %12 = deref_var &c (function_temp highp vec4)
        32x4  %13 = @load_deref (%12) (access=none)
        32    %14 = deref_var &const_temp (function_temp float)
        32    %15 = @load_deref (%14) (access=none)
        32x4  %16 = fmul %13, %15.xxxx
                    @store_deref (%11, %16) (wrmask=xyzw, access=none)
        32    %17 = deref_var &c (function_temp highp vec4)
        32x4  %18 = @load_deref (%17) (access=none)
        32    %19 = mov %18.x
        32    %20 = deref_var &u (uniform highp float)
        32    %21 = @load_deref (%20) (access=none)
        1     %22 = flt %19, %21 // preserve:inf
                    // succs: b5 b6
        if %22 {
            block b5:// preds: b4
            break
            // succs: b8
        } else {
            block b6:  // preds: b4, succs: b7
        }
        block b7:  // preds: b6, succs: b4
    }
    block b8:   // preds: b5
    32    %23 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %24 = deref_var &c (function_temp highp vec4)
    32x4  %25 = @load_deref (%24) (access=none)
                @store_deref (%23, %25) (wrmask=xyzw, access=none)
                // succs: b9
    block b9:
}
",
    },
    /* continue: do_lower_jumps' execute flag (set at the head of the body, cleared at the continue, the code after the if moved into the branch that does not clear it), the step of a for loop and the test of a do-while kept apart as the loop's continue instructions; a ?: argument of a constructor, its if ahead of the constructor's stores */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform int n; uniform float u; varying vec4 v; void main(){ vec4 c = v; for (int i = 0; i < n; i++) { if (c.x > u) continue; c.y += 1.0; } int j = 0; do { if (j == 2) { c.z += 1.0; continue; } c.w -= 1.0; } while (++j < n); gl_FragColor = vec4(c.xy, c.z > 0.5 ? 1.0 : 0.0, c.w); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp int j
    decl_var  INTERP_MODE_NONE none highp int i
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none bool execute_flag
    decl_var  INTERP_MODE_NONE none bool const_temp#1
    decl_var  INTERP_MODE_NONE none bool const_temp#2
    decl_var  INTERP_MODE_NONE none float const_temp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none int assignment_tmp#5
    decl_var  INTERP_MODE_NONE none int const_temp#6
    decl_var  INTERP_MODE_NONE none bool execute_flag#7
    decl_var  INTERP_MODE_NONE none bool const_temp#8
    decl_var  INTERP_MODE_NONE none int const_temp#9
    decl_var  INTERP_MODE_NONE none float const_temp#10
    decl_var  INTERP_MODE_NONE none bool const_temp#11
    decl_var  INTERP_MODE_NONE none float const_temp#12
    decl_var  INTERP_MODE_NONE none highp int assignment_tmp#13
    decl_var  INTERP_MODE_NONE none int const_temp#14
    decl_var  INTERP_MODE_NONE none float conditional_tmp
    decl_var  INTERP_MODE_NONE none float const_temp#15
    decl_var  INTERP_MODE_NONE none float const_temp#16
    decl_var  INTERP_MODE_NONE none float const_temp#17
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    block b0:    // preds:
    32      %0 = deref_var &j (function_temp highp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &i (function_temp highp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp (function_temp int)
    32      %5 = load_const (0x00000000)
                 @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#1 (function_temp bool)
    1       %7 = load_const (true)
                 @store_deref (%6, %7 (true)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#2 (function_temp bool)
    1       %9 = load_const (false)
                 @store_deref (%8, %9 (false)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#3 (function_temp float)
    32     %11 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%10, %11 (1.000000)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#4 (function_temp int)
    32     %13 = load_const (0x00000001)
                 @store_deref (%12, %13 (0x1)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#6 (function_temp int)
    32     %15 = load_const (0x00000000)
                 @store_deref (%14, %15 (0x0)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#8 (function_temp bool)
    1      %17 = load_const (true)
                 @store_deref (%16, %17 (true)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#9 (function_temp int)
    32     %19 = load_const (0x00000002)
                 @store_deref (%18, %19 (0x2)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#10 (function_temp float)
    32     %21 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%20, %21 (1.000000)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#11 (function_temp bool)
    1      %23 = load_const (false)
                 @store_deref (%22, %23 (false)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp#12 (function_temp float)
    32     %25 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%24, %25 (1.000000)) (wrmask=x, access=none)
    32     %26 = deref_var &const_temp#14 (function_temp int)
    32     %27 = load_const (0x00000001)
                 @store_deref (%26, %27 (0x1)) (wrmask=x, access=none)
    32     %28 = deref_var &const_temp#15 (function_temp float)
    32     %29 = load_const (0x3f000000 = 0.500000)
                 @store_deref (%28, %29 (0.500000)) (wrmask=x, access=none)
    32     %30 = deref_var &const_temp#16 (function_temp float)
    32     %31 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%30, %31 (1.000000)) (wrmask=x, access=none)
    32     %32 = deref_var &const_temp#17 (function_temp float)
    32     %33 = load_const (0x00000000 = 0.000000)
                 @store_deref (%32, %33 (0.000000)) (wrmask=x, access=none)
    32     %34 = deref_var &c (function_temp highp vec4)
    32     %35 = deref_var &v (shader_in highp vec4)
    32x4   %36 = @load_deref (%35) (access=none)
                 @store_deref (%34, %36) (wrmask=xyzw, access=none)
    32     %37 = deref_var &i (function_temp highp int)
    32     %38 = deref_var &const_temp (function_temp int)
    32     %39 = @load_deref (%38) (access=none)
                 @store_deref (%37, %39) (wrmask=x, access=none)
                 // succs: b1
    loop {
        block b1:    // preds: b0 b7
        32     %40 = deref_var &execute_flag (function_temp bool)
        32     %41 = deref_var &const_temp#1 (function_temp bool)
        1      %42 = @load_deref (%41) (access=none)
                     @store_deref (%40, %42) (wrmask=x, access=none)
        32     %43 = deref_var &i (function_temp highp int)
        32     %44 = @load_deref (%43) (access=none)
        32     %45 = deref_var &n (uniform highp int)
        32     %46 = @load_deref (%45) (access=none)
        1      %47 = ilt %44, %46
        1      %48 = inot %47
                     // succs: b2 b3
        if %48 {
            block b2:// preds: b1
            break
            // succs: b8
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:    // preds: b3
        32     %49 = deref_var &u (uniform highp float)
        32     %50 = @load_deref (%49) (access=none)
        32     %51 = deref_var &c (function_temp highp vec4)
        32x4   %52 = @load_deref (%51) (access=none)
        32     %53 = mov %52.x
        1      %54 = flt %50, %53 // preserve:inf
                     // succs: b5 b6
        if %54 {
            block b5:    // preds: b4
            32     %55 = deref_var &execute_flag (function_temp bool)
            32     %56 = deref_var &const_temp#2 (function_temp bool)
            1      %57 = @load_deref (%56) (access=none)
                         @store_deref (%55, %57) (wrmask=x, access=none)
                         // succs: b7
        } else {
            block b6:    // preds: b4
            32     %58 = deref_var &c (function_temp highp vec4)
            32     %59 = deref_var &c (function_temp highp vec4)
            32x4   %60 = @load_deref (%59) (access=none)
            32     %61 = mov %60.y
            32     %62 = deref_var &const_temp#3 (function_temp float)
            32     %63 = @load_deref (%62) (access=none)
            32     %64 = fadd %61, %63
            32x4   %65 = mov %64.xxxx
            32     %66 = mov %65.y
            32x4   %67 = mov %66.xxxx
                         @store_deref (%58, %67) (wrmask=y, access=none)
                         // succs: b7
        }
        block b7:    // preds: b5 b6
        32     %68 = deref_var &i (function_temp highp int)
        32     %69 = deref_var &i (function_temp highp int)
        32     %70 = @load_deref (%69) (access=none)
        32     %71 = deref_var &const_temp#4 (function_temp int)
        32     %72 = @load_deref (%71) (access=none)
        32     %73 = iadd %70, %72
                     @store_deref (%68, %73) (wrmask=x, access=none)
                     // succs: b1
    }
    block b8:    // preds: b2
    32     %74 = deref_var &j (function_temp highp int)
    32     %75 = deref_var &const_temp#6 (function_temp int)
    32     %76 = @load_deref (%75) (access=none)
                 @store_deref (%74, %76) (wrmask=x, access=none)
                 // succs: b9
    loop {
        block b9:    // preds: b8 b15
        32     %77 = deref_var &execute_flag#7 (function_temp bool)
        32     %78 = deref_var &const_temp#8 (function_temp bool)
        1      %79 = @load_deref (%78) (access=none)
                     @store_deref (%77, %79) (wrmask=x, access=none)
        32     %80 = deref_var &j (function_temp highp int)
        32     %81 = @load_deref (%80) (access=none)
        32     %82 = deref_var &const_temp#9 (function_temp int)
        32     %83 = @load_deref (%82) (access=none)
        1      %84 = ieq %81, %83
                     // succs: b10 b11
        if %84 {
            block b10:   // preds: b9
            32     %85 = deref_var &c (function_temp highp vec4)
            32     %86 = deref_var &c (function_temp highp vec4)
            32x4   %87 = @load_deref (%86) (access=none)
            32     %88 = mov %87.z
            32     %89 = deref_var &const_temp#10 (function_temp float)
            32     %90 = @load_deref (%89) (access=none)
            32     %91 = fadd %88, %90
            32x4   %92 = mov %91.xxxx
            32     %93 = mov %92.z
            32x4   %94 = mov %93.xxxx
                         @store_deref (%85, %94) (wrmask=z, access=none)
            32     %95 = deref_var &execute_flag#7 (function_temp bool)
            32     %96 = deref_var &const_temp#11 (function_temp bool)
            1      %97 = @load_deref (%96) (access=none)
                         @store_deref (%95, %97) (wrmask=x, access=none)
                         // succs: b12
        } else {
            block b11:   // preds: b9
            32     %98 = deref_var &c (function_temp highp vec4)
            32     %99 = deref_var &c (function_temp highp vec4)
            32x4  %100 = @load_deref (%99) (access=none)
            32    %101 = mov %100.w
            32    %102 = deref_var &const_temp#12 (function_temp float)
            32    %103 = @load_deref (%102) (access=none)
            32    %104 = fsub %101, %103
            32x4  %105 = mov %104.xxxx
            32    %106 = mov %105.w
            32x4  %107 = mov %106.xxxx
                         @store_deref (%98, %107) (wrmask=w, access=none)
                         // succs: b12
        }
        block b12:   // preds: b10 b11
        32    %108 = deref_var &assignment_tmp#13 (function_temp highp int)
        32    %109 = deref_var &j (function_temp highp int)
        32    %110 = @load_deref (%109) (access=none)
        32    %111 = deref_var &const_temp#14 (function_temp int)
        32    %112 = @load_deref (%111) (access=none)
        32    %113 = iadd %110, %112
                     @store_deref (%108, %113) (wrmask=x, access=none)
        32    %114 = deref_var &j (function_temp highp int)
        32    %115 = deref_var &assignment_tmp#13 (function_temp highp int)
        32    %116 = @load_deref (%115) (access=none)
                     @store_deref (%114, %116) (wrmask=x, access=none)
        32    %117 = deref_var &assignment_tmp#13 (function_temp highp int)
        32    %118 = @load_deref (%117) (access=none)
        32    %119 = deref_var &n (uniform highp int)
        32    %120 = @load_deref (%119) (access=none)
        1     %121 = ilt %118, %120
        1     %122 = inot %121
                     // succs: b13 b14
        if %122 {
            block b13:// preds: b12
            break
            // succs: b16
        } else {
            block b14:  // preds: b12, succs: b15
        }
        block b15:  // preds: b14, succs: b9
    }
    block b16:   // preds: b13
    32    %123 = deref_var &const_temp#15 (function_temp float)
    32    %124 = @load_deref (%123) (access=none)
    32    %125 = deref_var &c (function_temp highp vec4)
    32x4  %126 = @load_deref (%125) (access=none)
    32    %127 = mov %126.z
    1     %128 = flt %124, %127 // preserve:inf
                 // succs: b17 b18
    if %128 {
        block b17:   // preds: b16
        32    %129 = deref_var &conditional_tmp (function_temp float)
        32    %130 = deref_var &const_temp#16 (function_temp float)
        32    %131 = @load_deref (%130) (access=none)
                     @store_deref (%129, %131) (wrmask=x, access=none)
                     // succs: b19
    } else {
        block b18:   // preds: b16
        32    %132 = deref_var &conditional_tmp (function_temp float)
        32    %133 = deref_var &const_temp#17 (function_temp float)
        32    %134 = @load_deref (%133) (access=none)
                     @store_deref (%132, %134) (wrmask=x, access=none)
                     // succs: b19
    }
    block b19:   // preds: b17 b18
    32    %135 = deref_var &vec_ctor (function_temp highp vec4)
    32    %136 = deref_var &c (function_temp highp vec4)
    32x4  %137 = @load_deref (%136) (access=none)
    32x2  %138 = mov %137.xy
    32x4  %139 = mov %138.xyxx
                 @store_deref (%135, %139) (wrmask=xy, access=none)
    32    %140 = deref_var &vec_ctor (function_temp highp vec4)
    32    %141 = deref_var &conditional_tmp (function_temp float)
    32    %142 = @load_deref (%141) (access=none)
    32x4  %143 = mov %142.xxxx
                 @store_deref (%140, %143) (wrmask=z, access=none)
    32    %144 = deref_var &vec_ctor (function_temp highp vec4)
    32    %145 = deref_var &c (function_temp highp vec4)
    32x4  %146 = @load_deref (%145) (access=none)
    32    %147 = mov %146.w
    32x4  %148 = mov %147.xxxx
                 @store_deref (%144, %148) (wrmask=w, access=none)
    32    %149 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %150 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %151 = @load_deref (%150) (access=none)
                 @store_deref (%149, %151) (wrmask=xyzw, access=none)
                 // succs: b20
    block b20:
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
    /* a built-in's call inside an if's condition: GLSL's inlining leaves `length_retval = <body>` before the if, no graft into the condition's expression, so the condition reads the variable (cf.rs `Tx::cond_retval`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform float u; varying vec4 v; void main() { vec4 c = v; if (length(c.xy) > u) c.x = 0.0; gl_FragColor = c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &c (function_temp highp vec4)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &length_retval (function_temp highp float)
    32     %6 = deref_var &c (function_temp highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x2   %8 = mov %7.xy
    32     %9 = deref_var &c (function_temp highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.xy
    32    %12 = fdot2 %8, %11
    32    %13 = fsqrt %12
                @store_deref (%5, %13) (wrmask=x, access=none)
    32    %14 = deref_var &u (uniform highp float)
    32    %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &length_retval (function_temp highp float)
    32    %17 = @load_deref (%16) (access=none)
    1     %18 = flt %15, %17 // preserve:inf
                // succs: b1 b2
    if %18 {
        block b1:   // preds: b0
        32    %19 = deref_var &c (function_temp highp vec4)
        32    %20 = deref_var &const_temp (function_temp float)
        32    %21 = @load_deref (%20) (access=none)
        32x4  %22 = mov %21.xxxx
        32    %23 = mov %22.x
        32x4  %24 = mov %23.xxxx
                    @store_deref (%19, %24) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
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
    /* two built-ins' calls inside an if's condition: each its `_retval` statement before the if, in the order of the expression (ast_function.cpp `generate_call`), the condition reading both (cf.rs `mark_condition`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform float u; varying vec4 v; void main() { vec4 c = v; if (length(c.xy) > abs(c.z)) c.x = 0.0; gl_FragColor = c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 c
    decl_var  INTERP_MODE_NONE none highp vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none highp float length_retval
    decl_var  INTERP_MODE_NONE none highp float abs_retval
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &c (function_temp highp vec4)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &length_retval (function_temp highp float)
    32     %6 = deref_var &c (function_temp highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x2   %8 = mov %7.xy
    32     %9 = deref_var &c (function_temp highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.xy
    32    %12 = fdot2 %8, %11
    32    %13 = fsqrt %12
                @store_deref (%5, %13) (wrmask=x, access=none)
    32    %14 = deref_var &abs_retval (function_temp highp float)
    32    %15 = deref_var &c (function_temp highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32    %17 = mov %16.z
    32    %18 = fabs %17 // preserve:inf
                @store_deref (%14, %18) (wrmask=x, access=none)
    32    %19 = deref_var &abs_retval (function_temp highp float)
    32    %20 = @load_deref (%19) (access=none)
    32    %21 = deref_var &length_retval (function_temp highp float)
    32    %22 = @load_deref (%21) (access=none)
    1     %23 = flt %20, %22 // preserve:inf
                // succs: b1 b2
    if %23 {
        block b1:   // preds: b0
        32    %24 = deref_var &c (function_temp highp vec4)
        32    %25 = deref_var &const_temp (function_temp float)
        32    %26 = @load_deref (%25) (access=none)
        32x4  %27 = mov %26.xxxx
        32    %28 = mov %27.x
        32x4  %29 = mov %28.xxxx
                    @store_deref (%24, %29) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %30 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %31 = deref_var &c (function_temp highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
                @store_deref (%30, %32) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* the same with an operand of the condition made before the call in the IR: the `_retval` statement still comes first */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform float u; varying vec4 v; void main() { vec4 c = v; if (u * 2.0 < length(c.xy)) c.x = 0.0; gl_FragColor = c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x00000000 = 0.000000)
                @store_deref (%2, %3 (0.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &c (function_temp highp vec4)
    32     %5 = deref_var &v (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &length_retval (function_temp highp float)
    32     %8 = deref_var &c (function_temp highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32x2  %10 = mov %9.xy
    32    %11 = deref_var &c (function_temp highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32x2  %13 = mov %12.xy
    32    %14 = fdot2 %10, %13
    32    %15 = fsqrt %14
                @store_deref (%7, %15) (wrmask=x, access=none)
    32    %16 = deref_var &u (uniform highp float)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &const_temp (function_temp float)
    32    %19 = @load_deref (%18) (access=none)
    32    %20 = fmul %17, %19
    32    %21 = deref_var &length_retval (function_temp highp float)
    32    %22 = @load_deref (%21) (access=none)
    1     %23 = flt %20, %22 // preserve:inf
                // succs: b1 b2
    if %23 {
        block b1:   // preds: b0
        32    %24 = deref_var &c (function_temp highp vec4)
        32    %25 = deref_var &const_temp#0 (function_temp float)
        32    %26 = @load_deref (%25) (access=none)
        32x4  %27 = mov %26.xxxx
        32    %28 = mov %27.x
        32x4  %29 = mov %28.xxxx
                    @store_deref (%24, %29) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %30 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %31 = deref_var &c (function_temp highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
                @store_deref (%30, %32) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* a built-in inside the built-in of a mediump condition: `sin` grafted into `abs_retval`'s statement, which is 16-bit */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform float u; varying vec4 v; void main() { vec4 c = v; if (abs(sin(c.x)) > u) c.x = 0.0; gl_FragColor = c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x00000000 = 0.000000)
                @store_deref (%0, %1 (0.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &c (function_temp mediump f16vec4)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
                @store_deref (%2, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &abs_retval (function_temp mediump float16_t)
    32     %7 = deref_var &c (function_temp mediump f16vec4)
    16x4   %8 = @load_deref (%7) (access=none)
    16     %9 = mov %8.x
    32    %10 = f2f32 %9
    16    %11 = f2fmp %10
    16    %12 = fsin %11
    16    %13 = fabs %12 // preserve:inf
                @store_deref (%6, %13) (wrmask=x, access=none)
    32    %14 = deref_var &u (uniform mediump float16_t)
    16    %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &abs_retval (function_temp mediump float16_t)
    16    %17 = @load_deref (%16) (access=none)
    1     %18 = flt %15, %17 // preserve:inf
                // succs: b1 b2
    if %18 {
        block b1:   // preds: b0
        32    %19 = deref_var &c (function_temp mediump f16vec4)
        32    %20 = deref_var &const_temp (function_temp float)
        32    %21 = @load_deref (%20) (access=none)
        32x4  %22 = mov %21.xxxx
        32    %23 = mov %22.x
        16    %24 = f2fmp %23
        16x4  %25 = mov %24.xxxx
                    @store_deref (%19, %25) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %26 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %27 = deref_var &c (function_temp mediump f16vec4)
    16x4  %28 = @load_deref (%27) (access=none)
    32x4  %29 = f2f32 %28
                @store_deref (%26, %29) (wrmask=xyzw, access=none)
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
        /* nir_lower_continue_constructs' jump flag */
        (fs("for (int i = 0; i < 4; i++) { c *= 0.5; break; }"), "a loop whose body ends in a break"),
        /* a bool built-in's _retval inside a condition's expression: not built */
        (fs("if (!any(lessThan(c.xy, vec2(u)))) c.x = 0.0;"), "a built-in's call of a look-up, an int or a bool"),
        /* two calls in a condition do_if_simplification turns (`!`): the order of their statements is not built */
        (
            fs("if (length(c.xy) > abs(c.z)) {} else c.x = 0.0;"),
            "two built-ins' calls inside a condition of more than one if",
        ),
        /* two mediump calls a highp operation reads: the order of lower_precision's two lowerp temporaries */
        (
            "precision mediump float; uniform highp float u; varying vec4 v; void main() { vec4 c = v; \
             if (length(c.xy) * u > abs(c.z) * u) c.x = 0.0; gl_FragColor = c; }"
                .to_string(),
            "two mediump built-ins' calls a highp operation of one if's condition reads",
        ),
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

/// The increments, constant conditions, breaks and returns refused by name
/// (from_ir/cf.rs).
#[test]
fn values_and_returns_outside_the_rules_are_refused_by_name() {
    use super::from_ir_tests::{refused, vs};
    /* a lane's post-increment read as a value (from_ir/cf.rs) */
    refused(SHC_STAGE_VERTEX, &vs("vec4 t = a * u; gl_Position = vec4(t.x++);"), "an increment or decrement");
    /* a loop whose body ends in a break (from_ir/cf.rs) */
    refused(
        SHC_STAGE_VERTEX,
        &vs("gl_Position = a; for (int i = 0; i < 2; i++) { gl_Position += u; break; }"),
        "a loop whose body ends in a break",
    );
    /* int and bool values and ?: are built (from_ir_int_bool_tests.rs,
     * from_ir_cf_tests.rs); a ?: of a constant condition is not */
    refused(SHC_STAGE_VERTEX, &vs("gl_Position = a * (true ? u.y : u.z);"), "a ?: of a constant condition");
    /* a return the front end flags (one in a branch where it
     * stood is taken: tests/mali_snir_returns.rs) */
    refused(
        SHC_STAGE_FRAGMENT,
        "precision highp float; varying vec4 v; void main() { gl_FragColor = v; if (v.x > 0.5) { if (v.y > 0.5) \
                 return; gl_FragColor *= 0.5; } }",
        "control flow",
    );
}
