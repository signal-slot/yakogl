// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Shapes that met when control flow (from_ir/cf.rs) and 16-bit compares
//! (from_ir/precision.rs) came together: a mediump `?:`, GLSL's
//! `reassociate_constant` through a grafted local (from_ir/reassoc.rs),
//! a fragment shader's int local; against Mesa's own NIR, and the shapes
//! refused by name.
//!
//! Each case's `mesa` text is what Mesa 26.2.1 printed for the case's
//! stage, drawn on the drm-shim with `NIR_DEBUG=print_vs` or `print_fs`
//! (tools/mali/drm_shim_ref.sh): the last dump before the stage's first
//! `nir_lower_vars_to_ssa`, with the other stage from_ir_tests.rs's
//! `hand_partner`. The texts are compared after from_ir_tests.rs's
//! normalisation.

extern crate std;

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const CASES: &[Case] = &[
    /* a ?: of two mediump locals: conditional_tmp is mediump (find_lowerable_rvalues, lower_precision.cpp:585-608) and so 16-bit (lower_variables_visitor, :1018-1060) */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; varying vec4 v; void main() { float a = v.x; float b = v.y; float r = v.z > 0.5 ? a : b; gl_FragColor = vec4(r); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump float16_t r
    decl_var  INTERP_MODE_NONE none mediump float16_t b
    decl_var  INTERP_MODE_NONE none mediump float16_t a
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#0
    decl_var  INTERP_MODE_NONE none mediump float16_t conditional_tmp
    decl_var  INTERP_MODE_NONE none float16_t const_temp
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp#1
    block b0:   // preds:
    32     %0 = deref_var &const_temp (function_temp float16_t)
    16     %1 = load_const (0x3800 = 0.500000)
                @store_deref (%0, %1 (0.500000)) (wrmask=x, access=none)
    32     %2 = deref_var &a (function_temp mediump float16_t)
    32     %3 = deref_var &v (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x4   %5 = f2fmp %4
    16     %6 = mov %5.x
                @store_deref (%2, %6) (wrmask=x, access=none)
    32     %7 = deref_var &b (function_temp mediump float16_t)
    32     %8 = deref_var &v (shader_in mediump vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    16x4  %10 = f2fmp %9
    16    %11 = mov %10.y
                @store_deref (%7, %11) (wrmask=x, access=none)
    32    %12 = deref_var &const_temp (function_temp float16_t)
    16    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &v (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    16x4  %16 = f2fmp %15
    16    %17 = mov %16.z
    1     %18 = flt %13, %17 // preserve:inf
                // succs: b1 b2
    if %18 {
        block b1:   // preds: b0
        32    %19 = deref_var &conditional_tmp (function_temp mediump float16_t)
        32    %20 = deref_var &a (function_temp mediump float16_t)
        16    %21 = @load_deref (%20) (access=none)
                    @store_deref (%19, %21) (wrmask=x, access=none)
                    // succs: b3
    } else {
        block b2:   // preds: b0
        32    %22 = deref_var &conditional_tmp (function_temp mediump float16_t)
        32    %23 = deref_var &b (function_temp mediump float16_t)
        16    %24 = @load_deref (%23) (access=none)
                    @store_deref (%22, %24) (wrmask=x, access=none)
                    // succs: b3
    }
    block b3:   // preds: b1 b2
    32    %25 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %26 = deref_var &conditional_tmp (function_temp mediump float16_t)
    16    %27 = @load_deref (%26) (access=none)
    16x4  %28 = mov %27.xxxx
    32x4  %29 = f2f32 %28
                @store_deref (%25, %29) (wrmask=xyzw, access=none)
                // succs: b4
    block b4:
}
",
    },
    /* a fragment shader's int local has the default word in force, mediump (ast_to_hir.cpp:2764-2800), at 32 bits */
    Case {
        stage: SHC_STAGE_FRAGMENT,
        src: "precision mediump float; uniform vec4 u; void main() { float acc = u.y; for (int i = 0; i < 2; i++) { acc = acc + u.x; } gl_FragColor = vec4(acc); }",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none mediump int i
    decl_var  INTERP_MODE_NONE none mediump float16_t acc
    decl_var  INTERP_MODE_NONE none mediump float16_t assignment_tmp
    decl_var  INTERP_MODE_NONE none int assignment_tmp#0
    decl_var  INTERP_MODE_NONE none int const_temp
    decl_var  INTERP_MODE_NONE none int const_temp#1
    decl_var  INTERP_MODE_NONE none int const_temp#2
    block b0:   // preds:
    32     %0 = deref_var &i (function_temp mediump int)
    32     %1 = load_const (0x00000000)
                @store_deref (%0, %1 (0x0)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp int)
    32     %3 = load_const (0x00000000)
                @store_deref (%2, %3 (0x0)) (wrmask=x, access=none)
    32     %4 = deref_var &const_temp#1 (function_temp int)
    32     %5 = load_const (0x00000002)
                @store_deref (%4, %5 (0x2)) (wrmask=x, access=none)
    32     %6 = deref_var &const_temp#2 (function_temp int)
    32     %7 = load_const (0x00000001)
                @store_deref (%6, %7 (0x1)) (wrmask=x, access=none)
    32     %8 = deref_var &acc (function_temp mediump float16_t)
    32     %9 = deref_var &u (uniform mediump f16vec4)
    16x4  %10 = @load_deref (%9) (access=none)
    16    %11 = mov %10.y
                @store_deref (%8, %11) (wrmask=x, access=none)
    32    %12 = deref_var &i (function_temp mediump int)
    32    %13 = deref_var &const_temp (function_temp int)
    32    %14 = @load_deref (%13) (access=none)
                @store_deref (%12, %14) (wrmask=x, access=none)
                // succs: b1
    loop {
        block b1:   // preds: b0 b4
        32    %15 = deref_var &i (function_temp mediump int)
        32    %16 = @load_deref (%15) (access=none)
        32    %17 = deref_var &const_temp#1 (function_temp int)
        32    %18 = @load_deref (%17) (access=none)
        1     %19 = ilt %16, %18
        1     %20 = inot %19
                    // succs: b2 b3
        if %20 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:   // preds: b3
        32    %21 = deref_var &acc (function_temp mediump float16_t)
        32    %22 = deref_var &acc (function_temp mediump float16_t)
        16    %23 = @load_deref (%22) (access=none)
        32    %24 = deref_var &u (uniform mediump f16vec4)
        16x4  %25 = @load_deref (%24) (access=none)
        16    %26 = mov %25.x
        16    %27 = fadd %23, %26
                    @store_deref (%21, %27) (wrmask=x, access=none)
        32    %28 = deref_var &i (function_temp mediump int)
        32    %29 = deref_var &i (function_temp mediump int)
        32    %30 = @load_deref (%29) (access=none)
        32    %31 = deref_var &const_temp#2 (function_temp int)
        32    %32 = @load_deref (%31) (access=none)
        32    %33 = iadd %30, %32
                    @store_deref (%28, %33) (wrmask=x, access=none)
                    // succs: b1
    }
    block b5:   // preds: b2
    32    %34 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %35 = deref_var &acc (function_temp mediump float16_t)
    16    %36 = @load_deref (%35) (access=none)
    16x4  %37 = mov %36.xxxx
    32x4  %38 = f2f32 %37
                @store_deref (%34, %38) (wrmask=xyzw, access=none)
                // succs: b6
    block b6:
}
",
    },
];

/// The translation of each case gives Mesa's NIR, after the normalisation.
#[test]
fn joined_shapes_are_mesa_s_nir() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}
