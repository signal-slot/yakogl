// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shapes of #25321 in the translation: the run-time index of
//! aggregates.rs inside control flow and a uniform array read at a
//! run-time index (from_ir/indirect.rs), the samplers
//! declared among the uniforms of the block (uniforms.rs) and a lowered
//! look-up's 32-bit argument (from_ir/tex_args.rs), the `lowerp` read in
//! an if's condition (precision.rs), and the integer sums and products
//! of GLSL's do_rebalance_tree and reassociate_constant (glsl.rs,
//! from_ir/reassoc.rs), and the uniforms of a structure type
//! (from_ir/uniform_structs.rs).
//!
//! Each case's `mesa` text is Mesa 26.2.1's print of the stage, drawn on
//! the drm-shim with the case's `partner` as the program's other stage:
//! the last dump before the stage's first `nir_lower_vars_to_ssa`
//! (from_ir_tests.rs, [`normalise`]). A dump after
//! `nir_inline_functions` still shows the `deref_texture_src` intrinsic:
//! its line is removed and the look-up's first two sources are the deref
//! itself, as `gl_nir_inline_functions` rewrites them (from_ir_tex_tests.rs).

extern crate std;

use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir::{self};
use super::from_ir_tests::{fp16_names, nir_text, normalise};
use super::{mode, PassError, VarId};
use crate::shaderc::online::{codegen, store};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

struct Case {
    stage: u32,
    src: &'static str,
    partner: &'static str,
    mesa: &'static str,
}

