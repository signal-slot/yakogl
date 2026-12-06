// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The uniforms declared in the order of the source (from_ir/uniforms.rs),
//! against Mesa's own NIR: each `mesa` text is what
//! Mesa 26.2.1 printed on the drm-shim (`NIR_DEBUG=print_vs`, the program
//! drawn with `gl_FragColor = vec4(1.0)`), the last dump before
//! `nir_lower_vars_to_ssa`, as in from_ir_tests.rs.

extern crate std;
use std::string::{String, ToString};
use std::vec::Vec;

use super::from_ir;
use super::from_ir_tests::{hand_partner, nir_text, normalise, Case};
use super::{mode, VarId};
use crate::shaderc::online::codegen;
use crate::shaderc::online::store;
use crate::shaderc::SHC_STAGE_VERTEX;

/// Two uniforms read in the other order than declared, and one not read.
const ORDER: &str = "attribute highp vec4 a_pos;
uniform highp vec4 u_b;
uniform highp vec4 u_unused;
uniform highp vec4 u_a;
void main() { gl_Position = a_pos * u_a + u_b; }";

/// [`ORDER`]; Mesa's last dump: after nir_inline_functions.
const CASE: Case = Case {
    stage: SHC_STAGE_VERTEX,
    src: ORDER,
    mesa: "\
impl main {
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
    32    %3 = deref_var &u_a (uniform highp vec4)
    32x4  %4 = @load_deref (%3) (access=none)
    32x4  %5 = fmul %2, %4
    32    %6 = deref_var &u_b (uniform highp vec4)
    32x4  %7 = @load_deref (%6) (access=none)
    32x4  %8 = fadd %5, %7
               @store_deref (%0, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
};

#[test]
fn the_uniform_case_is_mesa_s_nir_before_lower_vars_to_ssa() {
    let c = CASE;
    let ours = match nir_text(c.stage, c.src, Some(&hand_partner(c.stage, c.src))) {
        Ok(t) => t,
        Err(e) => panic!("{}: refused: {e:?}", c.src),
    };
    assert_eq!(normalise(&ours), normalise(c.mesa), "{}\n{ours}", c.src);
}

/// Mesa declares every uniform in the order of the source, the one no
/// instruction reads too (its print of [`ORDER`]: `u_b`, `u_unused`,
/// `u_a`, after the compatibility built-ins the table does not have).
#[test]
fn the_uniforms_are_declared_in_the_order_of_the_source() {
    let _k = store::test_keep();
    let names = store::with_scratch(|s| {
        let l = codegen::lower_source_nir(SHC_STAGE_VERTEX, ORDER.as_bytes(), &[], s).expect("the front end takes it");
        let sh = from_ir::shader_of(&l.module, None, &|_: &str| false, s).expect("translated");
        (0..sh.num_vars())
            .map(|v| sh.var(VarId(v)))
            .filter(|v| v.mode == mode::UNIFORM)
            .map(|v| v.name.to_string())
            .collect::<Vec<String>>()
    })
    .expect("the scratch arena is free");
    assert_eq!(names, ["u_b", "u_unused", "u_a"]);
}
