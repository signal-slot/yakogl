// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `nir_opt_combine_stores` (opt_combine_stores.rs) on made-up cases read
//! from nir_opt_combine_stores.c.

use super::opt_combine_stores::{opt_combine_stores, ALL_MODES};
use super::parse::check;
use super::{PassError, Shader, Stage};

fn pass(sh: &mut Shader) -> Result<bool, PassError> {
    opt_combine_stores(sh, ALL_MODES)
}

/// Made up: `t.x`, then `t.y`, then `t[1]` (a direct array deref of the
/// vector) are stored before `t` is loaded. The third store takes the
/// second's component, so the second goes (:252-266); at the load the
/// first and third combine into the third, as one `vec4` with `undef`
/// lanes (each `undef` at the top of the impl, so the last made is first),
/// written through the whole vector's deref (:145-158).
#[test]
fn the_stores_of_parts_of_a_vector_combine_into_the_last() {
    check(Stage::Vertex, TWO, Some(TWO_AFTER), &mut pass);
}

const TWO: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 t
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &a_position (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &t (function_temp highp vec4)
                @store_deref (%3, %2) (wrmask=x, access=none)
    32x4   %4 = fmul %2, %2
    32     %5 = deref_var &t (function_temp highp vec4)
                @store_deref (%5, %4) (wrmask=y, access=none)
    32     %6 = deref_array &(*%5)[1] (function_temp highp float)  // &t[1]
    32     %7 = fadd %2.w, %2.z
                @store_deref (%6, %7) (wrmask=x, access=none)
    32x4   %8 = @load_deref (%5) (access=none)
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%9, %8) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const TWO_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 t
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = deref_var &a_position (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &t (function_temp highp vec4)
    32x4   %6 = fmul %4, %4
    32     %7 = deref_var &t (function_temp highp vec4)
    32     %8 = deref_array &(*%7)[1] (function_temp highp float)  // &t[1]
    32     %9 = fadd %4.w, %4.z
    32x4  %10 = vec4 %4.x, %9, %1, %0
                @store_deref (%5, %10) (wrmask=xy, access=none)
    32x4  %11 = @load_deref (%7) (access=none)
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%12, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
