// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation's texture look-ups (from_ir/tex.rs) against Mesa's own
//! NIR.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's stage
//! (the program `src` and `partner` drawn on the drm-shim with
//! `NIR_DEBUG=print_vs,print_fs`, tools/mali/drm_shim_ref.sh): the stage's
//! last dump before its first `nir_lower_vars_to_ssa`, as in
//! from_ir_tests.rs. Where that dump is the one after
//! `nir_inline_functions`, it still shows the `deref_texture_src`
//! intrinsic, which `gl_nir_inline_functions` removes right after that
//! pass, with no dump of its own (gl_nir_linker.c:160-198): the text here is
//! that dump with the intrinsic's line removed and the look-up's first two
//! sources the deref itself, `(texture_deref)` then `(sampler_deref)`, as
//! the pass rewrites them and as Mesa's next dump of the stage prints them.

extern crate std;
use std::format;

use super::from_ir_tests::nir_text;
#[cfg(not(feature = "report-es2"))]
use super::from_ir_tests::{normalise, Case as HandCase};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// A hand case with the other stage it was drawn with.
#[cfg(not(feature = "report-es2"))]
struct Case {
    stage: u32,
    src: &'static str,
    partner: &'static str,
    mesa: &'static str,
}

#[cfg(not(feature = "report-es2"))]
const CASES: &[Case] = &[
    /* texture2D of a varying; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2D(s, v); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &s (uniform highp sampler2D)
    32    %3 = deref_var &v (shader_in highp vec2)
    32x2  %4 = @load_deref (%3) (access=none)
    32x4  %5 = (float32)tex %1 (texture_deref), %1 (sampler_deref), %4 (coord), 2D
               @store_deref (%0, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* texture2D with a constant bias: txb, the bias a const_temp read after the coordinate; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2D(s, v, 0.5); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f000000 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &s (uniform highp sampler2D)
    32     %5 = deref_var &v (shader_in highp vec2)
    32x2   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &const_temp (function_temp float)
    32     %8 = @load_deref (%7) (access=none)
    32x4   %9 = (float32)txb %3 (texture_deref), %3 (sampler_deref), %6 (coord), %8 (bias), 2D
                @store_deref (%2, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* texture2DProj of a vec3: the coordinate P.xy and the projector P.z, each of its own copy of P; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2DProj(s, v3); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &s (uniform highp sampler2D)
    32     %3 = deref_var &v3 (shader_in highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32x2   %5 = mov %4.xy
    32     %6 = deref_var &v3 (shader_in highp vec3)
    32x3   %7 = @load_deref (%6) (access=none)
    32     %8 = mov %7.z
    32x4   %9 = (float32)tex %1 (texture_deref), %1 (sampler_deref), %5 (coord), %8 (projector), 2D
                @store_deref (%0, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* texture2DProj of a vec4 product: the product made twice, the projector P.w; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2DProj(s, v4 * 2.0); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &s (uniform highp sampler2D)
    32     %7 = deref_var &v4 (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &const_temp (function_temp float)
    32    %10 = @load_deref (%9) (access=none)
    32x4  %11 = fmul %8, %10.xxxx
    32x2  %12 = mov %11.xy
    32    %13 = deref_var &v4 (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = deref_var &const_temp#0 (function_temp float)
    32    %16 = @load_deref (%15) (access=none)
    32x4  %17 = fmul %14, %16.xxxx
    32    %18 = mov %17.w
    32x4  %19 = (float32)tex %5 (texture_deref), %5 (sampler_deref), %12 (coord), %18 (projector), 2D
                @store_deref (%4, %19) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* textureCube, and textureCube with a bias read from a varying's lane; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_FragColor = textureCube(c, v3) + textureCube(c, v3, v4.w); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &c (uniform highp samplerCube)
    32     %3 = deref_var &v3 (shader_in highp vec3)
    32x3   %4 = @load_deref (%3) (access=none)
    32x4   %5 = (float32)tex %1 (texture_deref), %1 (sampler_deref), %4 (coord), Cube
    32     %6 = deref_var &c (uniform highp samplerCube)
    32     %8 = deref_var &v3 (shader_in highp vec3)
    32x3   %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &v4 (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
    32    %12 = mov %11.w
    32x4  %13 = (float32)txb %6 (texture_deref), %6 (sampler_deref), %9 (coord), %12 (bias), Cube
    32x4  %14 = fadd %5, %13
                @store_deref (%0, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a look-up's lane in a product, and a look-up of a product, two samplers in their order; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2D(s, v).x * 2.0 + texture2D(t, v * 0.5); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x3f000000 = 0.500000)
                @store_deref (%2, %3 (0.500000)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &s (uniform highp sampler2D)
    32     %7 = deref_var &v (shader_in highp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
    32x4   %9 = (float32)tex %5 (texture_deref), %5 (sampler_deref), %8 (coord), 2D
    32    %10 = mov %9.x
    32    %11 = deref_var &const_temp (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
    32    %13 = fmul %10, %12
    32    %14 = deref_var &t (uniform highp sampler2D)
    32    %16 = deref_var &v (shader_in highp vec2)
    32x2  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &const_temp#1 (function_temp float)
    32    %19 = @load_deref (%18) (access=none)
    32x2  %20 = fmul %17, %19.xx
    32x4  %21 = (float32)tex %14 (texture_deref), %14 (sampler_deref), %20 (coord), 2D
    32x4  %22 = fadd %13.xxxx, %21
                @store_deref (%4, %22) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* an element of an array of samplers: the int index read first, then the array's deref and the element's; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D sa[2]; varying vec2 v; void main(){ gl_FragColor = texture2D(sa[1], v); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp int)
    32     %1 = load_const (0x00000001)
                @store_deref (%0, %1 (0x1)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &const_temp (function_temp int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &sa (uniform highp sampler2D[2])
    32     %6 = deref_array &(*%5)[%4] (uniform highp sampler2D)  // &sa[%4]
    32     %8 = deref_var &v (shader_in highp vec2)
    32x2   %9 = @load_deref (%8) (access=none)
    32x4  %10 = (float32)tex %6 (texture_deref), %6 (sampler_deref), %9 (coord), 2D
                @store_deref (%2, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* texture2DProj of a vec3 with a bias: txb with the projector; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; uniform float b; void main(){ gl_FragColor = texture2DProj(s, v3, 1.0); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %3 = deref_var &s (uniform highp sampler2D)
    32     %5 = deref_var &v3 (shader_in highp vec3)
    32x3   %6 = @load_deref (%5) (access=none)
    32x2   %7 = mov %6.xy
    32     %8 = deref_var &v3 (shader_in highp vec3)
    32x3   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.z
    32    %11 = deref_var &const_temp (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
    32x4  %13 = (float32)txb %3 (texture_deref), %3 (sampler_deref), %7 (coord), %10 (projector), %12 (bias), 2D
                @store_deref (%2, %13) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a constant times a projective look-up with a bias, and a constructor of a look-up's lane; Mesa's last dump: after nir_inline_functions (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; uniform highp samplerCube c; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_FragColor = 2.0 * texture2DProj(s, v4, v.x) + vec4(texture2D(t, vec2(0.5)).x); }",
        partner: "attribute vec4 a_pos; varying vec2 v; varying vec3 v3; varying vec4 v4; void main(){ gl_Position = a_pos; v = a_pos.xy; v3 = a_pos.xyz; v4 = a_pos; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp vec2)
    32x2   %3 = load_const (0x3f000000, 0x3f000000) = (0.500000, 0.500000)
                @store_deref (%2, %3 (0.500000, 0.500000)) (wrmask=xy, access=none)
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &s (uniform highp sampler2D)
    32     %9 = deref_var &v4 (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.xy
    32    %12 = deref_var &v4 (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32    %14 = mov %13.w
    32    %15 = deref_var &v (shader_in highp vec2)
    32x2  %16 = @load_deref (%15) (access=none)
    32    %17 = mov %16.x
    32x4  %18 = (float32)txb %7 (texture_deref), %7 (sampler_deref), %11 (coord), %14 (projector), %17 (bias), 2D
    32x4  %19 = fmul %6.xxxx, %18
    32    %20 = deref_var &t (uniform highp sampler2D)
    32    %22 = deref_var &const_temp#0 (function_temp vec2)
    32x2  %23 = @load_deref (%22) (access=none)
    32x4  %24 = (float32)tex %20 (texture_deref), %20 (sampler_deref), %23 (coord), 2D
    32    %25 = mov %24.x
    32x4  %26 = mov %25.xxxx
    32x4  %27 = fadd %19, %26
                @store_deref (%4, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a vertex shader's texture2D: tex, no level; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform highp samplerCube c; uniform float u; varying vec4 o; void main(){ gl_Position = a; o = texture2D(s, a.xy); }",
        partner: "precision highp float; varying vec4 o; void main(){ gl_FragColor = o; }",
        mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
               @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32    %3 = deref_var &o (shader_out highp vec4)
    32    %4 = deref_var &s (uniform highp sampler2D)
    32    %5 = deref_var &a (shader_in highp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
    32x2  %7 = mov %6.xy
    32x4  %8 = (float32)tex %4 (texture_deref), %4 (sampler_deref), %7 (coord), 2D
               @store_deref (%3, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
    },
    /* texture2DLod with a constant level; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform highp samplerCube c; uniform float u; varying vec4 o; void main(){ gl_Position = a; o = texture2DLod(s, a.xy, 2.0); }",
        partner: "precision highp float; varying vec4 o; void main(){ gl_FragColor = o; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &a (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &o (shader_out highp vec4)
    32     %6 = deref_var &s (uniform highp sampler2D)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.xy
    32    %10 = deref_var &const_temp (function_temp float)
    32    %11 = @load_deref (%10) (access=none)
    32x4  %12 = (float32)txl %6 (texture_deref), %6 (sampler_deref), %9 (coord), %11 (lod), 2D
                @store_deref (%5, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* texture2DProjLod of a vec3 product and of a vec4, levels from a lane and a constant; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform highp samplerCube c; varying vec4 o; void main(){ gl_Position = a; o = texture2DProjLod(s, a.xyz * 2.0, a.w) + texture2DProjLod(s, a, 1.0); }",
        partner: "precision highp float; varying vec4 o; void main(){ gl_FragColor = o; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x40000000 = 2.000000)
                @store_deref (%0, %1 (2.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp#1 (function_temp float)
    32     %3 = load_const (0x40000000 = 2.000000)
                @store_deref (%2, %3 (2.000000)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#2 (function_temp float)
    32     %5 = load_const (0x3f800000 = 1.000000)
                @store_deref (%4, %5 (1.000000)) (wrmask=x, access=none)
    32     %6 = deref_var &gl_Position (shader_out highp vec4)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &o (shader_out highp vec4)
    32    %10 = deref_var &s (uniform highp sampler2D)
    32    %11 = deref_var &a (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32x3  %13 = mov %12.xyz
    32    %14 = deref_var &const_temp (function_temp float)
    32    %15 = @load_deref (%14) (access=none)
    32x3  %16 = fmul %13, %15.xxx
    32x2  %17 = mov %16.xy
    32    %18 = deref_var &a (shader_in highp vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x3  %20 = mov %19.xyz
    32    %21 = deref_var &const_temp#1 (function_temp float)
    32    %22 = @load_deref (%21) (access=none)
    32x3  %23 = fmul %20, %22.xxx
    32    %24 = mov %23.z
    32    %25 = deref_var &a (shader_in highp vec4)
    32x4  %26 = @load_deref (%25) (access=none)
    32    %27 = mov %26.w
    32x4  %28 = (float32)txl %10 (texture_deref), %10 (sampler_deref), %17 (coord), %24 (projector), %27 (lod), 2D
    32    %29 = deref_var &s (uniform highp sampler2D)
    32    %30 = deref_var &a (shader_in highp vec4)
    32x4  %31 = @load_deref (%30) (access=none)
    32x2  %32 = mov %31.xy
    32    %33 = deref_var &a (shader_in highp vec4)
    32x4  %34 = @load_deref (%33) (access=none)
    32    %35 = mov %34.w
    32    %36 = deref_var &const_temp#2 (function_temp float)
    32    %37 = @load_deref (%36) (access=none)
    32x4  %38 = (float32)txl %29 (texture_deref), %29 (sampler_deref), %32 (coord), %35 (projector), %37 (lod), 2D
    32x4  %39 = fadd %28, %38
                @store_deref (%9, %39) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* textureCubeLod and textureCube in a vertex shader; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform highp samplerCube c; varying vec4 o; void main(){ gl_Position = a; o = textureCubeLod(c, a.xyz, a.w) + textureCube(c, a.xyz); }",
        partner: "precision highp float; varying vec4 o; void main(){ gl_FragColor = o; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &o (shader_out highp vec4)
    32     %4 = deref_var &c (uniform highp samplerCube)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x3   %7 = mov %6.xyz
    32     %8 = deref_var &a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.w
    32x4  %11 = (float32)txl %4 (texture_deref), %4 (sampler_deref), %7 (coord), %10 (lod), Cube
    32    %12 = deref_var &c (uniform highp samplerCube)
    32    %13 = deref_var &a (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32x3  %15 = mov %14.xyz
    32x4  %16 = (float32)tex %12 (texture_deref), %12 (sampler_deref), %15 (coord), Cube
    32x4  %17 = fadd %11, %16
                @store_deref (%3, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* ES 3.00: texture, textureProj and textureLod in a vertex shader; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "#version 300 es\nin vec4 a; uniform highp sampler2D s; out vec4 o; void main(){ gl_Position = a; o = texture(s, a.xy) + textureProj(s, a) + textureLod(s, a.xy, 1.0); }",
        partner: "#version 300 es\nprecision highp float; in vec4 o; out vec4 c; void main(){ c = o; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float)
    32     %1 = load_const (0x3f800000 = 1.000000)
                @store_deref (%0, %1 (1.000000)) (wrmask=x, access=none)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &a (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &o (shader_out highp vec4)
    32     %6 = deref_var &s (uniform highp sampler2D)
    32     %7 = deref_var &a (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.xy
    32x4  %10 = (float32)tex %6 (texture_deref), %6 (sampler_deref), %9 (coord), 2D
    32    %11 = deref_var &s (uniform highp sampler2D)
    32    %12 = deref_var &a (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x2  %14 = mov %13.xy
    32    %15 = deref_var &a (shader_in highp vec4)
    32x4  %16 = @load_deref (%15) (access=none)
    32    %17 = mov %16.w
    32x4  %18 = (float32)tex %11 (texture_deref), %11 (sampler_deref), %14 (coord), %17 (projector), 2D
    32x4  %19 = fadd %10, %18
    32    %20 = deref_var &s (uniform highp sampler2D)
    32    %21 = deref_var &a (shader_in highp vec4)
    32x4  %22 = @load_deref (%21) (access=none)
    32x2  %23 = mov %22.xy
    32    %24 = deref_var &const_temp (function_temp float)
    32    %25 = @load_deref (%24) (access=none)
    32x4  %26 = (float32)txl %20 (texture_deref), %20 (sampler_deref), %23 (coord), %25 (lod), 2D
    32x4  %27 = fadd %19, %26
                @store_deref (%5, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* texture2DProj of a vec4 in a vertex shader; Mesa's last dump: after nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform highp samplerCube c; varying vec4 o; void main(){ gl_Position = a; o = texture2DProj(s, a); }",
        partner: "precision highp float; varying vec4 o; void main(){ gl_FragColor = o; }",
        mesa: "\
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &o (shader_out highp vec4)
    32     %4 = deref_var &s (uniform highp sampler2D)
    32     %5 = deref_var &a (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x2   %7 = mov %6.xy
    32     %8 = deref_var &a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = mov %9.w
    32x4  %11 = (float32)tex %4 (texture_deref), %4 (sampler_deref), %7 (coord), %10 (projector), 2D
                @store_deref (%3, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a look-up and a uniform of the block in one stage: the sampler is no
     * parameter of the block (st/mesa's `add_uniform_to_shader` gives an
     * opaque uniform no storage), so where Mesa declares it among the
     * uniforms moves no word; Mesa's last dump: after nir_inline_functions
     * (deref_texture_src removed as gl_nir_inline_functions does) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision highp float; uniform highp sampler2D s; varying vec4 v; uniform vec4 u; void main() { gl_FragColor = texture2D(s, v.xy) * u; }",
        partner: "attribute vec4 a_pos; varying vec4 v; void main() { gl_Position = a_pos; v = vec4(0.0); }",
        mesa: "\
impl main {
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
    /* the vertex form: texture2DLod whose level is a uniform of the block;
     * Mesa's last dump: after nir_inline_functions */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a; uniform highp sampler2D s; uniform float u; varying vec4 v; void main() { gl_Position = a; v = texture2DLod(s, a.xy, u); }",
        partner: "precision highp float; varying vec4 v; void main() { gl_FragColor = v; }",
        mesa: "\
impl main {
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
];

