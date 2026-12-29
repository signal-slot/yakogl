// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Calls to the shader's own functions in the translation
//! (from_ir/user_calls.rs) against Mesa's own NIR, and the shapes it
//! refuses by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage at the translation's checkpoint, drawn on the drm-shim with
//! `NIR_DEBUG=print_vs` or `print_fs` (tools/mali/drm_shim_ref.sh): the
//! `ssa` print, after the first `nir_lower_vars_to_ssa` and
//! `nir_remove_dead_variables`, as the translation measure compares it
//! (pipeline_tests.rs `translated_at_ssa`), with the other stage
//! from_ir_tests.rs's `hand_partner`. Before that point Mesa reads each
//! parameter through the call's one `deref_var` and the translation makes
//! one per read, which only the derefs show; from the `ssa` print on the
//! texts are the same. The texts are compared after from_ir_tests.rs's
//! normalisation.

extern crate std;
use std::string::String;

use super::from_ir_tests::{hand_partner, normalise};
use super::parse;
use crate::shaderc::online::{arena::Arena, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// One hand case: the stage's source and Mesa's `ssa` print of it.
struct Case {
    stage: u32,
    src: &'static str,
    mesa: &'static str,
}

/// The translation of `src` at the `ssa` point, printed, or its refusal.
fn at_ssa(stage: u32, src: &str, other: &str) -> Result<String, String> {
    let fp16 = super::from_ir_tests::fp16_names(stage, src);
    let _k = store::test_keep();
    store::with_scratch(|s: &Arena<'_>| {
        let mut sh = super::pipeline_tests::translated_at_ssa(s, stage, src, other, &fp16, &[])?;
        Ok(parse::printed(&mut sh))
    })
    .expect("the scratch arena is free")
}