const CASES: &[Case] = &[
    Case {
        /* A write at a run-time index inside a loop: one store through the index's deref_array, where the statement stands. */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; varying vec4 v_c; void main() { float a[3]; for (int i = 0; i < 3; i++) { a[i] = a_pos.x * float(i); } v_c = vec4(a[0], a[1], a[2], 1.0); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp int i
    decl_var  INTERP_MODE_NONE none highp float[3] a
    decl_var  INTERP_MODE_NONE none int assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp#2
    decl_var  INTERP_MODE_NONE none int const_temp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none int const_temp#5
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp highp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp int)
    32     %5 = load_const (0x00000003)
                @store_deref (%4, %5 (0x3)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0x3f800000 = 1.000000)
                @store_deref (%8, %9 (1.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#3 (function_temp int)
    32    %11 = load_const (0x00000000)
                @store_deref (%10, %11 (0x0)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp#4 (function_temp int)
    32    %13 = load_const (0x00000001)
                @store_deref (%12, %13 (0x1)) (wrmask=x, access=none)
    32    %14 = deref_var &const_temp#5 (function_temp int)
    32    %15 = load_const (0x00000002)
                @store_deref (%14, %15 (0x2)) (wrmask=x, access=none)
    32    %16 = deref_var &i (function_temp highp int)
    32    %17 = deref_var &const_temp (function_temp int)
    32    %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %19 = deref_var &i (function_temp highp int)
        32    %20 = @load_deref (%19) (access=none)
        32    %21 = deref_var &const_temp#0 (function_temp int)
        32    %22 = @load_deref (%21) (access=none)
        1     %23 = ilt %20, %22
        1     %24 = inot %23
                    // succs: b2 b3
        if %24 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %25 = deref_var &i (function_temp highp int)
        32    %26 = @load_deref (%25) (access=none)
        32    %27 = deref_var &a (function_temp highp float[3])
        32    %28 = deref_array &(*%27)[%26] (function_temp highp float)  // &a[%26]
        32    %29 = deref_var &a_pos (shader_in highp vec4)
        32x4  %30 = @load_deref (%29) (access=none)
        32    %31 = mov %30.x
        32    %32 = deref_var &i (function_temp highp int)
        32    %33 = @load_deref (%32) (access=none)
        32    %34 = i2f32 %33
        32    %35 = fmul %31, %34
                    @store_deref (%28, %35) (wrmask=x, access=none)
        32    %36 = deref_var &i (function_temp highp int)
        32    %37 = deref_var &i (function_temp highp int)
        32    %38 = @load_deref (%37) (access=none)
        32    %39 = deref_var &const_temp#1 (function_temp int)
        32    %40 = @load_deref (%39) (access=none)
        32    %41 = iadd %38, %40
                    @store_deref (%36, %41) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %42 = deref_var &vec_ctor (function_temp highp vec4)
    32    %43 = deref_var &const_temp#2 (function_temp float)
    32    %44 = @load_deref (%43) (access=none)
    32x4  %45 = mov %44.xxxx
                @store_deref (%42, %45) (wrmask=w, access=none)
    32    %46 = deref_var &vec_ctor (function_temp highp vec4)
    32    %47 = deref_var &const_temp#3 (function_temp int)
    32    %48 = @load_deref (%47) (access=none)
    32    %49 = deref_var &a (function_temp highp float[3])
    32    %50 = deref_array &(*%49)[%48] (function_temp highp float)  // &a[%48]
    32    %51 = @load_deref (%50) (access=none)
    32x4  %52 = mov %51.xxxx
                @store_deref (%46, %52) (wrmask=x, access=none)
    32    %53 = deref_var &vec_ctor (function_temp highp vec4)
    32    %54 = deref_var &const_temp#4 (function_temp int)
    32    %55 = @load_deref (%54) (access=none)
    32    %56 = deref_var &a (function_temp highp float[3])
    32    %57 = deref_array &(*%56)[%55] (function_temp highp float)  // &a[%55]
    32    %58 = @load_deref (%57) (access=none)
    32x4  %59 = mov %58.xxxx
                @store_deref (%53, %59) (wrmask=y, access=none)
    32    %60 = deref_var &vec_ctor (function_temp highp vec4)
    32    %61 = deref_var &const_temp#5 (function_temp int)
    32    %62 = @load_deref (%61) (access=none)
    32    %63 = deref_var &a (function_temp highp float[3])
    32    %64 = deref_array &(*%63)[%62] (function_temp highp float)  // &a[%62]
    32    %65 = @load_deref (%64) (access=none)
    32x4  %66 = mov %65.xxxx
                @store_deref (%60, %66) (wrmask=z, access=none)
    32    %67 = deref_var &v_c (shader_out highp vec4)
    32    %68 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %69 = @load_deref (%68) (access=none)
                @store_deref (%67, %69) (wrmask=xyzw, access=none)
    32    %70 = deref_var &gl_Position (shader_out highp vec4)
    32    %71 = deref_var &a_pos (shader_in highp vec4)
    32x4  %72 = @load_deref (%71) (access=none)
                @store_deref (%70, %72) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
    Case {
        /* A write at a run-time index in an if's arm. */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; varying vec4 v_c; uniform int u_i; void main() { vec2 a[2]; a[0] = v_c.xy; a[1] = v_c.zw; if (v_c.x > 0.5) { a[u_i] = vec2(1.0); } gl_FragColor = vec4(a[0], a[1]); }",
        partner: "attribute vec4 a_pos; varying vec4 v_c; void main() { gl_Position = a_pos; v_c = vec4(0.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec2[2] a
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none vec2 const_temp#2
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none int const_temp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x3f000000 = 0.500000)
                @store_deref (%4, %5 (0.500000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp vec2)
    32x2   %7 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
                @store_deref (%6, %7 (1.000000, 1.000000)) (wrmask=xy, access=none)
    32     %8 = deref_var &const_temp#3 (function_temp int)
    32     %9 = load_const (0x00000000)
                @store_deref (%8, %9 (0x0)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#4 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp (function_temp int)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &a (function_temp highp vec2[2])
    32    %15 = deref_array &(*%14)[%13] (function_temp highp vec2)  // &a[%13]
    32    %16 = deref_var &v_c (shader_in highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32x2  %18 = mov %17.xy
                @store_deref (%15, %18) (wrmask=xy, access=none)
    32    %19 = deref_var &const_temp#0 (function_temp int)
    32    %20 = @load_deref (%19) (access=none)
    32    %21 = deref_var &a (function_temp highp vec2[2])
    32    %22 = deref_array &(*%21)[%20] (function_temp highp vec2)  // &a[%20]
    32    %23 = deref_var &v_c (shader_in highp vec4)
    32x4  %24 = @load_deref (%23) (access=none)
    32x2  %25 = mov %24.zw
                @store_deref (%22, %25) (wrmask=xy, access=none)
    32    %26 = deref_var &const_temp#1 (function_temp float)
    32    %27 = @load_deref (%26) (access=none)
    32    %28 = deref_var &v_c (shader_in highp vec4)
    32x4  %29 = @load_deref (%28) (access=none)
    32    %30 = mov %29.x
    1     %31 = flt %27, %30 // preserve:inf
                // succs: b1 b2
    if %31 {
        block b1:   // preds: b0
        32    %32 = deref_var &u_i (uniform mediump int)
        32    %33 = @load_deref (%32) (access=none)
        32    %34 = deref_var &a (function_temp highp vec2[2])
        32    %35 = deref_array &(*%34)[%33] (function_temp highp vec2)  // &a[%33]
        32    %36 = deref_var &const_temp#2 (function_temp vec2)
        32x2  %37 = @load_deref (%36) (access=none)
                    @store_deref (%35, %37) (wrmask=xy, access=none)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %38 = deref_var &vec_ctor (function_temp highp vec4)
    32    %39 = deref_var &const_temp#3 (function_temp int)
    32    %40 = @load_deref (%39) (access=none)
    32    %41 = deref_var &a (function_temp highp vec2[2])
    32    %42 = deref_array &(*%41)[%40] (function_temp highp vec2)  // &a[%40]
    32x2  %43 = @load_deref (%42) (access=none)
    32x4  %44 = mov %43.xyxx
                @store_deref (%38, %44) (wrmask=xy, access=none)
    32    %45 = deref_var &vec_ctor (function_temp highp vec4)
    32    %46 = deref_var &const_temp#4 (function_temp int)
    32    %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &a (function_temp highp vec2[2])
    32    %49 = deref_array &(*%48)[%47] (function_temp highp vec2)  // &a[%47]
    32x2  %50 = @load_deref (%49) (access=none)
    32x4  %51 = mov %50.xxxy
                @store_deref (%45, %51) (wrmask=zw, access=none)
    32    %52 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %53 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %54 = @load_deref (%53) (access=none)
                @store_deref (%52, %54) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    Case {
        /* A sampler declared between two uniforms of the block, both read: the uniforms in the order of the source; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform vec4 a; uniform sampler2D s; uniform vec4 b; varying vec2 v; void main() { gl_FragColor = a + texture2D(s, v) * b; }",
        partner: "attribute vec4 a_pos; varying vec2 v; void main() { gl_Position = a_pos; v = vec2(0.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 texture2D_retval
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &a (uniform highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &s (uniform lowp sampler2D)
    32     %5 = deref_var &v (shader_in highp vec2)
    32x2   %6 = @load_deref (%5) (access=none)
    16x4   %7 = (float16)tex %3 (texture_deref), %3 (sampler_deref), %6 (coord), 2D
    32x4   %8 = f2f32 %7
    32     %9 = deref_var &b (uniform highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x4  %11 = fmul %8, %10
    32x4  %12 = fadd %2, %11
                @store_deref (%0, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A lowered look-up whose coordinate is a 32-bit tree: no subtree lowered, the 16-bit uniform read through f2f32 of the whole read */
        stage: SHC_STAGE_VERTEX,
        src: "attribute highp vec4 a_pos; attribute highp vec4 a_c; varying mediump vec4 v_c; uniform mediump vec3 s_b; uniform sampler2D s; void main() { v_c = texture2D(s, a_c.xy * s_b.xy + s_b.z); gl_Position = a_pos; }",
        partner: "precision mediump float; varying mediump vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 texture2D_retval
    decl_var  INTERP_MODE_NONE none vec3 lowerp
    decl_var  INTERP_MODE_NONE none vec3 lowerp#0
    decl_var  INTERP_MODE_NONE none vec4 lowerp#1
    block b0:   // preds:
    32     %0 = deref_var &v_c (shader_out mediump vec4)
    32     %1 = deref_var &s (uniform lowp sampler2D)
    32     %2 = deref_var &a_c (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32x2   %4 = mov %3.xy
    32     %5 = deref_var &s_b (uniform mediump f16vec3)
    16x3   %6 = @load_deref (%5) (access=none)
    32x3   %7 = f2f32 %6
    32x2   %8 = mov %7.xy
    32x2   %9 = fmul %4, %8
    32    %10 = deref_var &s_b (uniform mediump f16vec3)
    16x3  %11 = @load_deref (%10) (access=none)
    32x3  %12 = f2f32 %11
    32    %13 = mov %12.z
    32x2  %14 = fadd %9, %13.xx
    16x4  %15 = (float16)tex %1 (texture_deref), %1 (sampler_deref), %14 (coord), 2D
    32x4  %16 = f2f32 %15
                @store_deref (%0, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_var &gl_Position (shader_out highp vec4)
    32    %18 = deref_var &a_pos (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
                @store_deref (%17, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A look-up of a highp sampler beside a uniform of the block (was refused, #25284); Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; varying vec4 v; uniform vec4 u; void main() { gl_FragColor = texture2D(s, v.xy) * u; }",
        partner: "attribute vec4 a; varying vec4 v; void main() { gl_Position = a; v = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 texture2D_retval
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &s (uniform highp sampler2D)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x2   %5 = mov %4.xy
    32x4   %6 = (float32)tex %1 (texture_deref), %1 (sampler_deref), %5 (coord), 2D
    32     %7 = deref_var &u (uniform highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x4   %9 = fmul %6, %8
                @store_deref (%0, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A look-up at a level read from a uniform of the block, in a vertex shader */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform float u; varying vec4 v; void main() { gl_Position = a; v = texture2DLod(s, a.xy, u); }",
        partner: "precision highp float; varying vec4 v; void main() { gl_FragColor = v; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 texture2DLod_retval
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &v (shader_out highp vec4)
    32     %4 = deref_var &s (uniform highp sampler2D)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x2   %7 = mov %6.xy
    32     %8 = deref_var &u (uniform highp float)
    32     %9 = @load_deref (%8) (access=none)
    32x4  %10 = (float32)txl %4 (texture_deref), %4 (sampler_deref), %7 (coord), %9 (lod), 2D
                @store_deref (%3, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* Samplers looked up in another order than their declarations': declared in the source's order; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; varying vec4 v; void main() { gl_FragColor = texture2D(t, v.xy) + texture2D(s, v.zw); }",
        partner: "attribute vec4 a; varying vec4 v; void main() { gl_Position = a; v = a; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 texture2D_retval
    decl_var  INTERP_MODE_NONE none highp vec4 texture2D_retval#0
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &t (uniform highp sampler2D)
    32     %3 = deref_var &v (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32x2   %5 = mov %4.xy
    32x4   %6 = (float32)tex %1 (texture_deref), %1 (sampler_deref), %5 (coord), 2D
    32     %7 = deref_var &s (uniform highp sampler2D)
    32     %9 = deref_var &v (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.zw
    32x4  %12 = (float32)tex %7 (texture_deref), %7 (sampler_deref), %11 (coord), 2D
    32x4  %13 = fadd %6, %12
                @store_deref (%0, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* Uniform arrays read at a run-time index, a 16-bit one and a 32-bit one: the index read, then deref_var and deref_array */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float;
uniform mediump int ui;
uniform mediump vec3 u_arr[4];
uniform highp vec2 h_arr[3];
void main() { gl_FragColor = vec4(u_arr[ui], 1.0) + vec4(h_arr[ui], h_arr[ui].x, 0.0); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x00000000 = 0.000000)
                @store_deref (%2, %3 (0.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    16     %7 = f2fmp %6
    16x4   %8 = mov %7.xxxx
                @store_deref (%4, %8) (wrmask=w, access=none)
    32     %9 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %10 = deref_var &ui (uniform mediump int)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = deref_var &u_arr (uniform mediump f16vec3[4])
    32    %13 = deref_array &(*%12)[%11] (uniform mediump f16vec3)  // &u_arr[%11]
    16x3  %14 = @load_deref (%13) (access=none)
    16x4  %15 = mov %14.xyzx
                @store_deref (%9, %15) (wrmask=xyz, access=none)
    32    %16 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %17 = deref_var &const_temp#1 (function_temp float)
    32    %18 = @load_deref (%17) (access=none)
    32x4  %19 = mov %18.xxxx
                @store_deref (%16, %19) (wrmask=w, access=none)
    32    %20 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %21 = deref_var &ui (uniform mediump int)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &h_arr (uniform highp vec2[3])
    32    %24 = deref_array &(*%23)[%22] (uniform highp vec2)  // &h_arr[%22]
    32x2  %25 = @load_deref (%24) (access=none)
    32x4  %26 = mov %25.xyxx
                @store_deref (%20, %26) (wrmask=xy, access=none)
    32    %27 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %28 = deref_var &ui (uniform mediump int)
    32    %29 = @load_deref (%28) (access=none)
    32    %30 = deref_var &h_arr (uniform highp vec2[3])
    32    %31 = deref_array &(*%30)[%29] (uniform highp vec2)  // &h_arr[%29]
    32x2  %32 = @load_deref (%31) (access=none)
    32    %33 = mov %32.x
    32x4  %34 = mov %33.xxxx
                @store_deref (%27, %34) (wrmask=z, access=none)
    32    %35 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %36 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %37 = @load_deref (%36) (access=none)
    32x4  %38 = f2f32 %37
    32    %39 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %40 = @load_deref (%39) (access=none)
    32x4  %41 = fadd %38, %40
                @store_deref (%35, %41) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A uniform array read at a run-time index in a loop, beside a constant operand made first */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform int n; uniform vec4 u[3]; varying vec4 v_c; void main() { vec4 s = vec4(0.0); for (int i = 0; i < n; i++) { s += 0.5 * u[i]; } v_c = s; gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp int i
    decl_var  INTERP_MODE_NONE none highp vec4 s
    decl_var  INTERP_MODE_NONE none vec4 assignment_tmp
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none float const_temp#2
    decl_var  INTERP_MODE_NONE none int const_temp#3
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp highp int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &s (function_temp highp vec4)
    32x4   %3 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
                @store_deref (%2, %3 (0.000000, 0.000000, 0.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &const_temp (function_temp vec4)
    32x4   %5 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
                @store_deref (%4, %5 (0.000000, 0.000000, 0.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp int)
    32     %7 = load_const (0x00000000)
                @store_deref (%6, %7 (0x0)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0x3f000000 = 0.500000)
                @store_deref (%8, %9 (0.500000)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#3 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &s (function_temp highp vec4)
    32    %13 = deref_var &const_temp (function_temp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &i (function_temp highp int)
    32    %16 = deref_var &const_temp#1 (function_temp int)
    32    %17 = @load_deref (%16) (access=none)
                @store_deref (%15, %17) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %18 = deref_var &i (function_temp highp int)
        32    %19 = @load_deref (%18) (access=none)
        32    %20 = deref_var &n (uniform highp int)
        32    %21 = @load_deref (%20) (access=none)
        1     %22 = ilt %19, %21
        1     %23 = inot %22
                    // succs: b2 b3
        if %23 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %24 = deref_var &s (function_temp highp vec4)
        32    %25 = deref_var &s (function_temp highp vec4)
        32x4  %26 = @load_deref (%25) (access=none)
        32    %27 = deref_var &const_temp#2 (function_temp float)
        32    %28 = @load_deref (%27) (access=none)
        32    %29 = deref_var &i (function_temp highp int)
        32    %30 = @load_deref (%29) (access=none)
        32    %31 = deref_var &u (uniform highp vec4[3])
        32    %32 = deref_array &(*%31)[%30] (uniform highp vec4)  // &u[%30]
        32x4  %33 = @load_deref (%32) (access=none)
        32x4  %34 = fmul %28.xxxx, %33
        32x4  %35 = fadd %26, %34
                    @store_deref (%24, %35) (wrmask=xyzw, access=none)
        32    %36 = deref_var &i (function_temp highp int)
        32    %37 = deref_var &i (function_temp highp int)
        32    %38 = @load_deref (%37) (access=none)
        32    %39 = deref_var &const_temp#3 (function_temp int)
        32    %40 = @load_deref (%39) (access=none)
        32    %41 = iadd %38, %40
                    @store_deref (%36, %41) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %42 = deref_var &v_c (shader_out highp vec4)
    32    %43 = deref_var &s (function_temp highp vec4)
    32x4  %44 = @load_deref (%43) (access=none)
                @store_deref (%42, %44) (wrmask=xyzw, access=none)
    32    %45 = deref_var &gl_Position (shader_out highp vec4)
    32    %46 = deref_var &a_pos (shader_in highp vec4)
    32x4  %47 = @load_deref (%46) (access=none)
                @store_deref (%45, %47) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
    Case {
        /* A 16-bit variable read at 32 bits in an if's condition after the compare's other operand in the IR: its lowerp statement ahead of the condition */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform mediump int n; varying mediump float v; float o = 1.0; void main(){ o = v; if (int(o) > n) gl_FragColor = vec4(1.0); else gl_FragColor = vec4(0.0); }",
        partner: "attribute vec4 a_pos; varying float v; void main() { gl_Position = a_pos; v = float(0.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none float lowerp
    decl_var  INTERP_MODE_NONE none vec4 const_temp
    decl_var  INTERP_MODE_NONE none vec4 const_temp#0
    decl_var  INTERP_MODE_NONE none float assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp#1
    decl_var  INTERP_MODE_NONE none mediump float16_t o
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec4)
    32x4   %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
                @store_deref (%0, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp vec4)
    32x4   %3 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
                @store_deref (%2, %3 (0.000000, 0.000000, 0.000000, 0.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &o (function_temp mediump float16_t)
    16     %5 = load_const (0x3c00 = 1.000000)
                @store_deref (%4, %5 (1.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp float)
    32     %7 = load_const (0x3f800000 = 1.000000)
                @store_deref (%6, %7 (1.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &assignment_tmp (function_temp float)
    32     %9 = deref_var &const_temp#1 (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=x, access=none)
    32    %11 = deref_var &o (function_temp mediump float16_t)
    32    %12 = deref_var &assignment_tmp (function_temp float)
    32    %13 = @load_deref (%12) (access=none)
    16    %14 = f2fmp %13
                @store_deref (%11, %14) (wrmask=x, access=none)
    32    %15 = deref_var &o (function_temp mediump float16_t)
    32    %16 = deref_var &v (shader_in mediump float)
    32    %17 = @load_deref (%16) (access=none)
    16    %18 = f2fmp %17
                @store_deref (%15, %18) (wrmask=x, access=none)
    32    %19 = deref_var &lowerp (function_temp float)
    32    %20 = deref_var &o (function_temp mediump float16_t)
    16    %21 = @load_deref (%20) (access=none)
    32    %22 = f2f32 %21
                @store_deref (%19, %22) (wrmask=x, access=none)
    32    %23 = deref_var &n (uniform mediump int)
    32    %24 = @load_deref (%23) (access=none)
    32    %25 = deref_var &lowerp (function_temp float)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = f2i32 %26
    1     %28 = ilt %24, %27
                // succs: b1 b2
    if %28 {
        block b1:   // preds: b0
        32    %29 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %30 = deref_var &const_temp (function_temp vec4)
        32x4  %31 = @load_deref (%30) (access=none)
                    @store_deref (%29, %31) (wrmask=xyzw, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %32 = deref_var &gl_FragColor (shader_out mediump vec4)
        32    %33 = deref_var &const_temp#0 (function_temp vec4)
        32x4  %34 = @load_deref (%33) (access=none)
                    @store_deref (%32, %34) (wrmask=xyzw, access=none)
                    // succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
",
    },
    Case {
        /* An integer sum of four: do_rebalance_tree balances it as a float one */
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; uniform int a; uniform int b; uniform int c; uniform int d; varying vec4 v_c; void main() { v_c = vec4(float(a + b + c + d)); gl_Position = a_pos; }",
        partner: "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &v_c (shader_out highp vec4)
    32     %1 = deref_var &a (uniform highp int)
    32     %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &b (uniform highp int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = iadd %2, %4
    32     %6 = deref_var &c (uniform highp int)
    32     %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &d (uniform highp int)
    32     %9 = @load_deref (%8) (access=none)
    32    %10 = iadd %7, %9
    32    %11 = iadd %5, %10
    32    %12 = i2f32 %11
    32x4  %13 = mov %12.xxxx
                @store_deref (%0, %13) (wrmask=xyzw, access=none)
    32    %14 = deref_var &gl_Position (shader_out highp vec4)
    32    %15 = deref_var &a_pos (shader_in highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
                @store_deref (%14, %16) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* An integer product with two literals: reassociate_constant swaps the outer literal with the inner product's variable */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform int u; void main(){ gl_FragColor = vec4(u * 2 * 3); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000003)
                @store_deref (%0, %1 (0x3)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000002)
                @store_deref (%2, %3 (0x2)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &const_temp (function_temp int)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp#0 (function_temp int)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = imul %6, %8
    32    %10 = deref_var &u (uniform mediump int)
    32    %11 = @load_deref (%10) (access=none)
    32    %12 = imul %9, %11
    32    %13 = i2f32 %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%4, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A uniform of a structure type and an array of them, read at a constant and at a run-time index: one variable of the type, its members' reads 32-bit and converted in the lowered tree */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float;
struct S { float a; vec3 b; };
uniform S s;
uniform S t[2];
uniform int u_i;
void main() { gl_FragColor = vec4(s.b, s.a) + vec4(t[1].b, t[u_i].a); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor#0
    decl_var  INTERP_MODE_NONE none int const_temp
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000001)
                @store_deref (%0, %1 (0x1)) (wrmask=x, access=none)
    32     %2 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32     %3 = deref_var &s (uniform S)
    32     %4 = deref_struct &%3->b (uniform vec3)  // &s.b
    32x3   %5 = @load_deref (%4) (access=none)
    16x3   %6 = f2fmp %5
    16x4   %7 = mov %6.xyzx
                @store_deref (%2, %7) (wrmask=xyz, access=none)
    32     %8 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32     %9 = deref_var &s (uniform S)
    32    %10 = deref_struct &%9->a (uniform float)  // &s.a
    32    %11 = @load_deref (%10) (access=none)
    16    %12 = f2fmp %11
    16x4  %13 = mov %12.xxxx
                @store_deref (%8, %13) (wrmask=w, access=none)
    32    %14 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32    %15 = deref_var &const_temp (function_temp int)
    32    %16 = @load_deref (%15) (access=none)
    32    %17 = deref_var &t (uniform S[2])
    32    %18 = deref_array &(*%17)[%16] (uniform S)  // &t[%16]
    32    %19 = deref_struct &%18->b (uniform vec3)  // &t[%16].b
    32x3  %20 = @load_deref (%19) (access=none)
    16x3  %21 = f2fmp %20
    16x4  %22 = mov %21.xyzx
                @store_deref (%14, %22) (wrmask=xyz, access=none)
    32    %23 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    32    %24 = deref_var &u_i (uniform mediump int)
    32    %25 = @load_deref (%24) (access=none)
    32    %26 = deref_var &t (uniform S[2])
    32    %27 = deref_array &(*%26)[%25] (uniform S)  // &t[%25]
    32    %28 = deref_struct &%27->a (uniform float)  // &t[%25].a
    32    %29 = @load_deref (%28) (access=none)
    16    %30 = f2fmp %29
    16x4  %31 = mov %30.xxxx
                @store_deref (%23, %31) (wrmask=w, access=none)
    32    %32 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %33 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %34 = @load_deref (%33) (access=none)
    32    %35 = deref_var &vec_ctor#0 (function_temp mediump f16vec4)
    16x4  %36 = @load_deref (%35) (access=none)
    16x4  %37 = fadd %34, %36
    32x4  %38 = f2f32 %37
                @store_deref (%32, %38) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    Case {
        /* A mediump member of a uniform structure read alone in a constructor: f2fmp, then f2f32 */
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; struct S { mediump float a; mediump vec3 b; int c; }; uniform S s; void main() { gl_FragColor = vec4(s.a, s.b.y, s.b.z, s.c); }",
        partner: "attribute vec4 a_pos; void main() { gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    block b0:   // preds:
    32     %0 = deref_var &vec_ctor (function_temp highp vec4)
    32     %1 = deref_var &s (uniform S)
    32     %2 = deref_struct &%1->a (uniform float)  // &s.a
    32     %3 = @load_deref (%2) (access=none)
    16     %4 = f2fmp %3
    32     %5 = f2f32 %4
    32x4   %6 = mov %5.xxxx
                @store_deref (%0, %6) (wrmask=x, access=none)
    32     %7 = deref_var &vec_ctor (function_temp highp vec4)
    32     %8 = deref_var &s (uniform S)
    32     %9 = deref_struct &%8->b (uniform vec3)  // &s.b
    32x3  %10 = @load_deref (%9) (access=none)
    16x3  %11 = f2fmp %10
    16    %12 = mov %11.y
    32    %13 = f2f32 %12
    32x4  %14 = mov %13.xxxx
                @store_deref (%7, %14) (wrmask=y, access=none)
    32    %15 = deref_var &vec_ctor (function_temp highp vec4)
    32    %16 = deref_var &s (uniform S)
    32    %17 = deref_struct &%16->b (uniform vec3)  // &s.b
    32x3  %18 = @load_deref (%17) (access=none)
    16x3  %19 = f2fmp %18
    16    %20 = mov %19.z
    32    %21 = f2f32 %20
    32x4  %22 = mov %21.xxxx
                @store_deref (%15, %22) (wrmask=z, access=none)
    32    %23 = deref_var &vec_ctor (function_temp highp vec4)
    32    %24 = deref_var &s (uniform S)
    32    %25 = deref_struct &%24->c (uniform int)  // &s.c
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = i2f32 %26
    32x4  %28 = mov %27.xxxx
                @store_deref (%23, %28) (wrmask=w, access=none)
    32    %29 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %30 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %31 = @load_deref (%30) (access=none)
                @store_deref (%29, %31) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
];

#[test]
fn indirect_access_is_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(c.partner)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}

/// The names of the uniform variables of the translation of `src`, in the
/// order they were declared.
fn uniform_names(stage: u32, src: &str, partner: &str) -> Vec<String> {
    let fp16 = fp16_names(stage, src);
    let _k = store::test_keep();
    store::with_scratch(|s| {
        let l = codegen::lower_source_nir(stage, src.as_bytes(), &[], s).expect("the front end takes it");
        let other = if stage == SHC_STAGE_FRAGMENT { SHC_STAGE_VERTEX } else { SHC_STAGE_FRAGMENT };
        let p = codegen::lower_source_nir(other, partner.as_bytes(), &[], s).expect("the front end takes it");
        let fp16 = |n: &str| fp16.iter().any(|x| x == n);
        let sh = from_ir::shader_of(&l.module, Some(&p.module), &fp16, s).expect("translated");
        (0..sh.num_vars())
            .map(|v| sh.var(VarId(v)))
            .filter(|v| v.mode == mode::UNIFORM)
            .map(|v| v.name.to_string())
            .collect()
    })
    .expect("the scratch arena is free")
}

/// The samplers are declared with the block's uniforms in the order of
/// the source (glsl_to_nir.cpp:186, :442), as Mesa's `decl_var` lines
/// list them; the front end's table lists them last.
#[test]
fn the_samplers_are_declared_in_the_order_of_the_source() {
    let c = &CASES[2];
    assert_eq!(uniform_names(c.stage, c.src, c.partner), ["a", "s", "b"]);
}

/// A projective look-up whose coordinate holds a built-in's call is
/// refused by name: GLSL makes the call once, into its `_retval`.
#[test]
fn a_projective_look_up_of_a_call_is_refused_by_name() {
    let src = "precision mediump float; uniform sampler2D a; varying mediump vec3 b; void main() { gl_FragColor = texture2DProj(a, exp2(b)); }";
    let partner = "attribute vec4 a_pos; varying vec3 b; void main() { gl_Position = a_pos; b = a_pos.xyz; }";
    match nir_text(SHC_STAGE_FRAGMENT, src, Some(partner)) {
        Err(PassError::Refused { shape, .. }) if shape.contains("a projective look-up whose coordinate holds") => {}
        other => panic!("want the projective call's refusal, got {other:?}"),
    }
}

/// A uniform read at a run-time index that is no array of floats or float
/// vectors is refused by name.
#[test]
fn a_uniform_read_at_a_run_time_index_of_ints_is_refused_by_name() {
    let src = "attribute vec4 a_pos; uniform int n; uniform int k[3]; varying vec4 v_c; \
               void main() { v_c = vec4(float(k[n])); gl_Position = a_pos; }";
    let partner = "precision highp float; varying vec4 v_c; void main() { gl_FragColor = v_c; }";
    match nir_text(SHC_STAGE_VERTEX, src, Some(partner)) {
        Err(PassError::Refused { shape, .. }) if shape.contains("a uniform read at a run-time index of other") => {}
        other => panic!("want the run-time index's refusal, got {other:?}"),
    }
}

/// The integer shapes the port does not build are refused by name: a
/// constant moved across a grafted local, and a long sum a function
/// returns.
#[test]
fn integer_reassociation_outside_the_port_is_refused_by_name() {
    let partner = "attribute vec4 a_pos; void main() { gl_Position = a_pos; }";
    let cases: &[(&str, &str)] = &[
        (
            "precision mediump float; uniform int u; void main() { int t = u * 2; gl_FragColor = vec4(t * 3); }",
            "an integer sum or product GLSL's reassociate_constant reorders across a grafted local",
        ),
        (
            "precision mediump float; uniform ivec4 u; int sum(ivec4 v) { return v.x + v.y + v.z + v.w; } \
             void main() { gl_FragColor = vec4(sum(u)); }",
            "a sum or product of three or more integer operations a function returns",
        ),
    ];
    for (src, want) in cases {
        match nir_text(SHC_STAGE_FRAGMENT, src, Some(partner)) {
            Err(PassError::Refused { shape, .. }) if shape.contains(want) => {}
            other => panic!("{src}: want a refusal naming `{want}`, got {other:?}"),
        }
    }
}
