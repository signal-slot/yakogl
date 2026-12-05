// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `nir_split_array_vars` (split_vars.rs) on Mesa 26.2.1's print of one
//! shader and on made-up cases read from nir_split_vars.c.
//!
//! The first case is the vertex shader below, drawn on the drm-shim with
//! `NIR_DEBUG=print_vs` (drm_shim_ref.sh run): the print before the pass is
//! the last one before `bi_optimize_loop`'s first `nir_split_array_vars`,
//! the print after is the pass's own.
//!
//! ```glsl
//! attribute vec4 a_position;
//! uniform int u_i;
//! uniform int u_j;
//! varying vec4 v;
//! void main() {
//!   mat4 m[2];
//!   m[0] = mat4(a_position.x);
//!   m[1] = mat4(a_position.y);
//!   mat2 n[2];
//!   n[0] = mat2(a_position.z);
//!   n[1] = mat2(a_position.w);
//!   v = m[u_i][1] + m[u_i][2] + vec4(n[1][u_j], n[0][u_j]);
//!   gl_Position = a_position;
//! }
//! ```
//!
//! `m` is indexed at run time on its array level and with constants on its
//! columns: it becomes four `vec4[2]`, one per column, `(m[*][0])` to
//! `(m[*][3])`. `n` is the other way round: two `mat2`, `(n[0][*])` and
//! `(n[1][*])`. The new locals take the old ones' place at the end of the
//! list, in the list's order (`n` was first).

use super::parse::check;
use super::split_vars::split_array_vars;
use super::{mode, PassError, Shader, Stage};

fn pass(sh: &mut Shader) -> Result<bool, PassError> {
    split_array_vars(sh, mode::FUNCTION_TEMP)
}

#[test]
fn the_levels_indexed_by_constants_are_split() {
    check(Stage::Vertex, MAT_BEFORE, Some(MAT_AFTER), &mut pass);
}

#[test]
fn a_constant_index_out_of_bounds_loads_an_undef() {
    check(Stage::Vertex, OOB_BEFORE, Some(OOB_AFTER), &mut pass);
}

#[test]
fn a_copy_of_a_split_wildcard_is_copied_element_by_element() {
    check(Stage::Vertex, COPY_BEFORE, Some(COPY_AFTER), &mut pass);
}

#[test]
fn a_level_indexed_at_run_time_is_not_split() {
    check(Stage::Vertex, ONE_LEVEL_BEFORE, None, &mut pass);
}

#[test]
fn a_complex_use_leaves_the_variable() {
    check(Stage::Vertex, COMPLEX_BEFORE, None, &mut pass);
}

