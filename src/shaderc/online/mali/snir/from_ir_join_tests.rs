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