/// The look-ups are Mesa's NIR before `nir_lower_vars_to_ssa`, line for
/// line after the normalisation.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn the_look_ups_are_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let h = HandCase { stage: c.stage, src: c.src, mesa: c.mesa };
        let ours = match nir_text(h.stage, h.src, Some(c.partner)) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(h.mesa), "{}\n{ours}", c.src);
    }
}

/// A look-up the translation does not build is a refusal by name.
#[test]
fn look_ups_outside_the_rules_are_refused_by_name() {
    let fs = |decls: &str, body: &str| {
        format!(
            "precision highp float; uniform highp sampler2D s; uniform highp sampler2D t; varying vec4 v; {decls} \
             void main() {{ {body} }}"
        )
    };
    #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    let es3 = "#version 300 es\nprecision highp float; uniform highp sampler2DShadow s; in vec2 v; out vec4 o; \
               void main() { o = vec4(texture(s, vec3(v, 0.5))); }";
    let cases: &[(u32, String, &str)] = &[
        (
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = texture2D(t, v.xy) + texture2D(s, v.zw);"),
            "samplers looked up first in another order",
        ),
        (
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = texture2DProj(s, v.xyz);"),
            "a projective coordinate whose width the IR does not keep",
        ),
        (
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = texture2D(s, texture2D(t, v.xy).xy);"),
            "a look-up inside a look-up's argument",
        ),
        (
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = texture2D(s, vec2(0.5) * 2.0);"),
            "a look-up's argument of constants other than a literal",
        ),
        /* a local read once inside a look-up's coordinate is grafted
         * (glsl_ir.rs `grafts`), not one a projective form reads twice,
         * nor one stored in another basic block */
        (
            SHC_STAGE_FRAGMENT,
            fs("", "vec4 p = v * 2.0; gl_FragColor = texture2DProj(s, p);"),
            "a local read once, inside a built-in's argument",
        ),
        (
            SHC_STAGE_FRAGMENT,
            fs("", "vec2 p = v.xy * 2.0; if (v.z > 0.0) discard; gl_FragColor = texture2D(s, p);"),
            "a local read once, inside a built-in's argument",
        ),
        #[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
        (SHC_STAGE_FRAGMENT, es3.into(), "a shadow look-up"),
    ];
    for (stage, src, want) in cases {
        let partner = if *stage == SHC_STAGE_FRAGMENT {
            "attribute vec4 a; varying vec4 v; void main() { gl_Position = a; v = a; }"
        } else {
            "precision highp float; varying vec4 v; void main() { gl_FragColor = v; }"
        };
        let partner = if src.starts_with("#version") {
            "#version 300 es\nin vec4 a; out vec2 v; void main() { gl_Position = a; v = a.xy; }"
        } else {
            partner
        };
        match nir_text(*stage, src, Some(partner)) {
            Err(e) => assert!(format!("{e:?}").contains(want), "{src}: {e:?}, want {want}"),
            Ok(t) => panic!("{src}: translated, want {want}\n{t}"),
        }
    }
}
