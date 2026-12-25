// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Variables of several slots in the translation (from_ir/locals.rs):
//! matrix locals, matrix attributes and varyings, assignments of a whole
//! matrix.
//!
//! Each case's `mesa` text is Mesa 26.2.1's print of the stage, drawn on
//! the drm-shim with the case's `partner` as the program's other stage:
//! the last dump before the stage's first `nir_lower_vars_to_ssa`, the
//! `decl_var` lines left out (the normalisation drops them,
//! from_ir_tests.rs [`normalise`]).

extern crate std;

use super::from_ir_tests::{nir_text, nir_texts, normalise};
use super::PassError;
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

struct Case {
    stage: u32,
    src: &'static str,
    partner: &'static str,
    mesa: &'static str,
}

const CASES: &[Case] = &[
    Case {
        /* A matrix attribute copied whole to a matrix varying: `nir_copy_deref`, lowered by `nir_lower_var_copies` (the source's element first, then the destination's, per column). */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; attribute mat3 a_m; varying mat3 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        partner: "precision highp float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &v_m (shader_out highp mat3)
    32     %4 = deref_var &a_m (shader_in highp mat3)
    32     %5 = load_const (0x00000000 = 0.000000)
    32     %6 = deref_array &(*%4)[0] (shader_in highp vec3)  // &a_m[0]
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = deref_array &(*%3)[0] (shader_out highp vec3)  // &v_m[0]
    32x3   %9 = @load_deref (%6) (access=none)
                @store_deref (%8, %9) (wrmask=xyz, access=none)
    32    %10 = load_const (0x00000001 = 0.000000)
    32    %11 = deref_array &(*%4)[1] (shader_in highp vec3)  // &a_m[1]
    32    %12 = load_const (0x00000001 = 0.000000)
    32    %13 = deref_array &(*%3)[1] (shader_out highp vec3)  // &v_m[1]
    32x3  %14 = @load_deref (%11) (access=none)
                @store_deref (%13, %14) (wrmask=xyz, access=none)
    32    %15 = load_const (0x00000002 = 0.000000)
    32    %16 = deref_array &(*%4)[2] (shader_in highp vec3)  // &a_m[2]
    32    %17 = load_const (0x00000002 = 0.000000)
    32    %18 = deref_array &(*%3)[2] (shader_out highp vec3)  // &v_m[2]
    32x3  %19 = @load_deref (%16) (access=none)
                @store_deref (%18, %19) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}

",
    },
    Case {
        /* A matrix local initialised with a sum of a matrix varying and a matrix uniform: `flattening_tmp`, one assignment per column, then the copy; the columns read back with a `const_temp` index. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mat3 v_m; uniform mat3 u; void main() { mat3 r = v_m + u; gl_FragColor = vec4(r[0] + r[1] + r[2], 1.0); }",
        partner: "attribute vec4 a_pos; attribute mat3 a_m; varying mat3 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        mesa: "\
impl main {
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000000)
                 @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000001)
                 @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#3 (function_temp int)
    32      %9 = load_const (0x00000001)
                 @store_deref (%8, %9 (0x1)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#4 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#5 (function_temp int)
    32     %13 = load_const (0x00000002)
                 @store_deref (%12, %13 (0x2)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#6 (function_temp int)
    32     %15 = load_const (0x00000002)
                 @store_deref (%14, %15 (0x2)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#7 (function_temp int)
    32     %17 = load_const (0x00000002)
                 @store_deref (%16, %17 (0x2)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#8 (function_temp float)
    32     %19 = load_const (0x3f800000 = 1.000000)
                 @store_deref (%18, %19 (1.000000)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#9 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#10 (function_temp int)
    32     %23 = load_const (0x00000001)
                 @store_deref (%22, %23 (0x1)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp#11 (function_temp int)
    32     %25 = load_const (0x00000002)
                 @store_deref (%24, %25 (0x2)) (wrmask=x, access=none)
    32     %26 = deref_var &const_temp (function_temp int)
    32     %27 = @load_deref (%26) (access=none)
    32     %28 = deref_var &flattening_tmp (function_temp mat3)
    32     %29 = deref_array &(*%28)[%27] (function_temp vec3)  // &flattening_tmp[%27]
    32     %30 = deref_var &const_temp#0 (function_temp int)
    32     %31 = @load_deref (%30) (access=none)
    32     %32 = deref_var &v_m (shader_in highp mat3)
    32     %33 = deref_array &(*%32)[%31] (shader_in highp vec3)  // &v_m[%31]
    32x3   %34 = @load_deref (%33) (access=none)
    32     %35 = deref_var &const_temp#1 (function_temp int)
    32     %36 = @load_deref (%35) (access=none)
    32     %37 = deref_var &u (uniform highp mat3)
    32     %38 = deref_array &(*%37)[%36] (uniform highp vec3)  // &u[%36]
    32x3   %39 = @load_deref (%38) (access=none)
    32x3   %40 = fadd %34, %39
                 @store_deref (%29, %40) (wrmask=xyz, access=none)
    32     %41 = deref_var &const_temp#2 (function_temp int)
    32     %42 = @load_deref (%41) (access=none)
    32     %43 = deref_var &flattening_tmp (function_temp mat3)
    32     %44 = deref_array &(*%43)[%42] (function_temp vec3)  // &flattening_tmp[%42]
    32     %45 = deref_var &const_temp#3 (function_temp int)
    32     %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &v_m (shader_in highp mat3)
    32     %48 = deref_array &(*%47)[%46] (shader_in highp vec3)  // &v_m[%46]
    32x3   %49 = @load_deref (%48) (access=none)
    32     %50 = deref_var &const_temp#4 (function_temp int)
    32     %51 = @load_deref (%50) (access=none)
    32     %52 = deref_var &u (uniform highp mat3)
    32     %53 = deref_array &(*%52)[%51] (uniform highp vec3)  // &u[%51]
    32x3   %54 = @load_deref (%53) (access=none)
    32x3   %55 = fadd %49, %54
                 @store_deref (%44, %55) (wrmask=xyz, access=none)
    32     %56 = deref_var &const_temp#5 (function_temp int)
    32     %57 = @load_deref (%56) (access=none)
    32     %58 = deref_var &flattening_tmp (function_temp mat3)
    32     %59 = deref_array &(*%58)[%57] (function_temp vec3)  // &flattening_tmp[%57]
    32     %60 = deref_var &const_temp#6 (function_temp int)
    32     %61 = @load_deref (%60) (access=none)
    32     %62 = deref_var &v_m (shader_in highp mat3)
    32     %63 = deref_array &(*%62)[%61] (shader_in highp vec3)  // &v_m[%61]
    32x3   %64 = @load_deref (%63) (access=none)
    32     %65 = deref_var &const_temp#7 (function_temp int)
    32     %66 = @load_deref (%65) (access=none)
    32     %67 = deref_var &u (uniform highp mat3)
    32     %68 = deref_array &(*%67)[%66] (uniform highp vec3)  // &u[%66]
    32x3   %69 = @load_deref (%68) (access=none)
    32x3   %70 = fadd %64, %69
                 @store_deref (%59, %70) (wrmask=xyz, access=none)
    32     %71 = deref_var &r (function_temp highp mat3)
    32     %72 = deref_var &flattening_tmp (function_temp mat3)
    32     %73 = load_const (0x00000000 = 0.000000)
    32     %74 = deref_array &(*%72)[0] (function_temp vec3)  // &flattening_tmp[0]
    32     %75 = load_const (0x00000000 = 0.000000)
    32     %76 = deref_array &(*%71)[0] (function_temp highp vec3)  // &r[0]
    32x3   %77 = @load_deref (%74) (access=none)
                 @store_deref (%76, %77) (wrmask=xyz, access=none)
    32     %78 = load_const (0x00000001 = 0.000000)
    32     %79 = deref_array &(*%72)[1] (function_temp vec3)  // &flattening_tmp[1]
    32     %80 = load_const (0x00000001 = 0.000000)
    32     %81 = deref_array &(*%71)[1] (function_temp highp vec3)  // &r[1]
    32x3   %82 = @load_deref (%79) (access=none)
                 @store_deref (%81, %82) (wrmask=xyz, access=none)
    32     %83 = load_const (0x00000002 = 0.000000)
    32     %84 = deref_array &(*%72)[2] (function_temp vec3)  // &flattening_tmp[2]
    32     %85 = load_const (0x00000002 = 0.000000)
    32     %86 = deref_array &(*%71)[2] (function_temp highp vec3)  // &r[2]
    32x3   %87 = @load_deref (%84) (access=none)
                 @store_deref (%86, %87) (wrmask=xyz, access=none)
    32     %88 = deref_var &vec_ctor (function_temp highp vec4)
    32     %89 = deref_var &const_temp#8 (function_temp float)
    32     %90 = @load_deref (%89) (access=none)
    32x4   %91 = mov %90.xxxx
                 @store_deref (%88, %91) (wrmask=w, access=none)
    32     %92 = deref_var &vec_ctor (function_temp highp vec4)
    32     %93 = deref_var &const_temp#9 (function_temp int)
    32     %94 = @load_deref (%93) (access=none)
    32     %95 = deref_var &r (function_temp highp mat3)
    32     %96 = deref_array &(*%95)[%94] (function_temp highp vec3)  // &r[%94]
    32x3   %97 = @load_deref (%96) (access=none)
    32     %98 = deref_var &const_temp#10 (function_temp int)
    32     %99 = @load_deref (%98) (access=none)
    32    %100 = deref_var &r (function_temp highp mat3)
    32    %101 = deref_array &(*%100)[%99] (function_temp highp vec3)  // &r[%99]
    32x3  %102 = @load_deref (%101) (access=none)
    32x3  %103 = fadd %97, %102
    32    %104 = deref_var &const_temp#11 (function_temp int)
    32    %105 = @load_deref (%104) (access=none)
    32    %106 = deref_var &r (function_temp highp mat3)
    32    %107 = deref_array &(*%106)[%105] (function_temp highp vec3)  // &r[%105]
    32x3  %108 = @load_deref (%107) (access=none)
    32x3  %109 = fadd %103, %108
    32x4  %110 = mov %109.xyzx
                 @store_deref (%92, %110) (wrmask=xyz, access=none)
    32    %111 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %112 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %113 = @load_deref (%112) (access=none)
                 @store_deref (%111, %113) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}

",
    },
    Case {
        /* A division by a scalar uniform (read again per column), a compound assignment of a product by a literal (`mat_op_to_vec`) nested in a sum (two `flattening_tmp`s, the inner one first), a negated column. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mat2 v_m; uniform float s; void main() { mat2 r = v_m / s; r += v_m * 2.0; gl_FragColor = vec4(r[0] - r[1], -r[1]); }",
        partner: "attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        mesa: "\
impl main {
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000001)
                 @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000001)
                 @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#4 (function_temp float)
    32      %9 = load_const (0x40000000 = 2.000000)
                 @store_deref (%8, %9 (2.000000)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#5 (function_temp int)
    32     %11 = load_const (0x00000000)
                 @store_deref (%10, %11 (0x0)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#6 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#7 (function_temp int)
    32     %15 = load_const (0x00000001)
                 @store_deref (%14, %15 (0x1)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#8 (function_temp int)
    32     %17 = load_const (0x00000001)
                 @store_deref (%16, %17 (0x1)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#10 (function_temp int)
    32     %19 = load_const (0x00000000)
                 @store_deref (%18, %19 (0x0)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#11 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#12 (function_temp int)
    32     %23 = load_const (0x00000000)
                 @store_deref (%22, %23 (0x0)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp#13 (function_temp int)
    32     %25 = load_const (0x00000001)
                 @store_deref (%24, %25 (0x1)) (wrmask=x, access=none)
    32     %26 = deref_var &const_temp#14 (function_temp int)
    32     %27 = load_const (0x00000001)
                 @store_deref (%26, %27 (0x1)) (wrmask=x, access=none)
    32     %28 = deref_var &const_temp#15 (function_temp int)
    32     %29 = load_const (0x00000001)
                 @store_deref (%28, %29 (0x1)) (wrmask=x, access=none)
    32     %30 = deref_var &const_temp#16 (function_temp int)
    32     %31 = load_const (0x00000000)
                 @store_deref (%30, %31 (0x0)) (wrmask=x, access=none)
    32     %32 = deref_var &const_temp#17 (function_temp int)
    32     %33 = load_const (0x00000001)
                 @store_deref (%32, %33 (0x1)) (wrmask=x, access=none)
    32     %34 = deref_var &const_temp#18 (function_temp int)
    32     %35 = load_const (0x00000001)
                 @store_deref (%34, %35 (0x1)) (wrmask=x, access=none)
    32     %36 = deref_var &const_temp (function_temp int)
    32     %37 = @load_deref (%36) (access=none)
    32     %38 = deref_var &flattening_tmp (function_temp mat2)
    32     %39 = deref_array &(*%38)[%37] (function_temp vec2)  // &flattening_tmp[%37]
    32     %40 = deref_var &const_temp#0 (function_temp int)
    32     %41 = @load_deref (%40) (access=none)
    32     %42 = deref_var &v_m (shader_in highp mat2)
    32     %43 = deref_array &(*%42)[%41] (shader_in highp vec2)  // &v_m[%41]
    32x2   %44 = @load_deref (%43) (access=none)
    32     %45 = deref_var &s (uniform highp float)
    32     %46 = @load_deref (%45) (access=none)
    32x2   %47 = fdiv %44, %46.xx
                 @store_deref (%39, %47) (wrmask=xy, access=none)
    32     %48 = deref_var &const_temp#1 (function_temp int)
    32     %49 = @load_deref (%48) (access=none)
    32     %50 = deref_var &flattening_tmp (function_temp mat2)
    32     %51 = deref_array &(*%50)[%49] (function_temp vec2)  // &flattening_tmp[%49]
    32     %52 = deref_var &const_temp#2 (function_temp int)
    32     %53 = @load_deref (%52) (access=none)
    32     %54 = deref_var &v_m (shader_in highp mat2)
    32     %55 = deref_array &(*%54)[%53] (shader_in highp vec2)  // &v_m[%53]
    32x2   %56 = @load_deref (%55) (access=none)
    32     %57 = deref_var &s (uniform highp float)
    32     %58 = @load_deref (%57) (access=none)
    32x2   %59 = fdiv %56, %58.xx
                 @store_deref (%51, %59) (wrmask=xy, access=none)
    32     %60 = deref_var &r (function_temp highp mat2)
    32     %61 = deref_var &flattening_tmp (function_temp mat2)
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%61)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%60)[0] (function_temp highp vec2)  // &r[0]
    32x2   %66 = @load_deref (%63) (access=none)
                 @store_deref (%65, %66) (wrmask=xy, access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%61)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%60)[1] (function_temp highp vec2)  // &r[1]
    32x2   %71 = @load_deref (%68) (access=none)
                 @store_deref (%70, %71) (wrmask=xy, access=none)
    32     %72 = deref_var &mat_op_to_vec (function_temp float)
    32     %73 = deref_var &const_temp#4 (function_temp float)
    32     %74 = @load_deref (%73) (access=none)
                 @store_deref (%72, %74) (wrmask=x, access=none)
    32     %75 = deref_var &const_temp#5 (function_temp int)
    32     %76 = @load_deref (%75) (access=none)
    32     %77 = deref_var &flattening_tmp#3 (function_temp mat2)
    32     %78 = deref_array &(*%77)[%76] (function_temp vec2)  // &flattening_tmp#3[%76]
    32     %79 = deref_var &const_temp#6 (function_temp int)
    32     %80 = @load_deref (%79) (access=none)
    32     %81 = deref_var &v_m (shader_in highp mat2)
    32     %82 = deref_array &(*%81)[%80] (shader_in highp vec2)  // &v_m[%80]
    32x2   %83 = @load_deref (%82) (access=none)
    32     %84 = deref_var &mat_op_to_vec (function_temp float)
    32     %85 = @load_deref (%84) (access=none)
    32x2   %86 = fmul %83, %85.xx
                 @store_deref (%78, %86) (wrmask=xy, access=none)
    32     %87 = deref_var &const_temp#7 (function_temp int)
    32     %88 = @load_deref (%87) (access=none)
    32     %89 = deref_var &flattening_tmp#3 (function_temp mat2)
    32     %90 = deref_array &(*%89)[%88] (function_temp vec2)  // &flattening_tmp#3[%88]
    32     %91 = deref_var &const_temp#8 (function_temp int)
    32     %92 = @load_deref (%91) (access=none)
    32     %93 = deref_var &v_m (shader_in highp mat2)
    32     %94 = deref_array &(*%93)[%92] (shader_in highp vec2)  // &v_m[%92]
    32x2   %95 = @load_deref (%94) (access=none)
    32     %96 = deref_var &mat_op_to_vec (function_temp float)
    32     %97 = @load_deref (%96) (access=none)
    32x2   %98 = fmul %95, %97.xx
                 @store_deref (%90, %98) (wrmask=xy, access=none)
    32     %99 = deref_var &const_temp#10 (function_temp int)
    32    %100 = @load_deref (%99) (access=none)
    32    %101 = deref_var &flattening_tmp#9 (function_temp mat2)
    32    %102 = deref_array &(*%101)[%100] (function_temp vec2)  // &flattening_tmp#9[%100]
    32    %103 = deref_var &const_temp#11 (function_temp int)
    32    %104 = @load_deref (%103) (access=none)
    32    %105 = deref_var &r (function_temp highp mat2)
    32    %106 = deref_array &(*%105)[%104] (function_temp highp vec2)  // &r[%104]
    32x2  %107 = @load_deref (%106) (access=none)
    32    %108 = deref_var &const_temp#12 (function_temp int)
    32    %109 = @load_deref (%108) (access=none)
    32    %110 = deref_var &flattening_tmp#3 (function_temp mat2)
    32    %111 = deref_array &(*%110)[%109] (function_temp vec2)  // &flattening_tmp#3[%109]
    32x2  %112 = @load_deref (%111) (access=none)
    32x2  %113 = fadd %107, %112
                 @store_deref (%102, %113) (wrmask=xy, access=none)
    32    %114 = deref_var &const_temp#13 (function_temp int)
    32    %115 = @load_deref (%114) (access=none)
    32    %116 = deref_var &flattening_tmp#9 (function_temp mat2)
    32    %117 = deref_array &(*%116)[%115] (function_temp vec2)  // &flattening_tmp#9[%115]
    32    %118 = deref_var &const_temp#14 (function_temp int)
    32    %119 = @load_deref (%118) (access=none)
    32    %120 = deref_var &r (function_temp highp mat2)
    32    %121 = deref_array &(*%120)[%119] (function_temp highp vec2)  // &r[%119]
    32x2  %122 = @load_deref (%121) (access=none)
    32    %123 = deref_var &const_temp#15 (function_temp int)
    32    %124 = @load_deref (%123) (access=none)
    32    %125 = deref_var &flattening_tmp#3 (function_temp mat2)
    32    %126 = deref_array &(*%125)[%124] (function_temp vec2)  // &flattening_tmp#3[%124]
    32x2  %127 = @load_deref (%126) (access=none)
    32x2  %128 = fadd %122, %127
                 @store_deref (%117, %128) (wrmask=xy, access=none)
    32    %129 = deref_var &r (function_temp highp mat2)
    32    %130 = deref_var &flattening_tmp#9 (function_temp mat2)
    32    %131 = load_const (0x00000000 = 0.000000)
    32    %132 = deref_array &(*%130)[0] (function_temp vec2)  // &flattening_tmp#9[0]
    32    %133 = load_const (0x00000000 = 0.000000)
    32    %134 = deref_array &(*%129)[0] (function_temp highp vec2)  // &r[0]
    32x2  %135 = @load_deref (%132) (access=none)
                 @store_deref (%134, %135) (wrmask=xy, access=none)
    32    %136 = load_const (0x00000001 = 0.000000)
    32    %137 = deref_array &(*%130)[1] (function_temp vec2)  // &flattening_tmp#9[1]
    32    %138 = load_const (0x00000001 = 0.000000)
    32    %139 = deref_array &(*%129)[1] (function_temp highp vec2)  // &r[1]
    32x2  %140 = @load_deref (%137) (access=none)
                 @store_deref (%139, %140) (wrmask=xy, access=none)
    32    %141 = deref_var &vec_ctor (function_temp highp vec4)
    32    %142 = deref_var &const_temp#16 (function_temp int)
    32    %143 = @load_deref (%142) (access=none)
    32    %144 = deref_var &r (function_temp highp mat2)
    32    %145 = deref_array &(*%144)[%143] (function_temp highp vec2)  // &r[%143]
    32x2  %146 = @load_deref (%145) (access=none)
    32    %147 = deref_var &const_temp#17 (function_temp int)
    32    %148 = @load_deref (%147) (access=none)
    32    %149 = deref_var &r (function_temp highp mat2)
    32    %150 = deref_array &(*%149)[%148] (function_temp highp vec2)  // &r[%148]
    32x2  %151 = @load_deref (%150) (access=none)
    32x2  %152 = fsub %146, %151
    32x4  %153 = mov %152.xyxx
                 @store_deref (%141, %153) (wrmask=xy, access=none)
    32    %154 = deref_var &vec_ctor (function_temp highp vec4)
    32    %155 = deref_var &const_temp#18 (function_temp int)
    32    %156 = @load_deref (%155) (access=none)
    32    %157 = deref_var &r (function_temp highp mat2)
    32    %158 = deref_array &(*%157)[%156] (function_temp highp vec2)  // &r[%156]
    32x2  %159 = @load_deref (%158) (access=none)
    32x2  %160 = fneg %159 // preserve:inf
    32x4  %161 = mov %160.xxxy
                 @store_deref (%154, %161) (wrmask=zw, access=none)
    32    %162 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %163 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %164 = @load_deref (%163) (access=none)
                 @store_deref (%162, %164) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}

",
    },
    Case {
        /* A product of two matrix variables: do_mul_mat_mat, column j the
         * sum of a's columns by the lanes of b's column j, each read again
         * for its term. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mat2 v_m; uniform mat2 u; void main() { mat2 r = v_m * u; gl_FragColor = vec4(r[0], r[1]); }",
        partner: "attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        mesa: "\
impl main {
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000000)
                 @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000001)
                 @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#3 (function_temp int)
    32      %9 = load_const (0x00000000)
                 @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#4 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#5 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#6 (function_temp int)
    32     %15 = load_const (0x00000001)
                 @store_deref (%14, %15 (0x1)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#7 (function_temp int)
    32     %17 = load_const (0x00000001)
                 @store_deref (%16, %17 (0x1)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#8 (function_temp int)
    32     %19 = load_const (0x00000001)
                 @store_deref (%18, %19 (0x1)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#9 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#10 (function_temp int)
    32     %23 = load_const (0x00000001)
                 @store_deref (%22, %23 (0x1)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp (function_temp int)
    32     %25 = @load_deref (%24) (access=none)
    32     %26 = deref_var &flattening_tmp (function_temp mat2)
    32     %27 = deref_array &(*%26)[%25] (function_temp vec2)  // &flattening_tmp[%25]
    32     %28 = deref_var &const_temp#0 (function_temp int)
    32     %29 = @load_deref (%28) (access=none)
    32     %30 = deref_var &v_m (shader_in highp mat2)
    32     %31 = deref_array &(*%30)[%29] (shader_in highp vec2)  // &v_m[%29]
    32x2   %32 = @load_deref (%31) (access=none)
    32     %33 = deref_var &const_temp#1 (function_temp int)
    32     %34 = @load_deref (%33) (access=none)
    32     %35 = deref_var &u (uniform highp mat2)
    32     %36 = deref_array &(*%35)[%34] (uniform highp vec2)  // &u[%34]
    32x2   %37 = @load_deref (%36) (access=none)
    32     %38 = mov %37.x
    32x2   %39 = fmul %32, %38.xx
    32     %40 = deref_var &const_temp#2 (function_temp int)
    32     %41 = @load_deref (%40) (access=none)
    32     %42 = deref_var &v_m (shader_in highp mat2)
    32     %43 = deref_array &(*%42)[%41] (shader_in highp vec2)  // &v_m[%41]
    32x2   %44 = @load_deref (%43) (access=none)
    32     %45 = deref_var &const_temp#3 (function_temp int)
    32     %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &u (uniform highp mat2)
    32     %48 = deref_array &(*%47)[%46] (uniform highp vec2)  // &u[%46]
    32x2   %49 = @load_deref (%48) (access=none)
    32     %50 = mov %49.y
    32x2   %51 = fmul %44, %50.xx
    32x2   %52 = fadd %39, %51
                 @store_deref (%27, %52) (wrmask=xy, access=none)
    32     %53 = deref_var &const_temp#4 (function_temp int)
    32     %54 = @load_deref (%53) (access=none)
    32     %55 = deref_var &flattening_tmp (function_temp mat2)
    32     %56 = deref_array &(*%55)[%54] (function_temp vec2)  // &flattening_tmp[%54]
    32     %57 = deref_var &const_temp#5 (function_temp int)
    32     %58 = @load_deref (%57) (access=none)
    32     %59 = deref_var &v_m (shader_in highp mat2)
    32     %60 = deref_array &(*%59)[%58] (shader_in highp vec2)  // &v_m[%58]
    32x2   %61 = @load_deref (%60) (access=none)
    32     %62 = deref_var &const_temp#6 (function_temp int)
    32     %63 = @load_deref (%62) (access=none)
    32     %64 = deref_var &u (uniform highp mat2)
    32     %65 = deref_array &(*%64)[%63] (uniform highp vec2)  // &u[%63]
    32x2   %66 = @load_deref (%65) (access=none)
    32     %67 = mov %66.x
    32x2   %68 = fmul %61, %67.xx
    32     %69 = deref_var &const_temp#7 (function_temp int)
    32     %70 = @load_deref (%69) (access=none)
    32     %71 = deref_var &v_m (shader_in highp mat2)
    32     %72 = deref_array &(*%71)[%70] (shader_in highp vec2)  // &v_m[%70]
    32x2   %73 = @load_deref (%72) (access=none)
    32     %74 = deref_var &const_temp#8 (function_temp int)
    32     %75 = @load_deref (%74) (access=none)
    32     %76 = deref_var &u (uniform highp mat2)
    32     %77 = deref_array &(*%76)[%75] (uniform highp vec2)  // &u[%75]
    32x2   %78 = @load_deref (%77) (access=none)
    32     %79 = mov %78.y
    32x2   %80 = fmul %73, %79.xx
    32x2   %81 = fadd %68, %80
                 @store_deref (%56, %81) (wrmask=xy, access=none)
    32     %82 = deref_var &r (function_temp highp mat2)
    32     %83 = deref_var &flattening_tmp (function_temp mat2)
    32     %84 = load_const (0x00000000 = 0.000000)
    32     %85 = deref_array &(*%83)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %86 = load_const (0x00000000 = 0.000000)
    32     %87 = deref_array &(*%82)[0] (function_temp highp vec2)  // &r[0]
    32x2   %88 = @load_deref (%85) (access=none)
                 @store_deref (%87, %88) (wrmask=xy, access=none)
    32     %89 = load_const (0x00000001 = 0.000000)
    32     %90 = deref_array &(*%83)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %91 = load_const (0x00000001 = 0.000000)
    32     %92 = deref_array &(*%82)[1] (function_temp highp vec2)  // &r[1]
    32x2   %93 = @load_deref (%90) (access=none)
                 @store_deref (%92, %93) (wrmask=xy, access=none)
    32     %94 = deref_var &vec_ctor (function_temp highp vec4)
    32     %95 = deref_var &const_temp#9 (function_temp int)
    32     %96 = @load_deref (%95) (access=none)
    32     %97 = deref_var &r (function_temp highp mat2)
    32     %98 = deref_array &(*%97)[%96] (function_temp highp vec2)  // &r[%96]
    32x2   %99 = @load_deref (%98) (access=none)
    32x4  %100 = mov %99.xyxx
                 @store_deref (%94, %100) (wrmask=xy, access=none)
    32    %101 = deref_var &vec_ctor (function_temp highp vec4)
    32    %102 = deref_var &const_temp#10 (function_temp int)
    32    %103 = @load_deref (%102) (access=none)
    32    %104 = deref_var &r (function_temp highp mat2)
    32    %105 = deref_array &(*%104)[%103] (function_temp highp vec2)  // &r[%103]
    32x2  %106 = @load_deref (%105) (access=none)
    32x4  %107 = mov %106.xxxy
                 @store_deref (%101, %107) (wrmask=zw, access=none)
    32    %108 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %109 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %110 = @load_deref (%109) (access=none)
                 @store_deref (%108, %110) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}

",
    },
    Case {
        /* `(m * n) * v`, which GLSL's opt_algebraic makes `m * (n * v)`:
         * the inner product flattened first, the outer one reading its
         * flattening_tmp for each term. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; uniform mat4 u_m; void main() { gl_Position = (u_m * u_m) * a; }",
        partner: "precision highp float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000003)
                @store_deref (%6, %7 (0x3)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000000)
                @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#5 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp#6 (function_temp int)
    32    %13 = load_const (0x00000002)
                @store_deref (%12, %13 (0x2)) (wrmask=x, access=none)
    32    %14 = deref_var &const_temp#7 (function_temp int)
    32    %15 = load_const (0x00000003)
                @store_deref (%14, %15 (0x3)) (wrmask=x, access=none)
    32    %16 = deref_var &flattening_tmp (function_temp vec4)
    32    %17 = deref_var &const_temp (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
    32    %19 = deref_var &u_m (uniform highp mat4)
    32    %20 = deref_array &(*%19)[%18] (uniform highp vec4)  // &u_m[%18]
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &a (shader_in highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = mov %23.x
    32x4  %25 = fmul %21, %24.xxxx
    32    %26 = deref_var &const_temp#0 (function_temp int)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &u_m (uniform highp mat4)
    32    %29 = deref_array &(*%28)[%27] (uniform highp vec4)  // &u_m[%27]
    32x4  %30 = @load_deref (%29) (access=none)
    32    %31 = deref_var &a (shader_in highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = mov %32.y
    32x4  %34 = fmul %30, %33.xxxx
    32x4  %35 = fadd %25, %34
    32    %36 = deref_var &const_temp#1 (function_temp int)
    32    %37 = @load_deref (%36) (access=none)
    32    %38 = deref_var &u_m (uniform highp mat4)
    32    %39 = deref_array &(*%38)[%37] (uniform highp vec4)  // &u_m[%37]
    32x4  %40 = @load_deref (%39) (access=none)
    32    %41 = deref_var &a (shader_in highp vec4)
    32x4  %42 = @load_deref (%41) (access=none)
    32    %43 = mov %42.z
    32x4  %44 = fmul %40, %43.xxxx
    32x4  %45 = fadd %35, %44
    32    %46 = deref_var &const_temp#2 (function_temp int)
    32    %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &u_m (uniform highp mat4)
    32    %49 = deref_array &(*%48)[%47] (uniform highp vec4)  // &u_m[%47]
    32x4  %50 = @load_deref (%49) (access=none)
    32    %51 = deref_var &a (shader_in highp vec4)
    32x4  %52 = @load_deref (%51) (access=none)
    32    %53 = mov %52.w
    32x4  %54 = fmul %50, %53.xxxx
    32x4  %55 = fadd %45, %54
                @store_deref (%16, %55) (wrmask=xyzw, access=none)
    32    %56 = deref_var &flattening_tmp#3 (function_temp vec4)
    32    %57 = deref_var &const_temp#4 (function_temp int)
    32    %58 = @load_deref (%57) (access=none)
    32    %59 = deref_var &u_m (uniform highp mat4)
    32    %60 = deref_array &(*%59)[%58] (uniform highp vec4)  // &u_m[%58]
    32x4  %61 = @load_deref (%60) (access=none)
    32    %62 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %63 = @load_deref (%62) (access=none)
    32    %64 = mov %63.x
    32x4  %65 = fmul %61, %64.xxxx
    32    %66 = deref_var &const_temp#5 (function_temp int)
    32    %67 = @load_deref (%66) (access=none)
    32    %68 = deref_var &u_m (uniform highp mat4)
    32    %69 = deref_array &(*%68)[%67] (uniform highp vec4)  // &u_m[%67]
    32x4  %70 = @load_deref (%69) (access=none)
    32    %71 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %72 = @load_deref (%71) (access=none)
    32    %73 = mov %72.y
    32x4  %74 = fmul %70, %73.xxxx
    32x4  %75 = fadd %65, %74
    32    %76 = deref_var &const_temp#6 (function_temp int)
    32    %77 = @load_deref (%76) (access=none)
    32    %78 = deref_var &u_m (uniform highp mat4)
    32    %79 = deref_array &(*%78)[%77] (uniform highp vec4)  // &u_m[%77]
    32x4  %80 = @load_deref (%79) (access=none)
    32    %81 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %82 = @load_deref (%81) (access=none)
    32    %83 = mov %82.z
    32x4  %84 = fmul %80, %83.xxxx
    32x4  %85 = fadd %75, %84
    32    %86 = deref_var &const_temp#7 (function_temp int)
    32    %87 = @load_deref (%86) (access=none)
    32    %88 = deref_var &u_m (uniform highp mat4)
    32    %89 = deref_array &(*%88)[%87] (uniform highp vec4)  // &u_m[%87]
    32x4  %90 = @load_deref (%89) (access=none)
    32    %91 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %92 = @load_deref (%91) (access=none)
    32    %93 = mov %92.w
    32x4  %94 = fmul %90, %93.xxxx
    32x4  %95 = fadd %85, %94
                @store_deref (%56, %95) (wrmask=xyzw, access=none)
    32    %96 = deref_var &gl_Position (shader_out highp vec4)
    32    %97 = deref_var &flattening_tmp#3 (function_temp vec4)
    32x4  %98 = @load_deref (%97) (access=none)
                @store_deref (%96, %98) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

",
    },
    Case {
        /* `v[k]` is vector_extract (a matrix local's column, a matrix
         * uniform's column, a vector uniform), `v.y` a swizzle. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mat2 v_m; uniform mat2 u; uniform vec3 w; void main() { mat2 r = v_m + u; gl_FragColor = vec4(r[0][1], r[1].y, u[1][0], w[2]); }",
        partner: "attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        mesa: "\
impl main {
    block b0:    // preds:
    32      %0 = deref_var &const_temp (function_temp int)
    32      %1 = load_const (0x00000000)
                 @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32      %2 = deref_var &const_temp#0 (function_temp int)
    32      %3 = load_const (0x00000000)
                 @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32      %4 = deref_var &const_temp#1 (function_temp int)
    32      %5 = load_const (0x00000000)
                 @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32      %6 = deref_var &const_temp#2 (function_temp int)
    32      %7 = load_const (0x00000001)
                 @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32      %8 = deref_var &const_temp#3 (function_temp int)
    32      %9 = load_const (0x00000001)
                 @store_deref (%8, %9 (0x1)) (wrmask=x, access=none)
    32     %10 = deref_var &const_temp#4 (function_temp int)
    32     %11 = load_const (0x00000001)
                 @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32     %12 = deref_var &const_temp#5 (function_temp int)
    32     %13 = load_const (0x00000000)
                 @store_deref (%12, %13 (0x0)) (wrmask=x, access=none)
    32     %14 = deref_var &const_temp#6 (function_temp int)
    32     %15 = load_const (0x00000001)
                 @store_deref (%14, %15 (0x1)) (wrmask=x, access=none)
    32     %16 = deref_var &const_temp#7 (function_temp int)
    32     %17 = load_const (0x00000001)
                 @store_deref (%16, %17 (0x1)) (wrmask=x, access=none)
    32     %18 = deref_var &const_temp#8 (function_temp int)
    32     %19 = load_const (0x00000001)
                 @store_deref (%18, %19 (0x1)) (wrmask=x, access=none)
    32     %20 = deref_var &const_temp#9 (function_temp int)
    32     %21 = load_const (0x00000000)
                 @store_deref (%20, %21 (0x0)) (wrmask=x, access=none)
    32     %22 = deref_var &const_temp#10 (function_temp int)
    32     %23 = load_const (0x00000002)
                 @store_deref (%22, %23 (0x2)) (wrmask=x, access=none)
    32     %24 = deref_var &const_temp (function_temp int)
    32     %25 = @load_deref (%24) (access=none)
    32     %26 = deref_var &flattening_tmp (function_temp mat2)
    32     %27 = deref_array &(*%26)[%25] (function_temp vec2)  // &flattening_tmp[%25]
    32     %28 = deref_var &const_temp#0 (function_temp int)
    32     %29 = @load_deref (%28) (access=none)
    32     %30 = deref_var &v_m (shader_in highp mat2)
    32     %31 = deref_array &(*%30)[%29] (shader_in highp vec2)  // &v_m[%29]
    32x2   %32 = @load_deref (%31) (access=none)
    32     %33 = deref_var &const_temp#1 (function_temp int)
    32     %34 = @load_deref (%33) (access=none)
    32     %35 = deref_var &u (uniform highp mat2)
    32     %36 = deref_array &(*%35)[%34] (uniform highp vec2)  // &u[%34]
    32x2   %37 = @load_deref (%36) (access=none)
    32x2   %38 = fadd %32, %37
                 @store_deref (%27, %38) (wrmask=xy, access=none)
    32     %39 = deref_var &const_temp#2 (function_temp int)
    32     %40 = @load_deref (%39) (access=none)
    32     %41 = deref_var &flattening_tmp (function_temp mat2)
    32     %42 = deref_array &(*%41)[%40] (function_temp vec2)  // &flattening_tmp[%40]
    32     %43 = deref_var &const_temp#3 (function_temp int)
    32     %44 = @load_deref (%43) (access=none)
    32     %45 = deref_var &v_m (shader_in highp mat2)
    32     %46 = deref_array &(*%45)[%44] (shader_in highp vec2)  // &v_m[%44]
    32x2   %47 = @load_deref (%46) (access=none)
    32     %48 = deref_var &const_temp#4 (function_temp int)
    32     %49 = @load_deref (%48) (access=none)
    32     %50 = deref_var &u (uniform highp mat2)
    32     %51 = deref_array &(*%50)[%49] (uniform highp vec2)  // &u[%49]
    32x2   %52 = @load_deref (%51) (access=none)
    32x2   %53 = fadd %47, %52
                 @store_deref (%42, %53) (wrmask=xy, access=none)
    32     %54 = deref_var &r (function_temp highp mat2)
    32     %55 = deref_var &flattening_tmp (function_temp mat2)
    32     %56 = load_const (0x00000000 = 0.000000)
    32     %57 = deref_array &(*%55)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %58 = load_const (0x00000000 = 0.000000)
    32     %59 = deref_array &(*%54)[0] (function_temp highp vec2)  // &r[0]
    32x2   %60 = @load_deref (%57) (access=none)
                 @store_deref (%59, %60) (wrmask=xy, access=none)
    32     %61 = load_const (0x00000001 = 0.000000)
    32     %62 = deref_array &(*%55)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %63 = load_const (0x00000001 = 0.000000)
    32     %64 = deref_array &(*%54)[1] (function_temp highp vec2)  // &r[1]
    32x2   %65 = @load_deref (%62) (access=none)
                 @store_deref (%64, %65) (wrmask=xy, access=none)
    32     %66 = deref_var &vec_ctor (function_temp highp vec4)
    32     %67 = deref_var &const_temp#5 (function_temp int)
    32     %68 = @load_deref (%67) (access=none)
    32     %69 = deref_var &r (function_temp highp mat2)
    32     %70 = deref_array &(*%69)[%68] (function_temp highp vec2)  // &r[%68]
    32x2   %71 = @load_deref (%70) (access=none)
    32     %72 = deref_var &const_temp#6 (function_temp int)
    32     %73 = @load_deref (%72) (access=none)
    32     %74 = mov %71.x
    32     %75 = mov %71.y
    32     %76 = load_const (0x00000001)
    1      %77 = ilt %73, %76 (0x1)
    32     %78 = bcsel %77, %74, %75
    32x4   %79 = mov %78.xxxx
                 @store_deref (%66, %79) (wrmask=x, access=none)
    32     %80 = deref_var &vec_ctor (function_temp highp vec4)
    32     %81 = deref_var &const_temp#7 (function_temp int)
    32     %82 = @load_deref (%81) (access=none)
    32     %83 = deref_var &r (function_temp highp mat2)
    32     %84 = deref_array &(*%83)[%82] (function_temp highp vec2)  // &r[%82]
    32x2   %85 = @load_deref (%84) (access=none)
    32     %86 = mov %85.y
    32x4   %87 = mov %86.xxxx
                 @store_deref (%80, %87) (wrmask=y, access=none)
    32     %88 = deref_var &vec_ctor (function_temp highp vec4)
    32     %89 = deref_var &const_temp#8 (function_temp int)
    32     %90 = @load_deref (%89) (access=none)
    32     %91 = deref_var &u (uniform highp mat2)
    32     %92 = deref_array &(*%91)[%90] (uniform highp vec2)  // &u[%90]
    32x2   %93 = @load_deref (%92) (access=none)
    32     %94 = deref_var &const_temp#9 (function_temp int)
    32     %95 = @load_deref (%94) (access=none)
    32     %96 = mov %93.x
    32     %97 = mov %93.y
    32     %98 = load_const (0x00000001)
    1      %99 = ilt %95, %98 (0x1)
    32    %100 = bcsel %99, %96, %97
    32x4  %101 = mov %100.xxxx
                 @store_deref (%88, %101) (wrmask=z, access=none)
    32    %102 = deref_var &vec_ctor (function_temp highp vec4)
    32    %103 = deref_var &w (uniform highp vec3)
    32x3  %104 = @load_deref (%103) (access=none)
    32    %105 = deref_var &const_temp#10 (function_temp int)
    32    %106 = @load_deref (%105) (access=none)
    32    %107 = mov %104.x
    32    %108 = mov %104.y
    32    %109 = mov %104.z
    32    %110 = load_const (0x00000002)
    1     %111 = ilt %106, %110 (0x2)
    32    %112 = bcsel %111, %108, %109
    32    %113 = load_const (0x00000001)
    1     %114 = ilt %106, %113 (0x1)
    32    %115 = bcsel %114, %107, %112
    32x4  %116 = mov %115.xxxx
                 @store_deref (%102, %116) (wrmask=w, access=none)
    32    %117 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %118 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %119 = @load_deref (%118) (access=none)
                 @store_deref (%117, %119) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}

",
    },
    Case {
        /* An output written in part and read back: the front end holds it
         * in a local of its name and copies it out at the end of main;
         * GLSL stores and loads the output variable itself. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform vec4 u; varying vec4 v; varying vec3 e; void main() { gl_Position = a_pos; v = a_pos * u; v.w = u.x; e = -v.xyz; }",
        partner: "precision highp float; varying vec4 v; varying vec3 e; void main() { gl_FragColor = v + e.xyzx; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &v (shader_out highp vec4)
    32     %4 = deref_var &a_pos (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fmul %5, %7
                @store_deref (%3, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &v (shader_out highp vec4)
    32    %10 = deref_var &u (uniform highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.x
    32x4  %13 = mov %12.xxxx
    32    %14 = mov %13.w
    32x4  %15 = mov %14.xxxx
                @store_deref (%9, %15) (wrmask=w, access=none)
    32    %16 = deref_var &e (shader_out highp vec3)
    32    %17 = deref_var &v (shader_out highp vec4)
    32x4  %18 = @load_deref (%17) (access=none)
    32x3  %19 = mov %18.xyz
    32x3  %20 = fneg %19 // preserve:inf
                @store_deref (%16, %20) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}

",
    },
    Case {
        /* A product of two products whose inner matrix is declared after
         * the outer one: the uniforms in the source's order. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform mat4 u_p; uniform mat4 u_v; void main() { gl_Position = u_p * u_v * a; }",
        partner: "precision highp float; void main() { gl_FragColor = vec4(1.0); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000003)
                @store_deref (%6, %7 (0x3)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000000)
                @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#5 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp#6 (function_temp int)
    32    %13 = load_const (0x00000002)
                @store_deref (%12, %13 (0x2)) (wrmask=x, access=none)
    32    %14 = deref_var &const_temp#7 (function_temp int)
    32    %15 = load_const (0x00000003)
                @store_deref (%14, %15 (0x3)) (wrmask=x, access=none)
    32    %16 = deref_var &flattening_tmp (function_temp vec4)
    32    %17 = deref_var &const_temp (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
    32    %19 = deref_var &u_v (uniform highp mat4)
    32    %20 = deref_array &(*%19)[%18] (uniform highp vec4)  // &u_v[%18]
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = deref_var &a (shader_in highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = mov %23.x
    32x4  %25 = fmul %21, %24.xxxx
    32    %26 = deref_var &const_temp#0 (function_temp int)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &u_v (uniform highp mat4)
    32    %29 = deref_array &(*%28)[%27] (uniform highp vec4)  // &u_v[%27]
    32x4  %30 = @load_deref (%29) (access=none)
    32    %31 = deref_var &a (shader_in highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = mov %32.y
    32x4  %34 = fmul %30, %33.xxxx
    32x4  %35 = fadd %25, %34
    32    %36 = deref_var &const_temp#1 (function_temp int)
    32    %37 = @load_deref (%36) (access=none)
    32    %38 = deref_var &u_v (uniform highp mat4)
    32    %39 = deref_array &(*%38)[%37] (uniform highp vec4)  // &u_v[%37]
    32x4  %40 = @load_deref (%39) (access=none)
    32    %41 = deref_var &a (shader_in highp vec4)
    32x4  %42 = @load_deref (%41) (access=none)
    32    %43 = mov %42.z
    32x4  %44 = fmul %40, %43.xxxx
    32x4  %45 = fadd %35, %44
    32    %46 = deref_var &const_temp#2 (function_temp int)
    32    %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &u_v (uniform highp mat4)
    32    %49 = deref_array &(*%48)[%47] (uniform highp vec4)  // &u_v[%47]
    32x4  %50 = @load_deref (%49) (access=none)
    32    %51 = deref_var &a (shader_in highp vec4)
    32x4  %52 = @load_deref (%51) (access=none)
    32    %53 = mov %52.w
    32x4  %54 = fmul %50, %53.xxxx
    32x4  %55 = fadd %45, %54
                @store_deref (%16, %55) (wrmask=xyzw, access=none)
    32    %56 = deref_var &flattening_tmp#3 (function_temp vec4)
    32    %57 = deref_var &const_temp#4 (function_temp int)
    32    %58 = @load_deref (%57) (access=none)
    32    %59 = deref_var &u_p (uniform highp mat4)
    32    %60 = deref_array &(*%59)[%58] (uniform highp vec4)  // &u_p[%58]
    32x4  %61 = @load_deref (%60) (access=none)
    32    %62 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %63 = @load_deref (%62) (access=none)
    32    %64 = mov %63.x
    32x4  %65 = fmul %61, %64.xxxx
    32    %66 = deref_var &const_temp#5 (function_temp int)
    32    %67 = @load_deref (%66) (access=none)
    32    %68 = deref_var &u_p (uniform highp mat4)
    32    %69 = deref_array &(*%68)[%67] (uniform highp vec4)  // &u_p[%67]
    32x4  %70 = @load_deref (%69) (access=none)
    32    %71 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %72 = @load_deref (%71) (access=none)
    32    %73 = mov %72.y
    32x4  %74 = fmul %70, %73.xxxx
    32x4  %75 = fadd %65, %74
    32    %76 = deref_var &const_temp#6 (function_temp int)
    32    %77 = @load_deref (%76) (access=none)
    32    %78 = deref_var &u_p (uniform highp mat4)
    32    %79 = deref_array &(*%78)[%77] (uniform highp vec4)  // &u_p[%77]
    32x4  %80 = @load_deref (%79) (access=none)
    32    %81 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %82 = @load_deref (%81) (access=none)
    32    %83 = mov %82.z
    32x4  %84 = fmul %80, %83.xxxx
    32x4  %85 = fadd %75, %84
    32    %86 = deref_var &const_temp#7 (function_temp int)
    32    %87 = @load_deref (%86) (access=none)
    32    %88 = deref_var &u_p (uniform highp mat4)
    32    %89 = deref_array &(*%88)[%87] (uniform highp vec4)  // &u_p[%87]
    32x4  %90 = @load_deref (%89) (access=none)
    32    %91 = deref_var &flattening_tmp (function_temp vec4)
    32x4  %92 = @load_deref (%91) (access=none)
    32    %93 = mov %92.w
    32x4  %94 = fmul %90, %93.xxxx
    32x4  %95 = fadd %85, %94
                @store_deref (%56, %95) (wrmask=xyzw, access=none)
    32    %96 = deref_var &gl_Position (shader_out highp vec4)
    32    %97 = deref_var &flattening_tmp#3 (function_temp vec4)
    32x4  %98 = @load_deref (%97) (access=none)
                @store_deref (%96, %98) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

",
    },
    Case {
        /* A matrix local declared with a constructor of two columns read from other matrices (mat_ctor.rs): GLSL's `mat_ctor`, each argument's `mat_ctor_vec` grafted into its column's assignment (`mat_ctor[j] = a`, the index an unsigned `const_temp`), then the copy to the local. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying mat2 v_m; uniform mat2 u; uniform float s; void main() { mat2 r = mat2(v_m[0], u[1]); gl_FragColor = vec4(r[0], r[1]); }",
        partner: "attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m; void main() { gl_Position = a_pos; v_m = a_m; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp uint)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#2 (function_temp uint)
    32     %5 = load_const (0x00000001)
                @store_deref (%4, %5 (0x1)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#3 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000000)
                @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#5 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp (function_temp uint)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &mat_ctor (function_temp highp mat2)
    32    %15 = deref_array &(*%14)[%13] (function_temp highp vec2)  // &mat_ctor[%13]
    32    %16 = deref_var &const_temp#0 (function_temp int)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &v_m (shader_in highp mat2)
    32    %19 = deref_array &(*%18)[%17] (shader_in highp vec2)  // &v_m[%17]
    32x2  %20 = @load_deref (%19) (access=none)
                @store_deref (%15, %20) (wrmask=xy, access=none)
    32    %21 = deref_var &const_temp#2 (function_temp uint)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &mat_ctor (function_temp highp mat2)
    32    %24 = deref_array &(*%23)[%22] (function_temp highp vec2)  // &mat_ctor[%22]
    32    %25 = deref_var &const_temp#3 (function_temp int)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &u (uniform highp mat2)
    32    %28 = deref_array &(*%27)[%26] (uniform highp vec2)  // &u[%26]
    32x2  %29 = @load_deref (%28) (access=none)
                @store_deref (%24, %29) (wrmask=xy, access=none)
    32    %30 = deref_var &r (function_temp highp mat2)
    32    %31 = deref_var &mat_ctor (function_temp highp mat2)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_array &(*%31)[0] (function_temp highp vec2)  // &mat_ctor[0]
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = deref_array &(*%30)[0] (function_temp highp vec2)  // &r[0]
    32x2  %36 = @load_deref (%33) (access=none)
                @store_deref (%35, %36) (wrmask=xy, access=none)
    32    %37 = load_const (0x00000001 = 0.000000)
    32    %38 = deref_array &(*%31)[1] (function_temp highp vec2)  // &mat_ctor[1]
    32    %39 = load_const (0x00000001 = 0.000000)
    32    %40 = deref_array &(*%30)[1] (function_temp highp vec2)  // &r[1]
    32x2  %41 = @load_deref (%38) (access=none)
                @store_deref (%40, %41) (wrmask=xy, access=none)
    32    %42 = deref_var &vec_ctor (function_temp highp vec4)
    32    %43 = deref_var &const_temp#4 (function_temp int)
    32    %44 = @load_deref (%43) (access=none)
    32    %45 = deref_var &r (function_temp highp mat2)
    32    %46 = deref_array &(*%45)[%44] (function_temp highp vec2)  // &r[%44]
    32x2  %47 = @load_deref (%46) (access=none)
    32x4  %48 = mov %47.xyxx
                @store_deref (%42, %48) (wrmask=xy, access=none)
    32    %49 = deref_var &vec_ctor (function_temp highp vec4)
    32    %50 = deref_var &const_temp#5 (function_temp int)
    32    %51 = @load_deref (%50) (access=none)
    32    %52 = deref_var &r (function_temp highp mat2)
    32    %53 = deref_array &(*%52)[%51] (function_temp highp vec2)  // &r[%51]
    32x2  %54 = @load_deref (%53) (access=none)
    32x4  %55 = mov %54.xxxy
                @store_deref (%49, %55) (wrmask=zw, access=none)
    32    %56 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %57 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %58 = @load_deref (%57) (access=none)
                @store_deref (%56, %58) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

",
    },
];

/// The translation of each case is Mesa's NIR before
/// `nir_lower_vars_to_ssa`, line for line after the normalisation.
#[test]
fn matrices_are_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(c.partner)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// A matrix attribute and a matrix varying are one variable of the
/// matrix type, as Mesa's `ssa` print declares them (pair
/// deqp_fclres_mat3_add_hp: `highp mat3 a_mat3 (VERT_ATTRIB_GENERIC1.abcdefghi,
/// 0, 0)`, nir_print.c:1014-1028 naming more than four components from
/// `a`).
#[test]
fn a_matrix_input_or_output_is_one_variable() {
    let (vs, fs) = (CASES[0].src, CASES[1].src);
    let (decls, _) = nir_texts(SHC_STAGE_VERTEX, vs, Some(fs)).expect("translated");
    assert!(
        decls.contains(
            "decl_var shader_in INTERP_MODE_NONE none highp mat3 a_m (VERT_ATTRIB_GENERIC1.abcdefghi, 0, 0)\n"
        ),
        "{decls}"
    );
    assert!(
        decls
            .contains("decl_var shader_out INTERP_MODE_NONE none highp mat3 v_m (VARYING_SLOT_VAR0.abcdefghi, 0, 0)\n"),
        "{decls}"
    );
    let (decls, _) = nir_texts(SHC_STAGE_FRAGMENT, fs, Some(vs)).expect("translated");
    assert!(
        decls.contains("decl_var shader_in INTERP_MODE_NONE none highp mat3 v_m (VARYING_SLOT_VAR0.abcdefghi, 0, 0)\n"),
        "{decls}"
    );
}

/// What the module does not say, or what is not built, is refused by
/// name.
#[test]
fn matrix_shapes_outside_the_rules_are_refused_by_name() {
    let fs = |body: &str| {
        std::format!(
            "precision highp float; varying mat2 v_m; uniform mat2 u; uniform float s; void main() {{ {body} }}"
        )
    };
    let vs =
        "attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m; void main() { gl_Position = a_pos; v_m = a_m; }";
    let cases: &[(&str, &str)] = &[
        ("mat2 r = mat2(v_m[0] * 2.0, u[1]); gl_FragColor = vec4(r[0], r[1]);", "a matrix constructor"),
        ("mat2 r = (v_m + u) * u; gl_FragColor = vec4(r[0], r[1]);", "a matrix product whose operands are not"),
        (
            "mat2 r = v_m * (s + 1.0); gl_FragColor = vec4(r[0], r[1]);",
            "a matrix operation of a scalar that is no variable",
        ),
        ("mat2 r = v_m + u; gl_FragColor = vec4(r[0], 0.0, 0.0);", "a matrix local written once and read once"),
        ("mat2 r = v_m + u; gl_FragColor = vec4(1.0);", "a matrix local never read"),
    ];
    for (body, want) in cases {
        let src = fs(body);
        match nir_text(SHC_STAGE_FRAGMENT, &src, Some(vs)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}

/// The locals refused by name (from_ir/locals.rs).
#[test]
fn locals_outside_the_rules_are_refused_by_name() {
    use super::from_ir_tests::{refused, vs};
    refused(
        SHC_STAGE_VERTEX,
        &vs("mat2 m = mat2(a.xy, a.zw); gl_Position = vec4(m[0], m[1]);"),
        "a matrix constructor",
    );
}
