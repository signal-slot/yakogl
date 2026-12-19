// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation's built-in constants (from_ir/builtin_consts.rs) and
//! indices the front end folded (from_ir/folded_index.rs) against Mesa's
//! own NIR.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, as in from_ir_tests.rs, with the other stage
//! from_ir_tests.rs's `hand_partner`. The texts are compared after
//! from_ir_tests.rs's normalisation. A case reads only built-in constants
//! whose limit is Mesa's too (`gl_MaxVertexAttribs`, 16 on both drivers): the
//! initializer's `load_const` is the driver's limit. The words of the
//! dEQP-GLES2 programs of every ES 1.00 built-in constant and of the
//! folded index are compared in tests/mali_snir_builtinconst.rs.

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const CASES: &[Case] = &[
    /* gl_MaxVertexAttribs read at run time: a mediump int variable of its
     * own, its initializer stored after main's const_temps and before the
     * global g's; the literal 16 beside it is a const_temp of its own; the
     * constructor float(gl_MaxVertexAttribs) is folded (a const_temp of
     * the vec_ctor's constant lanes); Mesa's last dump: after
     * nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "attribute vec4 a_pos; varying vec4 v; float g = 2.0; void main() { int t = gl_MaxVertexAttribs + 16 + int(a_pos.y * g); v = vec4(float(t), float(gl_MaxVertexAttribs), 0.0, 1.0); gl_Position = a_pos; }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp int t
    decl_var  INTERP_MODE_NONE none highp int assignment_tmp
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none vec3 const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none float assignment_tmp#1
    decl_var  INTERP_MODE_NONE none float const_temp#2
    decl_var  INTERP_MODE_NONE none mediump int gl_MaxVertexAttribs
    decl_var  INTERP_MODE_NONE none highp float g
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp vec3)
    32x3   %1 = load_const (0x41800000, 0x00000000, 0x3f800000) = (16.000000, 0.000000, 1.000000)
                @store_deref (%0, %1 (16.000000, 0.000000, 1.000000)) (wrmask=xyz, access=none)
    32     %2 = deref_var &const_temp#0 (function_temp int)
    32     %3 = load_const (0x00000010 = 16)
                @store_deref (%2, %3 (0x10)) (wrmask=x, access=none)
    32     %4 = deref_var &gl_MaxVertexAttribs (function_temp mediump int)
    32     %5 = load_const (0x00000010 = 16)
                @store_deref (%4, %5 (0x10)) (wrmask=x, access=none)
    32     %6 = deref_var &g (function_temp highp float)
    32     %7 = load_const (0x40000000 = 2.000000)
                @store_deref (%6, %7 (2.000000)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0x40000000 = 2.000000)
                @store_deref (%8, %9 (2.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &assignment_tmp#1 (function_temp float)
    32    %11 = deref_var &const_temp#2 (function_temp float)
    32    %12 = @load_deref (%11) (access=none)
                @store_deref (%10, %12) (wrmask=x, access=none)
    32    %13 = deref_var &g (function_temp highp float)
    32    %14 = deref_var &assignment_tmp#1 (function_temp float)
    32    %15 = @load_deref (%14) (access=none)
                @store_deref (%13, %15) (wrmask=x, access=none)
    32    %16 = deref_var &vec_ctor (function_temp highp vec4)
    32    %17 = deref_var &const_temp (function_temp vec3)
    32x3  %18 = @load_deref (%17) (access=none)
    32x4  %19 = mov %18.xxyz
                @store_deref (%16, %19) (wrmask=yzw, access=none)
    32    %20 = deref_var &vec_ctor (function_temp highp vec4)
    32    %21 = deref_var &gl_MaxVertexAttribs (function_temp mediump int)
    32    %22 = @load_deref (%21) (access=none)
    32    %23 = deref_var &const_temp#0 (function_temp int)
    32    %24 = @load_deref (%23) (access=none)
    32    %25 = iadd %22, %24
    32    %26 = deref_var &a_pos (shader_in highp vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32    %28 = mov %27.y
    32    %29 = deref_var &g (function_temp highp float)
    32    %30 = @load_deref (%29) (access=none)
    32    %31 = fmul %28, %30
    32    %32 = f2i32 %31
    32    %33 = iadd %25, %32
    32    %34 = i2f32 %33
    32x4  %35 = mov %34.xxxx
                @store_deref (%20, %35) (wrmask=x, access=none)
    32    %36 = deref_var &v (shader_out highp vec4)
    32    %37 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %38 = @load_deref (%37) (access=none)
                @store_deref (%36, %38) (wrmask=xyzw, access=none)
    32    %39 = deref_var &gl_Position (shader_out highp vec4)
    32    %40 = deref_var &a_pos (shader_in highp vec4)
    32x4  %41 = @load_deref (%40) (access=none)
                @store_deref (%39, %41) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
    /* a[i++] with i known (from_ir/folded_index.rs): _post_incdec_tmp = i
     * before the step i = i + 1, then the element at the copy's read, made
     * before the right-hand side; Mesa's last dump: after
     * nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float a[4]; int i = 1; a[0] = v.x; a[i++] = 1.0; a[i++] = v.y * 2.0; gl_FragColor = vec4(a[0], a[1], a[2], 1.0); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none mediump float16_t[4] a
    decl_var  INTERP_MODE_NONE none int assignment_tmp
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#0
    decl_var  INTERP_MODE_NONE none highp int _post_incdec_tmp
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none float const_temp#2
    decl_var  INTERP_MODE_NONE none highp int _post_incdec_tmp#3
    decl_var  INTERP_MODE_NONE none int const_temp#4
    decl_var  INTERP_MODE_NONE none float16_t const_temp#5
    decl_var  INTERP_MODE_NONE none mediump f16vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp#6
    decl_var  INTERP_MODE_NONE none int const_temp#7
    decl_var  INTERP_MODE_NONE none int const_temp#8
    decl_var  INTERP_MODE_NONE none int const_temp#9
    decl_var  INTERP_MODE_NONE none vec4 lowerp
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000001)
                @store_deref (%0, %1 (0x1)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000001)
                @store_deref (%2, %3 (0x1)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#0 (function_temp int)
    32     %5 = load_const (0x00000000)
                @store_deref (%4, %5 (0x0)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#1 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &const_temp#2 (function_temp float)
    32     %9 = load_const (0x3f800000 = 1.000000)
                @store_deref (%8, %9 (1.000000)) (wrmask=x, access=none)
    32    %10 = deref_var &const_temp#4 (function_temp int)
    32    %11 = load_const (0x00000001)
                @store_deref (%10, %11 (0x1)) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp#5 (function_temp float16_t)
    16    %13 = load_const (0x4000 = 2.000000)
                @store_deref (%12, %13 (2.000000)) (wrmask=x, access=none)
    32    %14 = deref_var &const_temp#6 (function_temp float)
    32    %15 = load_const (0x3f800000 = 1.000000)
                @store_deref (%14, %15 (1.000000)) (wrmask=x, access=none)
    32    %16 = deref_var &const_temp#7 (function_temp int)
    32    %17 = load_const (0x00000000)
                @store_deref (%16, %17 (0x0)) (wrmask=x, access=none)
    32    %18 = deref_var &const_temp#8 (function_temp int)
    32    %19 = load_const (0x00000001)
                @store_deref (%18, %19 (0x1)) (wrmask=x, access=none)
    32    %20 = deref_var &const_temp#9 (function_temp int)
    32    %21 = load_const (0x00000002)
                @store_deref (%20, %21 (0x2)) (wrmask=x, access=none)
    32    %22 = deref_var &i (function_temp mediump int)
    32    %23 = deref_var &const_temp (function_temp int)
    32    %24 = @load_deref (%23) (access=none)
                @store_deref (%22, %24) (wrmask=x, access=none)
    32    %25 = deref_var &const_temp#0 (function_temp int)
    32    %26 = @load_deref (%25) (access=none)
    32    %27 = deref_var &a (function_temp mediump float16_t[4])
    32    %28 = deref_array &(*%27)[%26] (function_temp mediump float16_t)  // &a[%26]
    32    %29 = deref_var &v (shader_in mediump vec4)
    32x4  %30 = @load_deref (%29) (access=none)
    16x4  %31 = f2fmp %30
    16    %32 = mov %31.x
                @store_deref (%28, %32) (wrmask=x, access=none)
    32    %33 = deref_var &_post_incdec_tmp (function_temp highp int)
    32    %34 = deref_var &i (function_temp mediump int)
    32    %35 = @load_deref (%34) (access=none)
                @store_deref (%33, %35) (wrmask=x, access=none)
    32    %36 = deref_var &i (function_temp mediump int)
    32    %37 = deref_var &i (function_temp mediump int)
    32    %38 = @load_deref (%37) (access=none)
    32    %39 = deref_var &const_temp#1 (function_temp int)
    32    %40 = @load_deref (%39) (access=none)
    32    %41 = iadd %38, %40
                @store_deref (%36, %41) (wrmask=x, access=none)
    32    %42 = deref_var &_post_incdec_tmp (function_temp highp int)
    32    %43 = @load_deref (%42) (access=none)
    32    %44 = deref_var &a (function_temp mediump float16_t[4])
    32    %45 = deref_array &(*%44)[%43] (function_temp mediump float16_t)  // &a[%43]
    32    %46 = deref_var &const_temp#2 (function_temp float)
    32    %47 = @load_deref (%46) (access=none)
    16    %48 = f2fmp %47
                @store_deref (%45, %48) (wrmask=x, access=none)
    32    %49 = deref_var &_post_incdec_tmp#3 (function_temp highp int)
    32    %50 = deref_var &i (function_temp mediump int)
    32    %51 = @load_deref (%50) (access=none)
                @store_deref (%49, %51) (wrmask=x, access=none)
    32    %52 = deref_var &i (function_temp mediump int)
    32    %53 = deref_var &i (function_temp mediump int)
    32    %54 = @load_deref (%53) (access=none)
    32    %55 = deref_var &const_temp#4 (function_temp int)
    32    %56 = @load_deref (%55) (access=none)
    32    %57 = iadd %54, %56
                @store_deref (%52, %57) (wrmask=x, access=none)
    32    %58 = deref_var &_post_incdec_tmp#3 (function_temp highp int)
    32    %59 = @load_deref (%58) (access=none)
    32    %60 = deref_var &a (function_temp mediump float16_t[4])
    32    %61 = deref_array &(*%60)[%59] (function_temp mediump float16_t)  // &a[%59]
    32    %62 = deref_var &v (shader_in mediump vec4)
    32x4  %63 = @load_deref (%62) (access=none)
    16x4  %64 = f2fmp %63
    16    %65 = mov %64.y
    32    %66 = deref_var &const_temp#5 (function_temp float16_t)
    16    %67 = @load_deref (%66) (access=none)
    16    %68 = fmul %65, %67
                @store_deref (%61, %68) (wrmask=x, access=none)
    32    %69 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %70 = deref_var &const_temp#6 (function_temp float)
    32    %71 = @load_deref (%70) (access=none)
    16    %72 = f2fmp %71
    16x4  %73 = mov %72.xxxx
                @store_deref (%69, %73) (wrmask=w, access=none)
    32    %74 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %75 = deref_var &const_temp#7 (function_temp int)
    32    %76 = @load_deref (%75) (access=none)
    32    %77 = deref_var &a (function_temp mediump float16_t[4])
    32    %78 = deref_array &(*%77)[%76] (function_temp mediump float16_t)  // &a[%76]
    16    %79 = @load_deref (%78) (access=none)
    16x4  %80 = mov %79.xxxx
                @store_deref (%74, %80) (wrmask=x, access=none)
    32    %81 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %82 = deref_var &const_temp#8 (function_temp int)
    32    %83 = @load_deref (%82) (access=none)
    32    %84 = deref_var &a (function_temp mediump float16_t[4])
    32    %85 = deref_array &(*%84)[%83] (function_temp mediump float16_t)  // &a[%83]
    16    %86 = @load_deref (%85) (access=none)
    16x4  %87 = mov %86.xxxx
                @store_deref (%81, %87) (wrmask=y, access=none)
    32    %88 = deref_var &vec_ctor (function_temp mediump f16vec4)
    32    %89 = deref_var &const_temp#9 (function_temp int)
    32    %90 = @load_deref (%89) (access=none)
    32    %91 = deref_var &a (function_temp mediump float16_t[4])
    32    %92 = deref_array &(*%91)[%90] (function_temp mediump float16_t)  // &a[%90]
    16    %93 = @load_deref (%92) (access=none)
    16x4  %94 = mov %93.xxxx
                @store_deref (%88, %94) (wrmask=z, access=none)
    32    %95 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %96 = deref_var &vec_ctor (function_temp mediump f16vec4)
    16x4  %97 = @load_deref (%96) (access=none)
    32x4  %98 = f2f32 %97
                @store_deref (%95, %98) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
];

/// Each case is Mesa's NIR before `nir_lower_vars_to_ssa`, line for line
/// after the normalisation.
#[test]
fn builtin_constants_and_folded_indices_are_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}