const CASES: &[Case] = &[
    /* a vertex call: the parameter stored, read in the body; return_tmp, then the _retval read */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; vec4 f(vec4 x) { return x + u; } void main() { gl_Position = f(a); }",
        mesa: r#"impl main {
    block b0:  // preds:
    32    %0 = deref_var &a (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32x4  %2 = mov %1
    32    %3 = deref_var &u (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fadd %2, %4
    32x4  %6 = mov %5
    32    %7 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %8 = mov %6
               @store_deref (%7, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
"#,
    },
    /* two calls of one function: each its own parameter, the callee's constant at the top of each body */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; uniform vec4 w; float sq(float x) { return x * x + 1.0; } void main() { gl_FragColor = vec4(sq(u.x), sq(w.y), 0.0, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32     %5 = load_const (0x3f800000 = 1.000000)
    32     %6 = mov %4
    32     %7 = mov %4
    32     %8 = fmul %6, %7
    32     %9 = mov %5 (0x3f800000)
    32    %10 = fadd %8, %9
    32    %11 = mov %10
    32    %12 = deref_var &w (uniform highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32    %14 = mov %13.y
    32    %15 = load_const (0x3f800000 = 1.000000)
    32    %16 = mov %14
    32    %17 = mov %14
    32    %18 = fmul %16, %17
    32    %19 = mov %15 (0x3f800000)
    32    %20 = fadd %18, %19
    32    %21 = mov %20
    32x2  %22 = mov %1 (0x0, 0x3f800000)
    32x4  %23 = mov %22.xxxy
    32x4  %24 = vec4 %0.x, %0.y, %23.z, %23.w
    32    %25 = mov %11
    32x4  %26 = mov %25.xxxx
    32x4  %27 = vec4 %26.x, %24.y, %24.z, %24.w
    32    %28 = mov %21
    32x4  %29 = mov %28.xxxx
    32x4  %30 = vec4 %27.x, %29.y, %27.z, %27.w
    32    %31 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %32 = mov %30
                @store_deref (%31, %32) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* nested calls: an argument that is a call, a call in a body reading the outer parameter */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float g(float y) { return y * 2.0; } float f(float x) { return g(x) + x; } void main() { gl_FragColor = vec4(f(g(u.x)) * u.y); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = mov %2
    32     %5 = mov %3 (0x40000000)
    32     %6 = fmul %4, %5
    32     %7 = mov %6
    32     %8 = mov %7
    32     %9 = mov %8
    32    %10 = load_const (0x40000000 = 2.000000)
    32    %11 = mov %9
    32    %12 = mov %10 (0x40000000)
    32    %13 = fmul %11, %12
    32    %14 = mov %13
    32    %15 = mov %14
    32    %16 = mov %8
    32    %17 = fadd %15, %16
    32    %18 = mov %17
    32    %19 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %20 = mov %18
    32    %21 = deref_var &u (uniform highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32    %23 = mov %22.y
    32    %24 = fmul %20, %23
    32x4  %25 = mov %24.xxxx
                @store_deref (%19, %25) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* out and inout parameters copied back to whole variables after the body */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; void split(float k, out float a, inout float b) { a = k * 0.5; b = b + k; } void main() { float x; float y = u.y; split(u.x, x, y); gl_FragColor = vec4(x, y, 0.0, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.y
    32     %5 = deref_var &u (uniform highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = mov %6.x
    32     %8 = mov %4
    32     %9 = load_const (0x3f000000 = 0.500000)
    32    %10 = mov %7
    32    %11 = mov %9 (0x3f000000)
    32    %12 = fmul %10, %11
    32    %13 = mov %8
    32    %14 = mov %7
    32    %15 = fadd %13, %14
    32    %16 = mov %12
    32    %17 = mov %15
    32x2  %18 = mov %1 (0x0, 0x3f800000)
    32x4  %19 = mov %18.xxxy
    32x4  %20 = vec4 %0.x, %0.y, %19.z, %19.w
    32    %21 = mov %16
    32x4  %22 = mov %21.xxxx
    32x4  %23 = vec4 %22.x, %20.y, %20.z, %20.w
    32    %24 = mov %17
    32x4  %25 = mov %24.xxxx
    32x4  %26 = vec4 %23.x, %25.y, %23.z, %23.w
    32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %28 = mov %26
                @store_deref (%27, %28) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a built-in in the body reading a parameter (abs), the call in an if's condition */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform float a; uniform float r; bool isOk(float x, float y, float eps) { return (abs(x - y) <= (eps * abs(y) + eps)); } void main() { if (isOk(a, r, 0.05)) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3d4ccccd = 0.050000)
    32x4   %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32x4   %2 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %3 = deref_var &a (uniform highp float)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &r (uniform highp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = mov %0 (0x3d4ccccd)
    32     %8 = mov %7
    32     %9 = mov %6
    32    %10 = fabs %9 // preserve:inf
    32    %11 = fmul %8, %10
    32    %12 = mov %7
    32    %13 = fadd %11, %12
    32    %14 = mov %4
    32    %15 = mov %6
    32    %16 = fsub %14, %15
    32    %17 = fabs %16 // preserve:inf
    1     %18 = fge %13, %17 // preserve:inf
    1     %19 = mov %18
    1     %20 = mov %19
                // succs: b1 b2
    if %20 {
        block b1:   // preds: b0
        32    %21 = deref_var &gl_FragColor (shader_out mediump vec4)
        32x4  %22 = mov %1 (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)
                    @store_deref (%21, %22) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %23 = deref_var &gl_FragColor (shader_out mediump vec4)
        32x4  %24 = mov %2 (0x0, 0x0, 0x0, 0x0)
                    @store_deref (%23, %24) (wrmask=xyzw, access=none)
                    // succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
"#,
    },
    /* a void function writing an output */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; void paint(vec4 c) { gl_FragColor = c * 0.5; } void main() { paint(u); }",
        mesa: r#"impl main {
    block b0:  // preds:
    32    %0 = deref_var &u (uniform highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = load_const (0x3f000000 = 0.500000)
    32    %3 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %4 = mov %1
    32    %5 = mov %2 (0x3f000000)
    32x4  %6 = fmul %4, %5.xxxx
               @store_deref (%3, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
"#,
    },
    /* int(vec4) and ivec2(vec4): the whole vector converted, then its lanes (ast_function.cpp:2410-2470) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; precision highp int; varying vec4 v; uniform int r; uniform ivec2 r2; void main() { int o = int(v); ivec2 o2 = ivec2(v); gl_FragColor = vec4(o == r && o2 == r2 ? 1.0 : 0.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = deref_var &v (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32x4   %4 = f2i32 %3
    32     %5 = mov %4.x
    32     %6 = deref_var &v (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = f2i32 %7
    32x2   %9 = mov %8.xy
    32    %10 = mov %5
    32    %11 = deref_var &r (uniform highp int)
    32    %12 = @load_deref (%11) (access=none)
    1     %13 = ieq %10, %12
    32x2  %14 = mov %9
    32    %15 = deref_var &r2 (uniform highp ivec2)
    32x2  %16 = @load_deref (%15) (access=none)
    1     %17 = ball_iequal2 %14, %16
    1     %18 = iand %13, %17
                // succs: b1 b2
    if %18 {
        block b1:   // preds: b0
        32    %19 = mov %0 (0x3f800000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %20 = mov %1 (0x0)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %21 = phi b1: %19, b2: %20
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %23 = mov %21
    32x4  %24 = mov %23.xxxx
                @store_deref (%22, %24) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* a local of the callee in each call, its value read twice */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform vec4 u; float h(vec4 p, float s) { float t = p.x * s; return t + p.y; } void main() { float k = h(a, u.x) * h(u, a.z); gl_Position = vec4(k); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &a (shader_in highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32x4   %5 = mov %1
    32     %6 = mov %5.x
    32     %7 = mov %4
    32     %8 = fmul %6, %7
    32x4   %9 = mov %1
    32    %10 = mov %9.y
    32    %11 = fadd %8, %10
    32    %12 = mov %11
    32    %13 = deref_var &u (uniform highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = deref_var &a (shader_in highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32    %17 = mov %16.z
    32x4  %18 = mov %14
    32    %19 = mov %18.x
    32    %20 = mov %17
    32    %21 = fmul %19, %20
    32x4  %22 = mov %14
    32    %23 = mov %22.y
    32    %24 = fadd %21, %23
    32    %25 = mov %24
    32    %26 = deref_var &gl_Position (shader_out highp vec4)
    32    %27 = mov %12
    32    %28 = mov %25
    32    %29 = fmul %27, %28
    32x4  %30 = mov %29.xxxx
                @store_deref (%26, %30) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a vector parameter read through swizzles, a constant argument */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; vec2 m(vec2 p, float k) { return vec2(p.y, k) * k; } void main() { gl_FragColor = vec4(m(u.xy, u.z), m(u.zw, 2.0)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = undefined
    32x2   %2 = undefined
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = deref_var &u (uniform highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32x2   %6 = mov %5.xy
    32     %7 = deref_var &u (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = mov %8.z
    32x2  %10 = mov %6
    32    %11 = mov %10.y
    32x2  %12 = mov %11.xx
    32x2  %13 = vec2 %12.x, %2.y
    32    %14 = mov %9
    32x2  %15 = mov %14.xx
    32x2  %16 = vec2 %13.x, %15.y
    32x2  %17 = mov %16
    32    %18 = mov %9
    32x2  %19 = fmul %17, %18.xx
    32x2  %20 = mov %19
    32    %21 = deref_var &u (uniform highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32x2  %23 = mov %22.zw
    32    %24 = mov %3 (0x40000000)
    32x2  %25 = mov %23
    32    %26 = mov %25.y
    32x2  %27 = mov %26.xx
    32x2  %28 = vec2 %27.x, %1.y
    32    %29 = mov %24
    32x2  %30 = mov %29.xx
    32x2  %31 = vec2 %28.x, %30.y
    32x2  %32 = mov %31
    32    %33 = mov %24
    32x2  %34 = fmul %32, %33.xx
    32x2  %35 = mov %34
    32x2  %36 = mov %20
    32x4  %37 = mov %36.xyxx
    32x4  %38 = vec4 %37.x, %37.y, %0.z, %0.w
    32x2  %39 = mov %35
    32x4  %40 = mov %39.xxxy
    32x4  %41 = vec4 %38.x, %38.y, %40.z, %40.w
    32    %42 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %43 = mov %41
                @store_deref (%42, %43) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a callee local with a constant initializer, stored at the top of the body */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float acc(float x) { float t = 1.0; t = t + x * 3.0; return t * x; } void main() { gl_FragColor = vec4(acc(u.x), acc(u.y), 0.5, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x3f000000, 0x3f800000) = (0.500000, 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32     %5 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32     %6 = load_const (0x3f800000 = 1.000000)
    32     %7 = load_const (0x40400000 = 3.000000)
    32     %8 = mov %6 (0x3f800000)
    32     %9 = mov %8
    32    %10 = mov %4
    32    %11 = mov %7 (0x40400000)
    32    %12 = fmul %10, %11
    32    %13 = fadd %9, %12
    32    %14 = mov %13
    32    %15 = mov %4
    32    %16 = fmul %14, %15
    32    %17 = mov %16
    32    %18 = deref_var &u (uniform highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = mov %19.y
    32    %21 = load_const (0x3f800000 = 1.000000 = 1065353216)
    32    %22 = load_const (0x3f800000 = 1.000000)
    32    %23 = load_const (0x40400000 = 3.000000)
    32    %24 = mov %22 (0x3f800000)
    32    %25 = mov %24
    32    %26 = mov %20
    32    %27 = mov %23 (0x40400000)
    32    %28 = fmul %26, %27
    32    %29 = fadd %25, %28
    32    %30 = mov %29
    32    %31 = mov %20
    32    %32 = fmul %30, %31
    32    %33 = mov %32
    32x2  %34 = mov %1 (0x3f000000, 0x3f800000)
    32x4  %35 = mov %34.xxxy
    32x4  %36 = vec4 %0.x, %0.y, %35.z, %35.w
    32    %37 = mov %17
    32x4  %38 = mov %37.xxxx
    32x4  %39 = vec4 %38.x, %36.y, %36.z, %36.w
    32    %40 = mov %33
    32x4  %41 = mov %40.xxxx
    32x4  %42 = vec4 %39.x, %41.y, %39.z, %39.w
    32    %43 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %44 = mov %42
                @store_deref (%43, %44) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a call in a loop body, `c.x += h(u.x)` */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float h(float x) { return x * 0.5; } void main() { vec4 c = vec4(0.0); for (int i = 0; i < 4; i++) { c.x += h(u.x); } gl_FragColor = c; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32x4   %1 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32x4   %2 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000004)
    32     %5 = load_const (0x00000001)
    32x4   %6 = mov %2 (0x0, 0x0, 0x0, 0x0)
    32     %7 = mov %3 (0x0)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32x4   %8 = phi b0: %6, b4: %29
        32     %9 = phi b0: %7, b4: %32
        32    %10 = mov %9
        32    %11 = mov %4 (0x4)
        1     %12 = ilt %10, %11
        1     %13 = inot %12
                    // succs: b2 b3
        if %13 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %14 = deref_var &u (uniform highp vec4)
        32x4  %15 = @load_deref (%14) (access=none)
        32    %16 = mov %15.x
        32    %17 = load_const (0x3f000000 = 0.500000)
        32    %18 = mov %16
        32    %19 = mov %17 (0x3f000000)
        32    %20 = fmul %18, %19
        32    %21 = mov %20
        32x4  %22 = mov %8
        32    %23 = mov %22.x
        32    %24 = mov %21
        32    %25 = fadd %23, %24
        32x4  %26 = mov %25.xxxx
        32    %27 = mov %26.x
        32x4  %28 = mov %27.xxxx
        32x4  %29 = vec4 %28.x, %8.y, %8.z, %8.w
        32    %30 = mov %9
        32    %31 = mov %5 (0x1)
        32    %32 = iadd %30, %31
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %33 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %34 = mov %8
                @store_deref (%33, %34) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
"#,
    },
    /* a value function called as a statement, its inout parameter copied back */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float tw(inout float x) { x = x * 2.0; return x; } void main() { float a = u.x; tw(a); gl_FragColor = vec4(a); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    32     %3 = mov %2
    32     %4 = load_const (0x40000000 = 2.000000)
    32     %5 = mov %3
    32     %6 = mov %4 (0x40000000)
    32     %7 = fmul %5, %6
    32     %8 = mov %7
    32     %9 = mov %7
    32    %10 = mov %8
    32    %11 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %12 = mov %9
    32x4  %13 = mov %12.xxxx
                @store_deref (%11, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a bool parameter as an if's condition, a parameter read through a swizzle */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float pick(bool b, float x, float y) { float r = y; if (b) r = x; return r; } void main() { gl_FragColor = vec4(pick(u.x > 0.5, u.y, u.z)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f000000 = 0.500000)
    32     %1 = mov %0 (0x3f000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    1      %5 = flt %1, %4 // preserve:inf
    32     %6 = deref_var &u (uniform highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.y
    32     %9 = deref_var &u (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.z
    32    %12 = mov %11
    1     %13 = mov %5
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        32    %14 = mov %8
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %15 = phi b1: %14, b2: %12
    32    %16 = mov %15
    32    %17 = mov %16
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %19 = mov %17
    32x4  %20 = mov %19.xxxx
                @store_deref (%18, %20) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* clamp and abs of one parameter in the body */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float cl(float x) { return clamp(x, 0.0, 1.0) + abs(x); } void main() { gl_FragColor = vec4(cl(u.x)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    32     %3 = mov %2
    32     %4 = fsat %3 // preserve:inf,nan
    32     %5 = mov %2
    32     %6 = fabs %5 // preserve:inf
    32     %7 = fadd %4, %6
    32     %8 = mov %7
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %10 = mov %8
    32x4  %11 = mov %10.xxxx
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a call's value stored to a local read twice */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float f(float x) { return x * x; } void main() { float r = f(u.x); gl_FragColor = vec4(r, r * 2.0, 0.0, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %2 = load_const (0x40000000 = 2.000000)
    32     %3 = deref_var &u (uniform highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = mov %4.x
    32     %6 = mov %5
    32     %7 = mov %5
    32     %8 = fmul %6, %7
    32     %9 = mov %8
    32    %10 = mov %9
    32x2  %11 = mov %1 (0x0, 0x3f800000)
    32x4  %12 = mov %11.xxxy
    32x4  %13 = vec4 %0.x, %0.y, %12.z, %12.w
    32    %14 = mov %10
    32x4  %15 = mov %14.xxxx
    32x4  %16 = vec4 %15.x, %13.y, %13.z, %13.w
    32    %17 = mov %10
    32    %18 = mov %2 (0x40000000)
    32    %19 = fmul %17, %18
    32x4  %20 = mov %19.xxxx
    32x4  %21 = vec4 %16.x, %20.y, %16.z, %16.w
    32    %22 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %23 = mov %21
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* three calls in one expression: the _retval reads at the expression */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float k(float x) { return x + u.y; } void main() { gl_FragColor = vec4(k(u.x) + k(u.z) * k(u.w)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    32     %3 = mov %2
    32     %4 = deref_var &u (uniform highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = mov %5.y
    32     %7 = fadd %3, %6
    32     %8 = mov %7
    32     %9 = deref_var &u (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.z
    32    %12 = mov %11
    32    %13 = deref_var &u (uniform highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.y
    32    %16 = fadd %12, %15
    32    %17 = mov %16
    32    %18 = deref_var &u (uniform highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32    %20 = mov %19.w
    32    %21 = mov %20
    32    %22 = deref_var &u (uniform highp vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32    %24 = mov %23.y
    32    %25 = fadd %21, %24
    32    %26 = mov %25
    32    %27 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %28 = mov %8
    32    %29 = mov %17
    32    %30 = mov %26
    32    %31 = fmul %29, %30
    32    %32 = fadd %28, %31
    32x4  %33 = mov %32.xxxx
                @store_deref (%27, %33) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a compound assignment of a call's value to a vector lane */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float h(float x) { return x * 0.5; } void main() { vec4 c = u; c.x += h(u.x); gl_FragColor = c; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    32     %5 = load_const (0x3f000000 = 0.500000)
    32     %6 = mov %4
    32     %7 = mov %5 (0x3f000000)
    32     %8 = fmul %6, %7
    32     %9 = mov %8
    32x4  %10 = mov %1
    32    %11 = mov %10.x
    32    %12 = mov %9
    32    %13 = fadd %11, %12
    32x4  %14 = mov %13.xxxx
    32    %15 = mov %14.x
    32x4  %16 = mov %15.xxxx
    32x4  %17 = vec4 %16.x, %1.y, %1.z, %1.w
    32    %18 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %19 = mov %17
                @store_deref (%18, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a callee local returned bare: no graft into a return value (opt_tree_grafting.cpp has no ir_return) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float f(float x) { float t = x * 2.0; return t; } void main() { gl_FragColor = vec4(f(u.x) + u.y); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = mov %2
    32     %5 = mov %3 (0x40000000)
    32     %6 = fmul %4, %5
    32     %7 = mov %6
    32     %8 = mov %7
    32     %9 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %10 = mov %8
    32    %11 = deref_var &u (uniform highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = mov %12.y
    32    %14 = fadd %10, %13
    32x4  %15 = mov %14.xxxx
                @store_deref (%9, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a mediump result: the call writes lowerp, _retval is f2fmp of it and grafted into its read (lower_precision.cpp:545-580, :1314-1333); the argument a lowered tree, its root f2f32 for the 32-bit parameter */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; float f(float x) { return x * 2.0; } void main() { gl_FragColor = vec4(f(v.x)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &v (shader_in mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    16x4   %2 = f2fmp %1
    16     %3 = mov %2.x
    32     %4 = f2f32 %3
    16     %5 = load_const (0x4000 = 2.000000)
    32     %6 = mov %4
    16     %7 = f2fmp %6
    16     %8 = mov %5 (0x4000)
    16     %9 = fmul %7, %8
    32    %10 = f2f32 %9
    32    %11 = mov %10
    32    %12 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %13 = mov %11
    16    %14 = f2fmp %13
    16x4  %15 = mov %14.xxxx
    32x4  %16 = f2f32 %15
                @store_deref (%12, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a 16-bit inout argument through a 32-bit lowerp, before and after the call (lower_precision.cpp:1283-1312) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void rot(inout vec4 c) { c = c.yzwx; } void main() { vec4 r = v; rot(r); gl_FragColor = r; }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &v (shader_in mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    16x4   %2 = f2fmp %1
    16x4   %3 = mov %2
    32x4   %4 = f2f32 %3
    32x4   %5 = mov %4
    32x4   %6 = mov %5
    16x4   %7 = f2fmp %6
    16x4   %8 = mov %7.yzwx
    32x4   %9 = f2f32 %8
    32x4  %10 = mov %9
    32x4  %11 = mov %10
    16x4  %12 = f2fmp %11
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %14 = mov %12
    32x4  %15 = f2f32 %14
                @store_deref (%13, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a mediump local of the callee returned through a lowerp (lower_precision.cpp:1173-1199) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; float f(float x) { float t = x * 2.0; return t; } void main() { gl_FragColor = vec4(f(v.x) + v.y); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &v (shader_in mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    16x4   %2 = f2fmp %1
    16     %3 = mov %2.x
    32     %4 = f2f32 %3
    16     %5 = load_const (0x4000 = 2.000000)
    32     %6 = mov %4
    16     %7 = f2fmp %6
    16     %8 = mov %5 (0x4000)
    16     %9 = fmul %7, %8
    32    %10 = f2f32 %9
    32    %11 = mov %10
    32    %12 = mov %11
    32    %13 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %14 = mov %12
    16    %15 = f2fmp %14
    32    %16 = deref_var &v (shader_in mediump vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    16x4  %18 = f2fmp %17
    16    %19 = mov %18.y
    16    %20 = fadd %15, %19
    16x4  %21 = mov %20.xxxx
    32x4  %22 = f2f32 %21
                @store_deref (%13, %22) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* two mediump results read in one 16-bit tree */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; float f(float x) { return x * 2.0; } void main() { float a = f(v.x); float b = f(v.y); gl_FragColor = vec4(a, b, a + b, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &v (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    16x4   %4 = f2fmp %3
    16     %5 = mov %4.x
    32     %6 = f2f32 %5
    16     %7 = load_const (0x4000 = 2.000000)
    32     %8 = mov %6
    16     %9 = f2fmp %8
    16    %10 = mov %7 (0x4000)
    16    %11 = fmul %9, %10
    32    %12 = f2f32 %11
    32    %13 = mov %12
    32    %14 = mov %13
    16    %15 = f2fmp %14
    32    %16 = deref_var &v (shader_in mediump vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    16x4  %18 = f2fmp %17
    16    %19 = mov %18.y
    32    %20 = f2f32 %19
    16    %21 = load_const (0x4000 = 2.000000)
    32    %22 = mov %20
    16    %23 = f2fmp %22
    16    %24 = mov %21 (0x4000)
    16    %25 = fmul %23, %24
    32    %26 = f2f32 %25
    32    %27 = mov %26
    32    %28 = mov %27
    16    %29 = f2fmp %28
    32    %30 = mov %1 (0x3f800000)
    16    %31 = f2fmp %30
    16x4  %32 = mov %31.xxxx
    16x4  %33 = vec4 %0.x, %0.y, %0.z, %32.w
    16    %34 = mov %15
    16x4  %35 = mov %34.xxxx
    16x4  %36 = vec4 %35.x, %33.y, %33.z, %33.w
    16    %37 = mov %29
    16x4  %38 = mov %37.xxxx
    16x4  %39 = vec4 %36.x, %38.y, %36.z, %36.w
    16    %40 = mov %15
    16    %41 = mov %29
    16    %42 = fadd %40, %41
    16x4  %43 = mov %42.xxxx
    16x4  %44 = vec4 %39.x, %39.y, %43.z, %39.w
    32    %45 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %46 = mov %44
    32x4  %47 = f2f32 %46
                @store_deref (%45, %47) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a vector constructor of fewer lanes returned: vec_ctor, which no graft moves into the return */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; vec3 towards(vec4 a, vec4 b) { if (a.w == 0.0) return vec3(-a); return b.xyz / b.w - a.xyz / a.w; } void main() { gl_FragColor = vec4(towards(u, u.wzyx), 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &u (uniform highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32x4   %6 = mov %5.wzyx
    1      %7 = load_const (false)
    32     %8 = load_const (0x00000000 = 0.000000)
    32x4   %9 = mov %3
    32    %10 = mov %9.w
    32    %11 = mov %8 (0x0)
    1     %12 = feq %10, %11 // preserve:inf,nan
                // succs: b1 b2
    if %12 {
        block b1:   // preds: b0
        32x4  %13 = mov %3
        32x4  %14 = fneg %13 // preserve:inf
        32x3  %15 = mov %14.xyz
        32x3  %16 = mov %15
        1     %17 = load_const (true)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32x4  %18 = mov %6
        32x3  %19 = mov %18.xyz
        32x4  %20 = mov %6
        32    %21 = mov %20.w
        32x3  %22 = fdiv %19, %21.xxx
        32x4  %23 = mov %3
        32x3  %24 = mov %23.xyz
        32x4  %25 = mov %3
        32    %26 = mov %25.w
        32x3  %27 = fdiv %24, %26.xxx
        32x3  %28 = fsub %22, %27
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32x3  %29 = phi b1: %16, b2: %28
    32x3  %30 = mov %29
    32    %31 = mov %1 (0x3f800000)
    32x4  %32 = mov %31.xxxx
    32x4  %33 = vec4 %0.x, %0.y, %0.z, %32.w
    32x3  %34 = mov %30
    32x4  %35 = mov %34.xyzx
    32x4  %36 = vec4 %35.x, %35.y, %35.z, %33.w
    32    %37 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %38 = mov %36
                @store_deref (%37, %38) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* a return before the end: what follows the if in its other branch, nir_lower_returns' flag false at the callee's top and true after the early store (nir_lower_returns.c:151-174, :212-232) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float f(float x) { if (x > 0.5) return x * 2.0; return x + u.y; } void main() { gl_FragColor = vec4(f(u.x)); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32     %0 = deref_var &u (uniform highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = mov %1.x
    1      %3 = load_const (false)
    32     %4 = load_const (0x3f000000 = 0.500000)
    32     %5 = load_const (0x40000000 = 2.000000)
    32     %6 = mov %4 (0x3f000000)
    32     %7 = mov %2
    1      %8 = flt %6, %7 // preserve:inf
                // succs: b1 b2
    if %8 {
        block b1:   // preds: b0
        32     %9 = mov %2
        32    %10 = mov %5 (0x40000000)
        32    %11 = fmul %9, %10
        1     %12 = load_const (true)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %13 = mov %2
        32    %14 = deref_var &u (uniform highp vec4)
        32x4  %15 = @load_deref (%14) (access=none)
        32    %16 = mov %15.y
        32    %17 = fadd %13, %16
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %18 = phi b1: %11, b2: %17
    32    %19 = mov %18
    32    %20 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %21 = mov %19
    32x4  %22 = mov %21.xxxx
                @store_deref (%20, %22) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* two ifs that return, one in the other's else, called twice */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; float f(float x) { if (x > 0.5) return 1.0; if (x > 0.25) return 2.0; return 3.0; } void main() { gl_FragColor = vec4(f(u.x), f(u.y), 0.0, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = mov %3.x
    1      %5 = load_const (false)
    32     %6 = load_const (0x3f000000 = 0.500000)
    32     %7 = load_const (0x3f800000 = 1.000000)
    32     %8 = load_const (0x3e800000 = 0.250000)
    32     %9 = load_const (0x40000000 = 2.000000)
    32    %10 = load_const (0x40400000 = 3.000000)
    32    %11 = mov %6 (0x3f000000)
    32    %12 = mov %4
    1     %13 = flt %11, %12 // preserve:inf
                // succs: b1 b2
    if %13 {
        block b1:   // preds: b0
        32    %14 = mov %7 (0x3f800000)
        1     %15 = load_const (true)
                    // succs: b6
    } else {
        block b2:   // preds: b0
        32    %16 = mov %8 (0x3e800000)
        32    %17 = mov %4
        1     %18 = flt %16, %17 // preserve:inf
                    // succs: b3 b4
        if %18 {
            block b3:   // preds: b2
            32    %19 = mov %9 (0x40000000)
            1     %20 = load_const (true)
                        // succs: b5
        } else {
            block b4:   // preds: b2
            32    %21 = mov %10 (0x40400000)
                        // succs: b5
        }
        block b5:   // preds: b3 b4
        32    %22 = phi b3: %19, b4: %21
                    // succs: b6
    }
    block b6:   // preds: b1 b5
    32    %23 = phi b1: %14, b5: %22
    32    %24 = mov %23
    32    %25 = deref_var &u (uniform highp vec4)
    32x4  %26 = @load_deref (%25) (access=none)
    32    %27 = mov %26.y
    1     %28 = load_const (false)
    32    %29 = load_const (0x3f000000 = 0.500000)
    32    %30 = load_const (0x3f800000 = 1.000000)
    32    %31 = load_const (0x3e800000 = 0.250000)
    32    %32 = load_const (0x40000000 = 2.000000)
    32    %33 = load_const (0x40400000 = 3.000000)
    32    %34 = mov %29 (0x3f000000)
    32    %35 = mov %27
    1     %36 = flt %34, %35 // preserve:inf
                // succs: b7 b8
    if %36 {
        block b7:   // preds: b6
        32    %37 = mov %30 (0x3f800000)
        1     %38 = load_const (true)
                    // succs: b12
    } else {
        block b8:   // preds: b6
        32    %39 = mov %31 (0x3e800000)
        32    %40 = mov %27
        1     %41 = flt %39, %40 // preserve:inf
                    // succs: b9 b10
        if %41 {
            block b9:   // preds: b8
            32    %42 = mov %32 (0x40000000)
            1     %43 = load_const (true)
                        // succs: b11
        } else {
            block b10:  // preds: b8
            32    %44 = mov %33 (0x40400000)
                        // succs: b11
        }
        block b11:  // preds: b9 b10
        32    %45 = phi b9: %42, b10: %44
                    // succs: b12
    }
    block b12:  // preds: b7 b11
    32    %46 = phi b7: %37, b11: %45
    32    %47 = mov %46
    32x2  %48 = mov %1 (0x0, 0x3f800000)
    32x4  %49 = mov %48.xxxy
    32x4  %50 = vec4 %0.x, %0.y, %49.z, %49.w
    32    %51 = mov %24
    32x4  %52 = mov %51.xxxx
    32x4  %53 = vec4 %52.x, %50.y, %50.z, %50.w
    32    %54 = mov %47
    32x4  %55 = mov %54.xxxx
    32x4  %56 = vec4 %53.x, %55.y, %53.z, %53.w
    32    %57 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %58 = mov %56
                @store_deref (%57, %58) (wrmask=xyzw, access=none)
                // succs: b13
    block b13:
}
"#,
    },
    /* an early return of a swizzle after a call in the branch, a vector result */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 u; vec2 g(vec2 p) { return p * 3.0; } vec2 f(vec2 p) { vec2 q = p + u.zw; if (q.x > 0.5) { q = g(q); return q.yx; } q *= 2.0; return q; } void main() { gl_FragColor = vec4(f(u.xy), 0.0, 1.0); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32x2   %1 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %2 = deref_var &u (uniform highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32x2   %4 = mov %3.xy
    1      %5 = load_const (false)
    32     %6 = load_const (0x3f000000 = 0.500000)
    32     %7 = load_const (0x40000000 = 2.000000)
    32x2   %8 = mov %4
    32     %9 = deref_var &u (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.zw
    32x2  %12 = fadd %8, %11
    32    %13 = mov %6 (0x3f000000)
    32x2  %14 = mov %12
    32    %15 = mov %14.x
    1     %16 = flt %13, %15 // preserve:inf
                // succs: b1 b2
    if %16 {
        block b1:   // preds: b0
        32x2  %17 = mov %12
        32    %18 = load_const (0x40400000 = 3.000000)
        32x2  %19 = mov %17
        32    %20 = mov %18 (0x40400000)
        32x2  %21 = fmul %19, %20.xx
        32x2  %22 = mov %21
        32x2  %23 = mov %22
        32x2  %24 = mov %23
        32x2  %25 = mov %24.yx
        1     %26 = load_const (true)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32x2  %27 = mov %12
        32    %28 = mov %7 (0x40000000)
        32x2  %29 = fmul %27, %28.xx
        32x2  %30 = mov %29
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32x2  %31 = phi b1: %25, b2: %30
    32x2  %32 = mov %31
    32x2  %33 = mov %1 (0x0, 0x3f800000)
    32x4  %34 = mov %33.xxxy
    32x4  %35 = vec4 %0.x, %0.y, %34.z, %34.w
    32x2  %36 = mov %32
    32x4  %37 = mov %36.xyxx
    32x4  %38 = vec4 %37.x, %37.y, %35.z, %35.w
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %40 = mov %38
                @store_deref (%39, %40) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
"#,
    },
    /* `if (false) return`: do_if_simplification removes the return, no flag */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; vec4 getColor() { if (false) return vec4(v.xyz, 1.0); return vec4(v.wzy, 1.0); } void main() { gl_FragColor = getColor(); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = mov %1 (0x3f800000)
    16     %3 = f2fmp %2
    16x4   %4 = mov %3.xxxx
    16x4   %5 = vec4 %0.x, %0.y, %0.z, %4.w
    32     %6 = deref_var &v (shader_in mediump vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = f2fmp %7
    16x3   %9 = mov %8.wzy
    16x4  %10 = mov %9.xyzx
    16x4  %11 = vec4 %10.x, %10.y, %10.z, %5.w
    16x4  %12 = mov %11
    32x4  %13 = f2f32 %12
    32x4  %14 = mov %13
    32x4  %15 = mov %14
    32    %16 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %17 = mov %15
    16x4  %18 = f2fmp %17
    32x4  %19 = f2f32 %18
                @store_deref (%16, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* `if (true) return`: the return is the last statement, no flag; a mediump constructor returned through lowerp */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; vec4 getColor() { if (true) return vec4(v.xyz, 1.0); return vec4(v.wzy, 1.0); } void main() { gl_FragColor = getColor(); }",
        mesa: r#"impl main {
    block b0:   // preds:
    16x4   %0 = undefined
    32     %1 = load_const (0x3f800000 = 1.000000)
    32     %2 = mov %1 (0x3f800000)
    16     %3 = f2fmp %2
    16x4   %4 = mov %3.xxxx
    16x4   %5 = vec4 %0.x, %0.y, %0.z, %4.w
    32     %6 = deref_var &v (shader_in mediump vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    16x4   %8 = f2fmp %7
    16x3   %9 = mov %8.xyz
    16x4  %10 = mov %9.xyzx
    16x4  %11 = vec4 %10.x, %10.y, %10.z, %5.w
    16x4  %12 = mov %11
    32x4  %13 = f2f32 %12
    32x4  %14 = mov %13
    32x4  %15 = mov %14
    32    %16 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %17 = mov %15
    16x4  %18 = f2fmp %17
    32x4  %19 = f2f32 %18
                @store_deref (%16, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#,
    },
    /* a constant argument that is one IR value with another call's and with the body's literal 0.0 (the front end makes one constant of equal literals): each call's parameter is stored from the constant, the literal read as a constant (user_calls.rs `check_values`, `operands`) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform vec3 u; uniform vec3 w; varying vec4 v; float f(vec3 a, vec3 b) { return a == b ? 1.0 : 0.0; } void main() { float r = v.x; r *= f(u, vec3(0.0)); r *= f(w, vec3(0.0)); gl_FragColor = vec4(r); }",
        mesa: r#"impl main {
    block b0:   // preds:
    32x3   %0 = load_const (0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000)
    32x3   %1 = load_const (0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000)
    32     %2 = deref_var &v (shader_in mediump vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    16x4   %4 = f2fmp %3
    16     %5 = mov %4.x
    32     %6 = deref_var &u (uniform mediump f16vec3)
    16x3   %7 = @load_deref (%6) (access=none)
    32x3   %8 = f2f32 %7
    32x3   %9 = mov %0 (0x0, 0x0, 0x0)
    32    %10 = load_const (0x3f800000 = 1.000000)
    32    %11 = load_const (0x00000000 = 0.000000)
    32x3  %12 = mov %8
    16x3  %13 = f2fmp %12
    32x3  %14 = mov %9
    16x3  %15 = f2fmp %14
    1     %16 = ball_fequal3 %13, %15 // preserve:inf,nan
                // succs: b1 b2
    if %16 {
        block b1:   // preds: b0
        32    %17 = mov %10 (0x3f800000)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %18 = mov %11 (0x0)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %19 = phi b1: %17, b2: %18
    32    %20 = mov %19
    32    %21 = mov %20
    16    %22 = mov %5
    32    %23 = mov %21
    16    %24 = f2fmp %23
    16    %25 = fmul %22, %24
    32    %26 = deref_var &w (uniform mediump f16vec3)
    16x3  %27 = @load_deref (%26) (access=none)
    32x3  %28 = f2f32 %27
    32x3  %29 = mov %1 (0x0, 0x0, 0x0)
    32    %30 = load_const (0x3f800000 = 1.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32x3  %32 = mov %28
    16x3  %33 = f2fmp %32
    32x3  %34 = mov %29
    16x3  %35 = f2fmp %34
    1     %36 = ball_fequal3 %33, %35 // preserve:inf,nan
                // succs: b4 b5
    if %36 {
        block b4:   // preds: b3
        32    %37 = mov %30 (0x3f800000)
                    // succs: b6
    } else {
        block b5:   // preds: b3
        32    %38 = mov %31 (0x0)
                    // succs: b6
    }
    block b6:   // preds: b4 b5
    32    %39 = phi b4: %37, b5: %38
    32    %40 = mov %39
    32    %41 = mov %40
    16    %42 = mov %25
    32    %43 = mov %41
    16    %44 = f2fmp %43
    16    %45 = fmul %42, %44
    32    %46 = deref_var &gl_FragColor (shader_out mediump vec4)
    16    %47 = mov %45
    16x4  %48 = mov %47.xxxx
    32x4  %49 = f2f32 %48
                @store_deref (%46, %49) (wrmask=xyzw, access=none)
                // succs: b7
    block b7:
}
"#,
    },
];

/// Each case's translation is Mesa's at the `ssa` point.
#[test]
fn calls_match_mesa_at_the_ssa_point() {
    for c in CASES {
        let ours = match at_ssa(c.stage, c.src, &hand_partner(c.stage, c.src)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(&parse::impl_of(c.mesa)), "{}\n{ours}", c.src);
    }
}

/// A callee's return inside a loop is translated, not refused:
/// nir_lower_returns' `return` flag, its break out of the loop and the
/// predicated rest (cf.rs's lower_returns; byte-equal to Mesa in
/// tests/mali_snir_retloop.rs).
#[test]
fn a_return_inside_a_loop_takes_nir_lower_returns_flag() {
    let src = "precision highp float; precision highp int; uniform vec4 u; varying vec4 v; \
               float f(float x) { for (int i = 0; i < 4; i++) { if (x > float(i)) return x; } return 0.0; } \
               void main() { gl_FragColor = vec4(f(u.x)); }";
    let ours = match at_ssa(SHC_STAGE_FRAGMENT, src, &hand_partner(SHC_STAGE_FRAGMENT, src)) {
        Ok(t) => t,
        Err(e) => panic!("{src}: refused: {e}"),
    };
    assert!(ours.contains("loop"), "{ours}");
    assert!(ours.contains("break"), "{ours}");
}

/// A void function's return before its end is nir_lower_returns' flag,
/// false at the callee's top and true at the return, the rest under it
/// (byte-equal to Mesa in tests/mali_snir/snrf.rs).
#[test]
fn a_void_function_s_early_return_is_predicated() {
    let src = "precision highp float; precision highp int; uniform vec4 u; varying vec4 v; \
               void f(float x) { gl_FragColor = u; if (x > 0.5) return; gl_FragColor = vec4(x); } void main() { f(u.x); }";
    let ours = at_ssa(SHC_STAGE_FRAGMENT, src, &hand_partner(SHC_STAGE_FRAGMENT, src));
    let ours = ours.unwrap_or_else(|e| panic!("{src}: refused: {e}"));
    assert!(ours.contains("= load_const (true)") && ours.contains("= load_const (false)"), "{ours}");
}

/// The calls the translation does not build are refused by name.
#[test]
fn call_shapes_outside_the_rules_are_refused_by_name() {
    let fs = |decls: &str, body: &str| {
        std::format!("precision highp float; precision highp int; uniform vec4 u; varying vec4 v; {decls} void main() {{ {body} }}")
    };
    let cases: &[(String, &str)] = &[
        /* a value's early return whose return_tmp nothing reads */
        (
            fs("float f(float x) { if (x > 0.5) return 1.0; gl_FragColor = vec4(x); return 0.0; }", "f(u.x);"),
            "a function that returns a value before its end, called as a statement",
        ),
        /* a structure's return_tmp stored at two places */
        (
            fs(
                "struct S { float a; vec2 b; }; S f(float x) { if (x > 0.5) return S(x, u.xy); return S(1.0, u.yz); }",
                "S s = f(u.x); gl_FragColor = vec4(s.a, s.b, 1.0);",
            ),
            "a function that returns a structure or an array before its end",
        ),
        /* the front end folds a constant argument through the parameter */
        (
            fs(
                "vec3 t(vec4 a, vec4 b) { return b.xyz / b.w - a.xyz / a.w; }",
                "gl_FragColor = vec4(t(u, vec4(0.0, 0.0, 0.0, 1.0)), 1.0);",
            ),
            "a parameter's read no operation takes",
        ),
        /* the sampler parameter is the uniform's deref (user_calls.rs,
         * tests/mali_snir_params.rs); the look-up grafted into the result
         * reads the coordinate parameter's local (tex.rs) */
        (
            fs("vec4 look(sampler2D t, vec2 p) { return texture2D(t, p); }", "gl_FragColor = look(s, v.xy);")
                .replace("uniform vec4 u;", "uniform vec4 u; uniform sampler2D s;"),
            "a grafted right-hand side whose look-up reads a local",
        ),
        /* GLSL's inout_tmp */
        (
            fs("void split(float k, out float a) { a = k * 0.5; }", "vec4 c = u; split(u.x, c.y); gl_FragColor = c;"),
            "an out or inout argument that is not a whole variable",
        ),
        /* a matrix parameter's argument that is a constructor of no
         * constants: ast_function.cpp's mat_ctor temporary
         * (matrix_params.rs) */
        (
            fs("float f(mat2 m) { return m[0].x + m[1].y; }", "gl_FragColor = vec4(f(mat2(u)));"),
            "a matrix argument that is a constructor of no constants",
        ),
        /* return_tmp is never stored */
        (
            fs("float f(float x) { gl_FragColor = vec4(x); }", "f(u.x);"),
            "a function that ends without returning a value",
        ),
        /* a vec_ctor in a condition stays a variable */
        (
            fs("", "if (any(bvec2(v))) gl_FragColor = u; else gl_FragColor = v;"),
            "a vector constructor of a converted wider vector in a condition",
        ),
    ];
    for (src, want) in cases {
        let other = hand_partner(SHC_STAGE_FRAGMENT, src);
        match at_ssa(SHC_STAGE_FRAGMENT, src, &other) {
            Err(e) => assert!(e.contains(want), "{src}: {e}, not a refusal for {want:?}"),
            Ok(t) => panic!("{src}: {t}, not a refusal for {want:?}"),
        }
    }
}
