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
use super::split_vars::{shrink_vec_array_vars, split_array_vars};
use super::{mode, PassError, Shader, Stage};

fn pass(sh: &mut Shader) -> Result<bool, PassError> {
    split_array_vars(sh, mode::FUNCTION_TEMP)
}

#[test]
fn the_levels_indexed_by_constants_are_split() {
    check(Stage::Vertex, MAT_BEFORE, Some(MAT_AFTER), &mut pass);
}

/// `nir_shrink_vec_array_vars` on the same shader, Mesa's print after it:
/// the columns 0 and 3 of `m` are written and never read, so
/// `(m[*][0])` and `(m[*][3])` keep no component and go with their
/// stores (nir_split_vars.c:1382-1384, :1480-1485, :1650-1661).
#[test]
fn the_columns_never_read_are_removed() {
    check(Stage::Vertex, MAT_AFTER, Some(SHRINK_AFTER), &mut |sh| shrink_vec_array_vars(sh, mode::FUNCTION_TEMP));
}

/// Mesa's prints of a second vertex shader (drm-shim, `NIR_DEBUG=print_vs`):
///
/// ```glsl
/// attribute vec4 a_position;
/// uniform int u_i;
/// varying vec4 v;
/// void main() {
///   vec4 a[4];
///   a[0] = a_position; a[1] = a_position * 2.0; a[2] = a_position * 3.0; a[3] = a_position * 4.0;
///   int k = u_i - (u_i / 2) * 2;
///   v = vec4(a[k].xy, a[k + 1].x, 1.0);
///   gl_Position = a_position;
/// }
/// ```
///
/// `a` is indexed at run time, so `nir_split_array_vars` has no progress.
/// Only `xy` is read: `nir_shrink_vec_array_vars` makes `a` a `vec2[4]`,
/// each store writes the swizzle of its kept components and each load is
/// rebuilt as a `vec4` with `undef` lanes (:1676-1709). The index's upper
/// bound (`nir_unsigned_upper_bound`) is the mask, so the array keeps its
/// length.
#[test]
fn the_components_never_read_are_dropped() {
    check(Stage::Vertex, VEC_BEFORE, None, &mut pass);
    check(Stage::Vertex, VEC_BEFORE, Some(VEC_AFTER), &mut |sh| shrink_vec_array_vars(sh, mode::FUNCTION_TEMP));
}

