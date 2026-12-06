// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Stages the classifier took only once its link guards were gone
//! (scope.rs), against Mesa's own NIR: each `mesa` text is what Mesa
//! 26.2.1 printed on the drm-shim (`NIR_DEBUG=print_vs`, the committed
//! pair drawn), the last dump before `nir_lower_vars_to_ssa`, as in
//! from_ir_tests.rs.

use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use crate::shaderc::SHC_STAGE_VERTEX;

const CASES: &[Case] = &[
    /* the committed pair deqp_kfold_k4_mod_vec3_float_vs (the link gives
     * the fragment shader the constant `out0`): a `const` initializer read
     * through a swizzle is the constant of `.z`, a float (glsl_const.rs
     * `initializer_lanes`, ast_to_hir.cpp:4870); Mesa's last dump: after
     * nir_lower_var_copies */
    Case {
        stage: SHC_STAGE_VERTEX,
        src: "#version 100
precision highp float;
precision highp int;
attribute highp vec4 dEQP_Position;
varying float out0;

void main()
{
    const float cval = mod(vec3 (87.65), float (3.7)).z;
    out0 = cval;
    gl_Position = dEQP_Position;

}",
        mesa: "\
impl main {
    decl_var  INTERP_MODE_NONE none highp float cval
    decl_var  INTERP_MODE_NONE none float assignment_tmp
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32     %0 = deref_var &cval (function_temp highp float)
    32     %1 = load_const (0x40233340 = 2.550003)
                @store_deref (%0, %1 (2.550003)) (wrmask=x, access=none)
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x40233340 = 2.550003)
                @store_deref (%2, %3 (2.550003)) (wrmask=x, access=none)
    32     %4 = deref_var &out0 (shader_out highp float)
    32     %5 = deref_var &const_temp (function_temp float)
    32     %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=x, access=none)
    32     %7 = deref_var &gl_Position (shader_out highp vec4)
    32     %8 = deref_var &dEQP_Position (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
                @store_deref (%7, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
    },
];

#[test]
fn the_linked_cases_are_mesa_s_nir_before_lower_vars_to_ssa() {
    for c in CASES {
        let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
            Ok(t) => t,
            Err(e) => panic!("{}: refused: {e:?}", c.src),
        };
        assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
    }
}
