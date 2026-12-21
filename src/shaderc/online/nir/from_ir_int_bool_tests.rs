// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation's int and bool values (from_ir/int_bool.rs) against
//! Mesa's own NIR, and the shapes it refuses by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, as in from_ir_tests.rs. The other stage was a
//! shader that writes the varyings (a vertex case's: `gl_FragColor = v`).
//! The texts are compared after from_ir_tests.rs's normalisation.

extern crate std;
use std::format;
use std::string::String;

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const CASES: &[Case] = &[
    /* the conversions: an int's negation, `bool()` of a float and of an int (a zero of the operand's width), `int()` of a bool uniform (the uniform read 1-bit) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform bool ub; uniform highp int ui; varying vec4 v; void main(){ int i = -ui; bool b = bool(v.x); bool c = bool(ui); gl_FragColor = vec4(float(i), float(b), float(c), float(int(ub))); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &vec_ctor (function_temp highp vec4)
    32     %1 = deref_var &ui (uniform highp int)
    32     %2 = @load_deref (%1) (access=none)
    32     %3 = ineg %2
    32     %4 = i2f32 %3
    32x4   %5 = mov %4.xxxx
                @store_deref (%0, %5) (wrmask=x, access=none)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &v (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.x
    32    %10 = load_const (0x00000000 = 0.000000)
    1     %11 = fneu %9, %10 (0.000000)
    32    %12 = b2f32 %11
    32x4  %13 = mov %12.xxxx
                @store_deref (%6, %13) (wrmask=y, access=none)
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &ui (uniform highp int)
    32    %16 = @load_deref (%15) (access=none)
    32    %17 = load_const (0x00000000)
    1     %18 = ine %16, %17 (0x0)
    32    %19 = b2f32 %18
    32x4  %20 = mov %19.xxxx
                @store_deref (%14, %20) (wrmask=z, access=none)
    32    %21 = deref_var &vec_ctor (function_temp highp vec4)
    32    %22 = deref_var &ub (uniform bool)
    1     %23 = @load_deref (%22) (access=none)
    32    %24 = b2i32 %23
    32    %25 = i2f32 %24
    32x4  %26 = mov %25.xxxx
                @store_deref (%21, %26) (wrmask=w, access=none)
    32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %28 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %29 = @load_deref (%28) (access=none)
                @store_deref (%27, %29) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* int arithmetic (`isub`), `&&`, `!`, `||` and `^^` of bools, `>=` and `>` (`fge`, `flt` with the right operand first), `==` and `!=` of vectors (`ball_fequal2`, `bany_inequal2`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform bvec2 ub2; uniform ivec2 ui; varying vec4 v; void main(){ int j = ui.x * 3 - ui.y; bool b = ub2.x && !ub2.y || (v.x >= v.y) ^^ (v.z > v.w);  gl_FragColor = vec4(float(j), float(b), float(v.xy == v.zw), float(ivec2(v.xy) != ui)); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000003)
                @store_deref (%0, %1 (0x3)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor#1 (function_temp highp vec4)
    32     %3 = deref_var &ui (uniform highp ivec2)
    32x2   %4 = @load_deref (%3) (access=none)
    32     %5 = mov %4.x
    32     %6 = deref_var &const_temp (function_temp int)
    32     %7 = @load_deref (%6) (access=none)
    32     %8 = imul %5, %7
    32     %9 = deref_var &ui (uniform highp ivec2)
    32x2  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.y
    32    %12 = isub %8, %11
    32    %13 = i2f32 %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%2, %14) (wrmask=x, access=none)
    32    %15 = deref_var &vec_ctor#1 (function_temp highp vec4)
    32    %16 = deref_var &ub2 (uniform bvec2)
    1x2   %17 = @load_deref (%16) (access=none)
    1     %18 = mov %17.x
    32    %19 = deref_var &ub2 (uniform bvec2)
    1x2   %20 = @load_deref (%19) (access=none)
    1     %21 = mov %20.y
    1     %22 = inot %21
    1     %23 = iand %18, %22
    32    %24 = deref_var &v (shader_in highp vec4)
    32x4  %25 = @load_deref (%24) (access=none)
    32    %26 = mov %25.x
    32    %27 = deref_var &v (shader_in highp vec4)
    32x4  %28 = @load_deref (%27) (access=none)
    32    %29 = mov %28.y
    1     %30 = fge %26, %29 // preserve:inf
    32    %31 = deref_var &v (shader_in highp vec4)
    32x4  %32 = @load_deref (%31) (access=none)
    32    %33 = mov %32.w
    32    %34 = deref_var &v (shader_in highp vec4)
    32x4  %35 = @load_deref (%34) (access=none)
    32    %36 = mov %35.z
    1     %37 = flt %33, %36 // preserve:inf
    1     %38 = ixor %30, %37
    1     %39 = ior %23, %38
    32    %40 = b2f32 %39
    32x4  %41 = mov %40.xxxx
                @store_deref (%15, %41) (wrmask=y, access=none)
    32    %42 = deref_var &vec_ctor#1 (function_temp highp vec4)
    32    %43 = deref_var &v (shader_in highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
    32x2  %45 = mov %44.xy
    32    %46 = deref_var &v (shader_in highp vec4)
    32x4  %47 = @load_deref (%46) (access=none)
    32x2  %48 = mov %47.zw
    1     %49 = ball_fequal2 %45, %48 // preserve:inf,nan
    32    %50 = b2f32 %49
    32x4  %51 = mov %50.xxxx
                @store_deref (%42, %51) (wrmask=z, access=none)
    32    %52 = deref_var &vec_ctor#1 (function_temp highp vec4)
    32    %53 = deref_var &v (shader_in highp vec4)
    32x4  %54 = @load_deref (%53) (access=none)
    32x2  %55 = mov %54.xy
    32x2  %56 = f2i32 %55
    32    %57 = deref_var &ui (uniform highp ivec2)
    32x2  %58 = @load_deref (%57) (access=none)
    1     %59 = bany_inequal2 %56, %58
    32    %60 = b2f32 %59
    32x4  %61 = mov %60.xxxx
                @store_deref (%52, %61) (wrmask=w, access=none)
    32    %62 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %63 = deref_var &vec_ctor#1 (function_temp highp vec4)
    32x4  %64 = @load_deref (%63) (access=none)
                @store_deref (%62, %64) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* the bool built-ins: `greaterThan` (`less(b, a)`), `equal`, `any` and `all` (with their constants), `not`, `lessThanEqual` */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; varying vec4 v; void main(){ bvec2 g = greaterThan(v.xy, u.zw); bvec4 e = equal(v, u);  gl_FragColor = vec4(float(g.x), float(any(e)), float(all(not(e))), float(any(lessThanEqual(v.xy * 2.0, u.xy)))); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp bvec4)
    1x4    %1 = load_const (false, false, false, false)
                @store_deref (%0, %1 (false, false, false, false)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp#2 (function_temp bvec4)
    1x4    %3 = load_const (true, true, true, true)
                @store_deref (%2, %3 (true, true, true, true)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &const_temp#3 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
                @store_deref (%4, %5 (2.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#4 (function_temp bvec2)
    1x2    %7 = load_const (false, false)
                @store_deref (%6, %7 (false, false)) (wrmask=xy, access=none)
    32     %8 = deref_var &e (function_temp bvec4)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = deref_var &u (uniform highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    1x4   %13 = feq %10, %12 // preserve:inf,nan
                @store_deref (%8, %13) (wrmask=xyzw, access=none)
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &u (uniform highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32x2  %17 = mov %16.zw
    32    %18 = deref_var &v (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x2  %20 = mov %19.xy
    1x2   %21 = flt %17, %20 // preserve:inf
    1     %22 = mov %21.x
    32    %23 = b2f32 %22
    32x4  %24 = mov %23.xxxx
                @store_deref (%14, %24) (wrmask=x, access=none)
    32    %25 = deref_var &vec_ctor (function_temp highp vec4)
    32    %26 = deref_var &e (function_temp bvec4)
    1x4   %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &const_temp (function_temp bvec4)
    1x4   %29 = @load_deref (%28) (access=none)
    1     %30 = bany_inequal4 %27, %29
    32    %31 = b2f32 %30
    32x4  %32 = mov %31.xxxx
                @store_deref (%25, %32) (wrmask=y, access=none)
    32    %33 = deref_var &vec_ctor (function_temp highp vec4)
    32    %34 = deref_var &e (function_temp bvec4)
    1x4   %35 = @load_deref (%34) (access=none)
    1x4   %36 = inot %35
    32    %37 = deref_var &const_temp#2 (function_temp bvec4)
    1x4   %38 = @load_deref (%37) (access=none)
    1     %39 = ball_iequal4 %36, %38
    32    %40 = b2f32 %39
    32x4  %41 = mov %40.xxxx
                @store_deref (%33, %41) (wrmask=z, access=none)
    32    %42 = deref_var &vec_ctor (function_temp highp vec4)
    32    %43 = deref_var &u (uniform highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
    32x2  %45 = mov %44.xy
    32    %46 = deref_var &v (shader_in highp vec4)
    32x4  %47 = @load_deref (%46) (access=none)
    32x2  %48 = mov %47.xy
    32    %49 = deref_var &const_temp#3 (function_temp float)
    32    %50 = @load_deref (%49) (access=none)
    32x2  %51 = fmul %48, %50.xx
    1x2   %52 = fge %45, %51 // preserve:inf
    32    %53 = deref_var &const_temp#4 (function_temp bvec2)
    1x2   %54 = @load_deref (%53) (access=none)
    1     %55 = bany_inequal2 %52, %54
    32    %56 = b2f32 %55
    32x4  %57 = mov %56.xxxx
                @store_deref (%42, %57) (wrmask=w, access=none)
    32    %58 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %59 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %60 = @load_deref (%59) (access=none)
                @store_deref (%58, %60) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a const int, an int division, a bool constant initializer, an int constructor with a constant argument, `<=` and `>` of sums (the right operand's tree first), `==` of bools */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; uniform ivec2 ui; uniform vec4 u; varying vec4 v; void main(){ const int k = 4; int a = ui.x / k; bool t = true; bool f = v.x + v.y > u.x * 2.0;  ivec2 c = ivec2(a, 3); bool q = (v.z <= u.y + u.z) == f;  gl_FragColor = vec4(float(c.x + c.y), float(t ^^ f), float(q), float(-a)); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp bool)
    1      %1 = load_const (true)
                @store_deref (%0, %1 (true)) (wrmask=x, access=none)
    32     %2 = deref_var &k (function_temp highp int)
    32     %3 = load_const (0x00000004)
                @store_deref (%2, %3 (0x4)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp (function_temp int)
    32     %5 = load_const (0x00000004)
                @store_deref (%4, %5 (0x4)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#3 (function_temp float)
    32     %7 = load_const (0x40000000 = 2.000000)
                @store_deref (%6, %7 (2.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#4 (function_temp int)
    32     %9 = load_const (0x00000003)
                @store_deref (%8, %9 (0x3)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#8 (function_temp bool)
    1     %11 = load_const (true)
                @store_deref (%10, %11 (true)) (wrmask=x, access=none)
    32    %12 = deref_var &a (function_temp highp int)
    32    %13 = deref_var &ui (uniform highp ivec2)
    32x2  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.x
    32    %16 = deref_var &const_temp (function_temp int)
    32    %17 = @load_deref (%16) (access=none)
    32    %18 = idiv %15, %17
                @store_deref (%12, %18) (wrmask=x, access=none)
    32    %19 = deref_var &f (function_temp bool)
    32    %20 = deref_var &u (uniform highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
    32    %22 = mov %21.x
    32    %23 = deref_var &const_temp#3 (function_temp float)
    32    %24 = @load_deref (%23) (access=none)
    32    %25 = fmul %22, %24
    32    %26 = deref_var &v (shader_in highp vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32    %28 = mov %27.x
    32    %29 = deref_var &v (shader_in highp vec4)
    32x4  %30 = @load_deref (%29) (access=none)
    32    %31 = mov %30.y
    32    %32 = fadd %28, %31
    1     %33 = flt %25, %32 // preserve:inf
                @store_deref (%19, %33) (wrmask=x, access=none)
    32    %34 = deref_var &vec_ctor (function_temp highp ivec2)
    32    %35 = deref_var &const_temp#4 (function_temp int)
    32    %36 = @load_deref (%35) (access=none)
    32x2  %37 = mov %36.xx
                @store_deref (%34, %37) (wrmask=y, access=none)
    32    %38 = deref_var &vec_ctor (function_temp highp ivec2)
    32    %39 = deref_var &a (function_temp highp int)
    32    %40 = @load_deref (%39) (access=none)
    32x2  %41 = mov %40.xx
                @store_deref (%38, %41) (wrmask=x, access=none)
    32    %42 = deref_var &c (function_temp highp ivec2)
    32    %43 = deref_var &vec_ctor (function_temp highp ivec2)
    32x2  %44 = @load_deref (%43) (access=none)
                @store_deref (%42, %44) (wrmask=xy, access=none)
    32    %45 = deref_var &vec_ctor#7 (function_temp highp vec4)
    32    %46 = deref_var &c (function_temp highp ivec2)
    32x2  %47 = @load_deref (%46) (access=none)
    32    %48 = mov %47.x
    32    %49 = deref_var &c (function_temp highp ivec2)
    32x2  %50 = @load_deref (%49) (access=none)
    32    %51 = mov %50.y
    32    %52 = iadd %48, %51
    32    %53 = i2f32 %52
    32x4  %54 = mov %53.xxxx
                @store_deref (%45, %54) (wrmask=x, access=none)
    32    %55 = deref_var &vec_ctor#7 (function_temp highp vec4)
    32    %56 = deref_var &const_temp#8 (function_temp bool)
    1     %57 = @load_deref (%56) (access=none)
    32    %58 = deref_var &f (function_temp bool)
    1     %59 = @load_deref (%58) (access=none)
    1     %60 = ixor %57, %59
    32    %61 = b2f32 %60
    32x4  %62 = mov %61.xxxx
                @store_deref (%55, %62) (wrmask=y, access=none)
    32    %63 = deref_var &vec_ctor#7 (function_temp highp vec4)
    32    %64 = deref_var &u (uniform highp vec4)
    32x4  %65 = @load_deref (%64) (access=none)
    32    %66 = mov %65.y
    32    %67 = deref_var &u (uniform highp vec4)
    32x4  %68 = @load_deref (%67) (access=none)
    32    %69 = mov %68.z
    32    %70 = fadd %66, %69
    32    %71 = deref_var &v (shader_in highp vec4)
    32x4  %72 = @load_deref (%71) (access=none)
    32    %73 = mov %72.z
    1     %74 = fge %70, %73 // preserve:inf
    32    %75 = deref_var &f (function_temp bool)
    1     %76 = @load_deref (%75) (access=none)
    1     %77 = ieq %74, %76
    32    %78 = b2f32 %77
    32x4  %79 = mov %78.xxxx
                @store_deref (%63, %79) (wrmask=z, access=none)
    32    %80 = deref_var &vec_ctor#7 (function_temp highp vec4)
    32    %81 = deref_var &a (function_temp highp int)
    32    %82 = @load_deref (%81) (access=none)
    32    %83 = ineg %82
    32    %84 = i2f32 %83
    32x4  %85 = mov %84.xxxx
                @store_deref (%80, %85) (wrmask=w, access=none)
    32    %86 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %87 = deref_var &vec_ctor#7 (function_temp highp vec4)
    32x4  %88 = @load_deref (%87) (access=none)
                @store_deref (%86, %88) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a vertex shader: `bvec2()` and `ivec3()` of a float (`ivec3(a.z)` converts the scalar, then swizzles), a bool and an int vector uniform */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform bool ub; uniform ivec3 ui; uniform vec4 u; varying vec4 v; void main(){ bvec2 b = bvec2(a.xy); ivec3 i = ivec3(a.z); bool d = a.w < u.w;  v = vec4(float(b.x) + float(i.y), float(ub), float(d) * float(d != ub), float(ui == i));  gl_Position = a * float(!d); }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp highp ivec3)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = mov %2.z
    32     %4 = f2i32 %3
    32x3   %5 = mov %4.xxx
                @store_deref (%0, %5) (wrmask=xyz, access=none)
    32     %6 = deref_var &d (function_temp bool)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.w
    32    %10 = deref_var &u (uniform highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.w
    1     %13 = flt %9, %12 // preserve:inf
                @store_deref (%6, %13) (wrmask=x, access=none)
    32    %14 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %15 = deref_var &a (shader_in highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32x2  %17 = mov %16.xy
    32x2  %18 = load_const (0x00000000, 0x00000000) = (0.000000, 0.000000)
    1x2   %19 = fneu %17, %18 (0.000000, 0.000000)
    1     %20 = mov %19.x
    32    %21 = b2f32 %20
    32    %22 = deref_var &i (function_temp highp ivec3)
    32x3  %23 = @load_deref (%22) (access=none)
    32    %24 = mov %23.y
    32    %25 = i2f32 %24
    32    %26 = fadd %21, %25
    32x4  %27 = mov %26.xxxx
                @store_deref (%14, %27) (wrmask=x, access=none)
    32    %28 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %29 = deref_var &ub (uniform bool)
    1     %30 = @load_deref (%29) (access=none)
    32    %31 = b2f32 %30
    32x4  %32 = mov %31.xxxx
                @store_deref (%28, %32) (wrmask=y, access=none)
    32    %33 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %34 = deref_var &d (function_temp bool)
    1     %35 = @load_deref (%34) (access=none)
    32    %36 = b2f32 %35
    32    %37 = deref_var &d (function_temp bool)
    1     %38 = @load_deref (%37) (access=none)
    32    %39 = deref_var &ub (uniform bool)
    1     %40 = @load_deref (%39) (access=none)
    1     %41 = ine %38, %40
    32    %42 = b2f32 %41
    32    %43 = fmul %36, %42
    32x4  %44 = mov %43.xxxx
                @store_deref (%33, %44) (wrmask=z, access=none)
    32    %45 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32    %46 = deref_var &ui (uniform highp ivec3)
    32x3  %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &i (function_temp highp ivec3)
    32x3  %49 = @load_deref (%48) (access=none)
    1     %50 = ball_iequal3 %47, %49
    32    %51 = b2f32 %50
    32x4  %52 = mov %51.xxxx
                @store_deref (%45, %52) (wrmask=w, access=none)
    32    %53 = deref_var &v (shader_out highp vec4)
    32    %54 = deref_var &vec_ctor#2 (function_temp highp vec4)
    32x4  %55 = @load_deref (%54) (access=none)
                @store_deref (%53, %55) (wrmask=xyzw, access=none)
    32    %56 = deref_var &gl_Position (shader_out highp vec4)
    32    %57 = deref_var &a (shader_in highp vec4)
    32x4  %58 = @load_deref (%57) (access=none)
    32    %59 = deref_var &d (function_temp bool)
    1     %60 = @load_deref (%59) (access=none)
    1     %61 = inot %60
    32    %62 = b2f32 %61
    32x4  %63 = fmul %58, %62.xxxx
                @store_deref (%56, %63) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constructor of fewer lanes than the vector it converts: the whole vector converted, then its lanes (`int(v)`: a swizzle, ast_function.cpp:1216-1230; `ivec2(v)`: vec_ctor, grafted into its one read) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; varying vec4 v; uniform int r; uniform ivec2 r2; void main() { int o = int(v); ivec2 o2 = ivec2(v); gl_FragColor = vec4(o == r && o2 == r2 ? 1.0 : 0.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp ivec2 o2
    decl_var  INTERP_MODE_NONE none highp int o
    decl_var  INTERP_MODE_NONE none highp int assignment_tmp
    decl_var  INTERP_MODE_NONE none highp ivec2 vec_ctor
    decl_var  INTERP_MODE_NONE none highp ivec2 assignment_tmp#0
    decl_var  INTERP_MODE_NONE none float conditional_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none float const_temp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x00000000 = 0.000000)
                @store_deref (%2, %3 (0.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &o (function_temp highp int)
    32     %5 = deref_var &v (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = f2i32 %6
    32     %8 = mov %7.x
                @store_deref (%4, %8) (wrmask=x, access=none)
    32     %9 = deref_var &o2 (function_temp highp ivec2)
    32    %10 = deref_var &v (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32x4  %12 = f2i32 %11
    32x2  %13 = mov %12.xy
                @store_deref (%9, %13) (wrmask=xy, access=none)
    32    %14 = deref_var &o (function_temp highp int)
    32    %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &r (uniform highp int)
    32    %17 = @load_deref (%16) (access=none)
    1     %18 = ieq %15, %17
    32    %19 = deref_var &o2 (function_temp highp ivec2)
    32x2  %20 = @load_deref (%19) (access=none)
    32    %21 = deref_var &r2 (uniform highp ivec2)
    32x2  %22 = @load_deref (%21) (access=none)
    1     %23 = ball_iequal2 %20, %22
    1     %24 = iand %18, %23
                // succs: b1 b2
    if %24 {
        block b1:   // preds: b0
        32    %25 = deref_var &conditional_tmp (function_temp float)
        32    %26 = deref_var &const_temp (function_temp float)
        32    %27 = @load_deref (%26) (access=none)
                    @store_deref (%25, %27) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %28 = deref_var &conditional_tmp (function_temp float)
        32    %29 = deref_var &const_temp#1 (function_temp float)
        32    %30 = @load_deref (%29) (access=none)
                    @store_deref (%28, %30) (wrmask=x, access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %31 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %32 = deref_var &conditional_tmp (function_temp float)
    32    %33 = @load_deref (%32) (access=none)
    32x4  %34 = mov %33.xxxx
                @store_deref (%31, %34) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
];

/// Each case is Mesa's NIR before `nir_lower_vars_to_ssa`, line for line
/// after the normalisation.
#[test]
fn int_and_bool_values_are_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// The int and bool shapes the translation does not build are refused by
/// name.
#[test]
fn int_and_bool_shapes_outside_the_rules_are_refused_by_name() {
    let fs = |body: &str| {
        format!(
            "precision highp float; precision highp int; uniform bool ub; uniform ivec2 ui; uniform vec4 u; \
             varying vec4 v; void main() {{ {body} }}"
        )
    };
    let cases: &[(String, &str)] = &[
        /* a matrix ==: its columns' Bcsel, GLSL's logic_and */
        (
            String::from(
                "precision highp float; uniform mat2 ma, mb; void main() { gl_FragColor = vec4(float(ma == mb)); }",
            ),
            "a select (?: is an if in GLSL IR",
        ),
        /* any of a swizzled vector: its width is not kept */
        (fs("bvec4 b = lessThan(v, u); gl_FragColor = vec4(float(any(b.xy)));"), "a call to any or all of a vector"),
    ];
    for (src, want) in cases {
        let got = nir_text(SHC_STAGE_FRAGMENT, src, Some(&hand_partner(SHC_STAGE_FRAGMENT, src)));
        match got {
            Err(super::PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming \"{want}\", got {other:?}"),
        }
    }
}