const MAT_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp int u_j (1, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2[2] n
    decl_var  INTERP_MODE_NONE none highp mat4[2] m
    block b0:   // preds:
    32x4   %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %1 = load_const (0x00000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x00000003 = 0.000000)
    32     %5 = deref_var &a_position (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &m (function_temp highp mat4[2])
    32     %8 = deref_array &(*%7)[0] (function_temp highp mat4)  // &m[0]
    32     %9 = deref_array &(*%8)[0] (function_temp highp vec4)  // &m[0][0]
    32x4  %10 = vec4 %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%9, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_array &(*%8)[1] (function_temp highp vec4)  // &m[0][1]
    32x4  %12 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%11, %12) (wrmask=xyzw, access=none)
    32    %13 = deref_array &(*%8)[2] (function_temp highp vec4)  // &m[0][2]
    32x4  %14 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_array &(*%8)[3] (function_temp highp vec4)  // &m[0][3]
    32x4  %16 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x
                @store_deref (%15, %16) (wrmask=xyzw, access=none)
    32    %17 = deref_array &(*%7)[1] (function_temp highp mat4)  // &m[1]
    32    %18 = deref_array &(*%17)[0] (function_temp highp vec4)  // &m[1][0]
    32x4  %19 = vec4 %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%18, %19) (wrmask=xyzw, access=none)
    32    %20 = deref_array &(*%17)[1] (function_temp highp vec4)  // &m[1][1]
    32x4  %21 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%20, %21) (wrmask=xyzw, access=none)
    32    %22 = deref_array &(*%17)[2] (function_temp highp vec4)  // &m[1][2]
    32x4  %23 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
    32    %24 = deref_array &(*%17)[3] (function_temp highp vec4)  // &m[1][3]
    32x4  %25 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y
                @store_deref (%24, %25) (wrmask=xyzw, access=none)
    32    %26 = deref_var &n (function_temp highp mat2[2])
    32    %27 = deref_array &(*%26)[0] (function_temp highp mat2)  // &n[0]
    32    %28 = deref_array &(*%27)[0] (function_temp highp vec2)  // &n[0][0]
    32x2  %29 = vec2 %6.z, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%28, %29) (wrmask=xy, access=none)
    32    %30 = deref_array &(*%27)[1] (function_temp highp vec2)  // &n[0][1]
    32x2  %31 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.z
                @store_deref (%30, %31) (wrmask=xy, access=none)
    32    %32 = deref_array &(*%26)[1] (function_temp highp mat2)  // &n[1]
    32    %33 = deref_array &(*%32)[0] (function_temp highp vec2)  // &n[1][0]
    32x2  %34 = vec2 %6.w, %0 (0x0, 0x0, 0x0, 0x0).y
                @store_deref (%33, %34) (wrmask=xy, access=none)
    32    %35 = deref_array &(*%32)[1] (function_temp highp vec2)  // &n[1][1]
    32x2  %36 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.w
                @store_deref (%35, %36) (wrmask=xy, access=none)
    32    %37 = load_const (0x00000004)
    32    %38 = @load_ubo (%1 (0x0), %37 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32    %39 = deref_array &(*%32)[%38] (function_temp highp vec2)  // &n[1][%38]
    32x2  %40 = @load_deref (%39) (access=none)
    32    %41 = deref_array &(*%27)[%38] (function_temp highp vec2)  // &n[0][%38]
    32x2  %42 = @load_deref (%41) (access=none)
    32    %43 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %44 = deref_array &(*%7)[%43] (function_temp highp mat4)  // &m[%43]
    32    %45 = deref_array &(*%44)[1] (function_temp highp vec4)  // &m[%43][1]
    32x4  %46 = @load_deref (%45) (access=none)
    32    %47 = deref_array &(*%44)[2] (function_temp highp vec4)  // &m[%43][2]
    32x4  %48 = @load_deref (%47) (access=none)
    32x4  %49 = fadd %46, %48
    32x4  %50 = vec4 %40.x, %40.y, %42.x, %42.y
    32x4  %51 = fadd %49, %50
    32    %52 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%52, %6) (wrmask=xyzw, access=none)
    32    %53 = deref_var &v (shader_out mediump vec4)
                @store_deref (%53, %51) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const MAT_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp int u_j (1, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mat2 (n[0][*])
    decl_var  INTERP_MODE_NONE none mat2 (n[1][*])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][0])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][1])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][2])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][3])
    block b0:   // preds:
    32x4   %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %1 = load_const (0x00000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x00000003 = 0.000000)
    32     %5 = deref_var &a_position (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = vec4 %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32     %8 = deref_var &(m[*][0]) (function_temp vec4[2])
    32     %9 = deref_array &(*%8)[0] (function_temp vec4)  // &(m[*][0])[0]
                @store_deref (%9, %7) (wrmask=xyzw, access=none)
    32x4  %10 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %11 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %12 = deref_array &(*%11)[0] (function_temp vec4)  // &(m[*][1])[0]
                @store_deref (%12, %10) (wrmask=xyzw, access=none)
    32x4  %13 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %14 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %15 = deref_array &(*%14)[0] (function_temp vec4)  // &(m[*][2])[0]
                @store_deref (%15, %13) (wrmask=xyzw, access=none)
    32x4  %16 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x
    32    %17 = deref_var &(m[*][3]) (function_temp vec4[2])
    32    %18 = deref_array &(*%17)[0] (function_temp vec4)  // &(m[*][3])[0]
                @store_deref (%18, %16) (wrmask=xyzw, access=none)
    32x4  %19 = vec4 %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %20 = deref_var &(m[*][0]) (function_temp vec4[2])
    32    %21 = deref_array &(*%20)[1] (function_temp vec4)  // &(m[*][0])[1]
                @store_deref (%21, %19) (wrmask=xyzw, access=none)
    32x4  %22 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %23 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %24 = deref_array &(*%23)[1] (function_temp vec4)  // &(m[*][1])[1]
                @store_deref (%24, %22) (wrmask=xyzw, access=none)
    32x4  %25 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %26 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %27 = deref_array &(*%26)[1] (function_temp vec4)  // &(m[*][2])[1]
                @store_deref (%27, %25) (wrmask=xyzw, access=none)
    32x4  %28 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y
    32    %29 = deref_var &(m[*][3]) (function_temp vec4[2])
    32    %30 = deref_array &(*%29)[1] (function_temp vec4)  // &(m[*][3])[1]
                @store_deref (%30, %28) (wrmask=xyzw, access=none)
    32x2  %31 = vec2 %6.z, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %32 = deref_var &(n[0][*]) (function_temp mat2)
    32    %33 = deref_array &(*%32)[0] (function_temp vec2)  // &(n[0][*])[0]
                @store_deref (%33, %31) (wrmask=xy, access=none)
    32x2  %34 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.z
    32    %35 = deref_var &(n[0][*]) (function_temp mat2)
    32    %36 = deref_array &(*%35)[1] (function_temp vec2)  // &(n[0][*])[1]
                @store_deref (%36, %34) (wrmask=xy, access=none)
    32x2  %37 = vec2 %6.w, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %38 = deref_var &(n[1][*]) (function_temp mat2)
    32    %39 = deref_array &(*%38)[0] (function_temp vec2)  // &(n[1][*])[0]
                @store_deref (%39, %37) (wrmask=xy, access=none)
    32x2  %40 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.w
    32    %41 = deref_var &(n[1][*]) (function_temp mat2)
    32    %42 = deref_array &(*%41)[1] (function_temp vec2)  // &(n[1][*])[1]
                @store_deref (%42, %40) (wrmask=xy, access=none)
    32    %43 = load_const (0x00000004)
    32    %44 = @load_ubo (%1 (0x0), %43 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32    %45 = deref_var &(n[1][*]) (function_temp mat2)
    32    %46 = deref_array &(*%45)[%44] (function_temp vec2)  // &(n[1][*])[%44]
    32x2  %47 = @load_deref (%46) (access=none)
    32    %48 = deref_var &(n[0][*]) (function_temp mat2)
    32    %49 = deref_array &(*%48)[%44] (function_temp vec2)  // &(n[0][*])[%44]
    32x2  %50 = @load_deref (%49) (access=none)
    32    %51 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %52 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %53 = deref_array &(*%52)[%51] (function_temp vec4)  // &(m[*][1])[%51]
    32x4  %54 = @load_deref (%53) (access=none)
    32    %55 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %56 = deref_array &(*%55)[%51] (function_temp vec4)  // &(m[*][2])[%51]
    32x4  %57 = @load_deref (%56) (access=none)
    32x4  %58 = fadd %54, %57
    32x4  %59 = vec4 %47.x, %47.y, %50.x, %50.y
    32x4  %60 = fadd %58, %59
    32    %61 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%61, %6) (wrmask=xyzw, access=none)
    32    %62 = deref_var &v (shader_out mediump vec4)
                @store_deref (%62, %60) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

/// Made up: `a[2]` of a `vec4[2]` is out of bounds. Its load becomes an
/// `undef` at the top of the impl and is removed with its deref
/// (:841-865); the component deref `a[1][2]` follows the new variable
/// (`is_array_deref_of_vec`, :884-885).
const OOB_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[2] a
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = deref_var &a (function_temp highp vec4[2])
    32     %5 = deref_array &(*%4)[0] (function_temp highp vec4)  // &a[0]
                @store_deref (%5, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %6 = deref_array &(*%4)[1] (function_temp highp vec4)  // &a[1]
                @store_deref (%6, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %7 = deref_array &(*%4)[2] (function_temp highp vec4)  // &a[2]
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_array &(*%4)[1] (function_temp highp vec4)  // &a[1]
    32    %10 = deref_array &(*%9)[2] (function_temp highp float)  // &a[1][2]
    32    %11 = @load_deref (%10) (access=none)
    32x4  %12 = fmul %8, %11.xxxx
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const OOB_AFTER: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none vec4 (a[0])
    decl_var  INTERP_MODE_NONE none vec4 (a[1])
    block b0:   // preds:
    32x4   %0 = undefined
    32x4   %1 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000001 = 0.000000)
    32     %4 = load_const (0x00000002 = 0.000000)
    32     %5 = deref_var &(a[0]) (function_temp vec4)
                @store_deref (%5, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %6 = deref_var &(a[1]) (function_temp vec4)
                @store_deref (%6, %1 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %7 = deref_var &(a[1]) (function_temp vec4)
    32     %8 = deref_array &(*%7)[2] (function_temp float)  // &(a[1])[2]
    32     %9 = @load_deref (%8) (access=none)
    32x4  %10 = fmul %0, %9.xxxx
    32    %11 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%11, %10) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

/// Made up: the wildcard copy `b[*] = a[*]`, `a` split and `b` not (its
/// index is known only at run time). The copy becomes one copy per element
/// (`emit_split_copies`, :733-746), each element's source deref built
/// first (the reference build evaluates the arguments right to left); the
/// copies' sources then read the new variables (:878-899).
const COPY_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[2] a
    decl_var  INTERP_MODE_NONE none highp vec4[2] b
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = deref_var &a (function_temp highp vec4[2])
    32     %4 = deref_array &(*%3)[0] (function_temp highp vec4)  // &a[0]
                @store_deref (%4, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %5 = deref_array &(*%3)[1] (function_temp highp vec4)  // &a[1]
                @store_deref (%5, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %6 = deref_var &b (function_temp highp vec4[2])
    32     %7 = deref_array &(*%6)[*] (function_temp highp vec4)  // &b[*]
    32     %8 = deref_array &(*%3)[*] (function_temp highp vec4)  // &a[*]
                @copy_deref (%7, %8) (dst_access=0, src_access=0)
    32     %9 = deref_var &u_i (uniform highp int)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = deref_array &(*%6)[%10] (function_temp highp vec4)  // &b[%10]
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const COPY_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[2] b
    decl_var  INTERP_MODE_NONE none vec4 (a[0])
    decl_var  INTERP_MODE_NONE none vec4 (a[1])
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = deref_var &(a[0]) (function_temp vec4)
                @store_deref (%3, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %4 = deref_var &(a[1]) (function_temp vec4)
                @store_deref (%4, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %5 = deref_var &b (function_temp highp vec4[2])
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = deref_array &(*%5)[0] (function_temp highp vec4)  // &b[0]
    32     %9 = deref_var &(a[0]) (function_temp vec4)
                @copy_deref (%8, %9) (dst_access=0, src_access=0)
    32    %10 = load_const (0x00000001 = 0.000000)
    32    %11 = load_const (0x00000001 = 0.000000)
    32    %12 = deref_array &(*%5)[1] (function_temp highp vec4)  // &b[1]
    32    %13 = deref_var &(a[1]) (function_temp vec4)
                @copy_deref (%12, %13) (dst_access=0, src_access=0)
    32    %14 = deref_var &u_i (uniform highp int)
    32    %15 = @load_deref (%14) (access=none)
    32    %16 = deref_array &(*%5)[%15] (function_temp highp vec4)  // &b[%15]
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%18, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

/// Made up: the one level of `b` is indexed at run time, so nothing is
/// split and the pass has no progress (:977-987).
const ONE_LEVEL_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[2] b
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = deref_var &b (function_temp highp vec4[2])
    32     %4 = deref_array &(*%3)[0] (function_temp highp vec4)  // &b[0]
                @store_deref (%4, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32     %5 = deref_var &u_i (uniform highp int)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_array &(*%3)[%6] (function_temp highp vec4)  // &b[%6]
    32x4   %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%9, %8) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

/// Made up: `a[1]` is an ALU source, a complex use
/// (`get_complex_used_vars`, :43-68), so `a` is not split.
const COMPLEX_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[2] a
    block b0:  // preds:
    32x4  %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000001 = 0.000000)
    32    %3 = deref_var &a (function_temp highp vec4[2])
    32    %4 = deref_array &(*%3)[0] (function_temp highp vec4)  // &a[0]
               @store_deref (%4, %0 (1.000000, 1.000000, 1.000000, 1.000000)) (wrmask=xyzw, access=none)
    32x4  %5 = @load_deref (%4) (access=none)
    32    %6 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%6, %5) (wrmask=xyzw, access=none)
    32    %7 = deref_array &(*%3)[1] (function_temp highp vec4)  // &a[1]
    32x4  %8 = vec4 %7, %7, %7, %7
               @store_deref (%6, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