/// `nir_opt_deref` after them: Mesa's stream prints nothing after it
/// (no progress), and no deref has modes other than its parent's.
#[test]
fn opt_deref_finds_nothing_after_the_shrink() {
    check(Stage::Vertex, SHRINK_AFTER, None, &mut super::deref::opt_deref);
    check(Stage::Vertex, VEC_AFTER, None, &mut super::deref::opt_deref);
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

const SHRINK_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp int u_j (1, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mat2 (n[0][*])
    decl_var  INTERP_MODE_NONE none mat2 (n[1][*])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][1])
    decl_var  INTERP_MODE_NONE none vec4[2] (m[*][2])
    block b0:   // preds:
    32x4   %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000, 0.000000)
    32     %1 = load_const (0x00000000)
    32     %2 = load_const (0x00000001 = 0.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x00000003 = 0.000000)
    32     %5 = deref_var &a_position (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x4   %7 = vec4 %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32x4   %8 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32     %9 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %10 = deref_array &(*%9)[0] (function_temp vec4)  // &(m[*][1])[0]
                @store_deref (%10, %8) (wrmask=xyzw, access=none)
    32x4  %11 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %12 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %13 = deref_array &(*%12)[0] (function_temp vec4)  // &(m[*][2])[0]
                @store_deref (%13, %11) (wrmask=xyzw, access=none)
    32x4  %14 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.x
    32x4  %15 = vec4 %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32x4  %16 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %17 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %18 = deref_array &(*%17)[1] (function_temp vec4)  // &(m[*][1])[1]
                @store_deref (%18, %16) (wrmask=xyzw, access=none)
    32x4  %19 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %20 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %21 = deref_array &(*%20)[1] (function_temp vec4)  // &(m[*][2])[1]
                @store_deref (%21, %19) (wrmask=xyzw, access=none)
    32x4  %22 = vec4 %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %0 (0x0, 0x0, 0x0, 0x0).y, %6.y
    32x2  %23 = vec2 %6.z, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %24 = deref_var &(n[0][*]) (function_temp mat2)
    32    %25 = deref_array &(*%24)[0] (function_temp vec2)  // &(n[0][*])[0]
                @store_deref (%25, %23) (wrmask=xy, access=none)
    32x2  %26 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.z
    32    %27 = deref_var &(n[0][*]) (function_temp mat2)
    32    %28 = deref_array &(*%27)[1] (function_temp vec2)  // &(n[0][*])[1]
                @store_deref (%28, %26) (wrmask=xy, access=none)
    32x2  %29 = vec2 %6.w, %0 (0x0, 0x0, 0x0, 0x0).y
    32    %30 = deref_var &(n[1][*]) (function_temp mat2)
    32    %31 = deref_array &(*%30)[0] (function_temp vec2)  // &(n[1][*])[0]
                @store_deref (%31, %29) (wrmask=xy, access=none)
    32x2  %32 = vec2 %0 (0x0, 0x0, 0x0, 0x0).y, %6.w
    32    %33 = deref_var &(n[1][*]) (function_temp mat2)
    32    %34 = deref_array &(*%33)[1] (function_temp vec2)  // &(n[1][*])[1]
                @store_deref (%34, %32) (wrmask=xy, access=none)
    32    %35 = load_const (0x00000004)
    32    %36 = @load_ubo (%1 (0x0), %35 (0x4)) (access=none, align_mul=1073741824, align_offset=4, range_base=4, range=4)
    32    %37 = deref_var &(n[1][*]) (function_temp mat2)
    32    %38 = deref_array &(*%37)[%36] (function_temp vec2)  // &(n[1][*])[%36]
    32x2  %39 = @load_deref (%38) (access=none)
    32    %40 = deref_var &(n[0][*]) (function_temp mat2)
    32    %41 = deref_array &(*%40)[%36] (function_temp vec2)  // &(n[0][*])[%36]
    32x2  %42 = @load_deref (%41) (access=none)
    32    %43 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %44 = deref_var &(m[*][1]) (function_temp vec4[2])
    32    %45 = deref_array &(*%44)[%43] (function_temp vec4)  // &(m[*][1])[%43]
    32x4  %46 = @load_deref (%45) (access=none)
    32    %47 = deref_var &(m[*][2]) (function_temp vec4[2])
    32    %48 = deref_array &(*%47)[%43] (function_temp vec4)  // &(m[*][2])[%43]
    32x4  %49 = @load_deref (%48) (access=none)
    32x4  %50 = fadd %46, %49
    32x4  %51 = vec4 %39.x, %39.y, %42.x, %42.y
    32x4  %52 = fadd %50, %51
    32    %53 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%53, %6) (wrmask=xyzw, access=none)
    32    %54 = deref_var &v (shader_out mediump vec4)
                @store_deref (%54, %52) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const VEC_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 v (VARYING_SLOT_VAR0.xyz, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec4[4] a
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    32     %2 = load_const (0x40000000 = 2.000000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x40400000 = 3.000000)
    32     %5 = load_const (0x00000003 = 0.000000)
    32     %6 = load_const (0x40800000 = 4.000000)
    32     %7 = deref_var &a (function_temp highp vec4[4])
    32     %8 = deref_array &(*%7)[0] (function_temp highp vec4)  // &a[0]
    32     %9 = deref_var &a_position (shader_in highp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyzw, access=none)
    32    %11 = deref_array &(*%7)[1] (function_temp highp vec4)  // &a[1]
    32x4  %12 = fmul %10, %2 (2.000000).xxxx
                @store_deref (%11, %12) (wrmask=xyzw, access=none)
    32    %13 = deref_array &(*%7)[2] (function_temp highp vec4)  // &a[2]
    32x4  %14 = fmul %10, %4 (3.000000).xxxx
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_array &(*%7)[3] (function_temp highp vec4)  // &a[3]
    32x4  %16 = fmul %10, %6 (4.000000).xxxx
                @store_deref (%15, %16) (wrmask=xyzw, access=none)
    32    %17 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %18 = load_const (0xffffffff = -1 = 4294967295)
    32    %19 = imax %17, %18 (0xffffffff)
    32    %20 = imin %19, %1 (0x1)
    32    %21 = iabs %17
    32    %22 = ushr %21, %1 (0x1)
    32    %23 = imul %20, %22
    32    %24 = ishl %23, %1 (0x1)
    32    %25 = ineg %24
    32    %26 = iadd %17, %25
    32    %27 = deref_array &(*%7)[%26] (function_temp highp vec4)  // &a[%26]
    32x4  %28 = @load_deref (%27) (access=none)
    32    %29 = iadd %26, %1 (0x1)
    32    %30 = deref_array &(*%7)[%29] (function_temp highp vec4)  // &a[%29]
    32x4  %31 = @load_deref (%30) (access=none)
    32    %32 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%32, %10) (wrmask=xyzw, access=none)
    32x3  %33 = vec3 %28.x, %28.y, %31.x
    32    %34 = deref_var &v (shader_out mediump vec3)
                @store_deref (%34, %33) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
";

const VEC_AFTER: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 v (VARYING_SLOT_VAR0.xyz, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp vec2[4] a
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000001)
    32     %4 = load_const (0x40000000 = 2.000000)
    32     %5 = load_const (0x00000002 = 0.000000)
    32     %6 = load_const (0x40400000 = 3.000000)
    32     %7 = load_const (0x00000003 = 0.000000)
    32     %8 = load_const (0x40800000 = 4.000000)
    32     %9 = deref_var &a (function_temp highp vec2[4])
    32    %10 = deref_array &(*%9)[0] (function_temp highp vec2)  // &a[0]
    32    %11 = deref_var &a_position (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32x2  %13 = mov %12.xy
                @store_deref (%10, %13) (wrmask=xy, access=none)
    32    %14 = deref_array &(*%9)[1] (function_temp highp vec2)  // &a[1]
    32x4  %15 = fmul %12, %4 (2.000000).xxxx
    32x2  %16 = mov %15.xy
                @store_deref (%14, %16) (wrmask=xy, access=none)
    32    %17 = deref_array &(*%9)[2] (function_temp highp vec2)  // &a[2]
    32x4  %18 = fmul %12, %6 (3.000000).xxxx
    32x2  %19 = mov %18.xy
                @store_deref (%17, %19) (wrmask=xy, access=none)
    32    %20 = deref_array &(*%9)[3] (function_temp highp vec2)  // &a[3]
    32x4  %21 = fmul %12, %8 (4.000000).xxxx
    32x2  %22 = mov %21.xy
                @store_deref (%20, %22) (wrmask=xy, access=none)
    32    %23 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %24 = load_const (0xffffffff = -1 = 4294967295)
    32    %25 = imax %23, %24 (0xffffffff)
    32    %26 = imin %25, %3 (0x1)
    32    %27 = iabs %23
    32    %28 = ushr %27, %3 (0x1)
    32    %29 = imul %26, %28
    32    %30 = ishl %29, %3 (0x1)
    32    %31 = ineg %30
    32    %32 = iadd %23, %31
    32    %33 = deref_array &(*%9)[%32] (function_temp highp vec2)  // &a[%32]
    32x2  %34 = @load_deref (%33) (access=none)
    32    %35 = mov %34.x
    32    %36 = mov %34.y
    32x4  %37 = vec4 %35, %36, %1, %1
    32    %38 = iadd %32, %3 (0x1)
    32    %39 = deref_array &(*%9)[%38] (function_temp highp vec2)  // &a[%38]
    32x2  %40 = @load_deref (%39) (access=none)
    32    %41 = mov %40.x
    32    %42 = mov %40.y
    32x4  %43 = vec4 %41, %42, %0, %0
    32    %44 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%44, %12) (wrmask=xyzw, access=none)
    32x3  %45 = vec3 %37.x, %37.y, %43.x
    32    %46 = deref_var &v (shader_out mediump vec3)
                @store_deref (%46, %45) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
";
