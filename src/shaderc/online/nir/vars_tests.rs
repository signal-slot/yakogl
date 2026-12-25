// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The variable passes of the link's first gl_nir_opts round, one after
//! the other, on Mesa 26.2.1's prints of one shader: the fragment shader
//! of deqp_misc_constmat_mat2_highp (`res = in0 * v_coords` of a constant
//! mat2), drawn on the drm-shim with NIR_DEBUG=print_fs. Each print is the
//! one after the pass named; the first is the `ssa` point.
//!
//! nir_opt_find_array_copies makes `res` a copy of `flattening_tmp`
//! (the column stores), nir_opt_copy_prop_vars reads the copy's source
//! for the loads of `res`, nir_opt_dead_write_vars drops the column
//! stores the copy overwrites. In the second round nir_lower_vars_to_ssa
//! lowers the copy to loads and stores (the columns of `res` are direct)
//! and then every local to values; nir_remove_dead_variables drops the
//! locals.

use super::parse::check;
use super::{
    lower_vars_to_ssa, mode, opt_copy_prop_vars, opt_dead_write_vars, opt_find_array_copies, remove_dead_variables,
    Stage,
};

#[test]
fn find_array_copies_makes_the_matrix_copy() {
    check(Stage::Fragment, SSA, Some(FIND_ARRAY_COPIES), &mut opt_find_array_copies::opt_find_array_copies);
}

#[test]
fn copy_prop_vars_reads_the_copy_s_source() {
    check(Stage::Fragment, FIND_ARRAY_COPIES, Some(COPY_PROP_VARS), &mut opt_copy_prop_vars::opt_copy_prop_vars);
}

#[test]
fn dead_write_vars_drops_the_overwritten_columns() {
    check(Stage::Fragment, COPY_PROP_VARS, Some(DEAD_WRITE_VARS), &mut opt_dead_write_vars::opt_dead_write_vars);
}

#[test]
fn lower_vars_to_ssa_lowers_the_copy_and_the_locals() {
    check(Stage::Fragment, ROUND2, Some(VARS_TO_SSA), &mut lower_vars_to_ssa::lower_vars_to_ssa);
}

#[test]
fn remove_dead_variables_drops_the_locals() {
    check(Stage::Fragment, VARS_TO_SSA, Some(DEAD_VARIABLES), &mut |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
    });
}

/// [`super::Shader::sweep_dead`] between two passes: the entries the first
/// pass left dead go, the print is still the first pass's (the entries
/// that stay keep their order and their `nir_def::index`), and the second
/// pass on the swept tables gives what it gives on the others.
#[test]
fn a_sweep_between_two_passes_changes_no_print() {
    check(Stage::Fragment, ROUND2, Some(VARS_TO_SSA), &mut |sh| {
        let progress = lower_vars_to_ssa::lower_vars_to_ssa(sh)?;
        let before = sh.num_instrs();
        assert!(sh.sweep_dead(), "no entry that stays names one that goes");
        assert!(sh.num_instrs() < before, "the pass's dead instructions left the table");
        Ok(progress)
    });
    check(Stage::Fragment, ROUND2, Some(DEAD_VARIABLES), &mut |sh| {
        lower_vars_to_ssa::lower_vars_to_ssa(sh)?;
        assert!(sh.sweep_dead(), "no entry that stays names one that goes");
        remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
    });
}

const SSA: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:    // preds:
    32x4    %0 = undefined
    32      %1 = load_const (0x00000000 = 0.000000)
    32      %2 = load_const (0x00000000 = 0.000000)
    32      %3 = load_const (0x00000001 = 0.000000)
    32      %4 = load_const (0x00000001 = 0.000000)
    32      %5 = load_const (0x3f800000 = 1.000000)
    32      %6 = load_const (0x00000000 = 0.000000)
    32      %7 = load_const (0x00000000)
    32      %8 = load_const (0x00000001 = 0.000000)
    32      %9 = load_const (0x00000000)
    32     %10 = load_const (0x00000000 = 0.000000)
    32     %11 = load_const (0x00000001)
    32     %12 = load_const (0x00000001 = 0.000000)
    32     %13 = load_const (0x00000001)
    32     %14 = deref_var &in0 (function_temp highp mat2)
    32     %15 = load_const (0x00000000 = 0.000000)
    32     %16 = deref_array &(*%14)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %17 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%16, %17 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %18 = load_const (0x00000001 = 0.000000)
    32     %19 = deref_array &(*%14)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %20 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%19, %20 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %21 = load_const (0x00000000 = 0.000000)
    32x2   %22 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32     %23 = load_const (0x00000001 = 0.000000)
    32x2   %24 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %25 = load_const (0x00000000 = 0.000000)
    32     %26 = load_const (0x00000000 = 0.000000)
    32x2   %27 = mov %22 (0x3f19999a, 0x3f333333)
    32     %28 = load_const (0x00000001 = 0.000000)
    32     %29 = load_const (0x00000001 = 0.000000)
    32x2   %30 = mov %24 (0xbf800000, 0x3ecccccd)
    32     %31 = deref_var &in0 (function_temp highp mat2)
    32     %32 = load_const (0x00000000 = 0.000000)
    32     %33 = load_const (0x00000000 = 0.000000)
    32     %34 = deref_array &(*%31)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %35 = mov %27
                 @store_deref (%34, %35) (wrmask=xy, access=none)
    32     %36 = load_const (0x00000001 = 0.000000)
    32     %37 = load_const (0x00000001 = 0.000000)
    32     %38 = deref_array &(*%31)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %39 = mov %30
                 @store_deref (%38, %39) (wrmask=xy, access=none)
    32     %40 = mov %1 (0x0)
    32     %41 = deref_var &flattening_tmp (function_temp mat2)
    32     %42 = deref_array &(*%41)[%40] (function_temp vec2)  // &flattening_tmp[%40]
    32     %43 = mov %2 (0x0)
    32     %44 = deref_var &in0 (function_temp highp mat2)
    32     %45 = deref_array &(*%44)[%43] (function_temp highp vec2)  // &in0[%43]
    32x2   %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &v_coords (shader_in highp float)
    32     %48 = @load_deref (%47) (access=none)
    32x2   %49 = fmul %46, %48.xx
                 @store_deref (%42, %49) (wrmask=xy, access=none)
    32     %50 = mov %3 (0x1)
    32     %51 = deref_var &flattening_tmp (function_temp mat2)
    32     %52 = deref_array &(*%51)[%50] (function_temp vec2)  // &flattening_tmp[%50]
    32     %53 = mov %4 (0x1)
    32     %54 = deref_var &in0 (function_temp highp mat2)
    32     %55 = deref_array &(*%54)[%53] (function_temp highp vec2)  // &in0[%53]
    32x2   %56 = @load_deref (%55) (access=none)
    32     %57 = deref_var &v_coords (shader_in highp float)
    32     %58 = @load_deref (%57) (access=none)
    32x2   %59 = fmul %56, %58.xx
                 @store_deref (%52, %59) (wrmask=xy, access=none)
    32     %60 = deref_var &res (function_temp highp mat2)
    32     %61 = deref_var &flattening_tmp (function_temp mat2)
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%61)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%60)[0] (function_temp highp vec2)  // &res[0]
    32x2   %66 = @load_deref (%63) (access=none)
                 @store_deref (%65, %66) (wrmask=xy, access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%61)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%60)[1] (function_temp highp vec2)  // &res[1]
    32x2   %71 = @load_deref (%68) (access=none)
                 @store_deref (%70, %71) (wrmask=xy, access=none)
    32     %72 = mov %5 (0x3f800000)
    32x4   %73 = mov %72.xxxx
    32x4   %74 = vec4 %0.x, %0.y, %0.z, %73.w
    32     %75 = mov %6 (0x0)
    32     %76 = deref_var &res (function_temp highp mat2)
    32     %77 = deref_array &(*%76)[%75] (function_temp highp vec2)  // &res[%75]
    32x2   %78 = @load_deref (%77) (access=none)
    32     %79 = mov %7 (0x0)
    32     %80 = mov %78.x
    32     %81 = mov %78.y
    32     %82 = load_const (0x00000001)
    1      %83 = ilt %79, %82 (0x1)
    32     %84 = bcsel %83, %80, %81
    32x4   %85 = mov %84.xxxx
    32x4   %86 = vec4 %85.x, %74.y, %74.z, %74.w
    32     %87 = mov %8 (0x1)
    32     %88 = deref_var &res (function_temp highp mat2)
    32     %89 = deref_array &(*%88)[%87] (function_temp highp vec2)  // &res[%87]
    32x2   %90 = @load_deref (%89) (access=none)
    32     %91 = mov %9 (0x0)
    32     %92 = mov %90.x
    32     %93 = mov %90.y
    32     %94 = load_const (0x00000001)
    1      %95 = ilt %91, %94 (0x1)
    32     %96 = bcsel %95, %92, %93
    32x4   %97 = mov %96.xxxx
    32x4   %98 = vec4 %86.x, %97.y, %86.z, %86.w
    32     %99 = mov %10 (0x0)
    32    %100 = deref_var &res (function_temp highp mat2)
    32    %101 = deref_array &(*%100)[%99] (function_temp highp vec2)  // &res[%99]
    32x2  %102 = @load_deref (%101) (access=none)
    32    %103 = mov %11 (0x1)
    32    %104 = mov %102.x
    32    %105 = mov %102.y
    32    %106 = load_const (0x00000001)
    1     %107 = ilt %103, %106 (0x1)
    32    %108 = bcsel %107, %104, %105
    32    %109 = mov %12 (0x1)
    32    %110 = deref_var &res (function_temp highp mat2)
    32    %111 = deref_array &(*%110)[%109] (function_temp highp vec2)  // &res[%109]
    32x2  %112 = @load_deref (%111) (access=none)
    32    %113 = mov %13 (0x1)
    32    %114 = mov %112.x
    32    %115 = mov %112.y
    32    %116 = load_const (0x00000001)
    1     %117 = ilt %113, %116 (0x1)
    32    %118 = bcsel %117, %114, %115
    32    %119 = fadd %108, %118
    32x4  %120 = mov %119.xxxx
    32x4  %121 = vec4 %98.x, %98.y, %120.z, %98.w
    32    %122 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %123 = mov %121
                 @store_deref (%122, %123) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
";

const FIND_ARRAY_COPIES: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:    // preds:
    32x4    %0 = undefined
    32      %1 = load_const (0x00000000 = 0.000000)
    32      %2 = load_const (0x00000000 = 0.000000)
    32      %3 = load_const (0x00000001 = 0.000000)
    32      %4 = load_const (0x00000001 = 0.000000)
    32      %5 = load_const (0x3f800000 = 1.000000)
    32      %6 = load_const (0x00000000 = 0.000000)
    32      %7 = load_const (0x00000000)
    32      %8 = load_const (0x00000001 = 0.000000)
    32      %9 = load_const (0x00000000)
    32     %10 = load_const (0x00000000 = 0.000000)
    32     %11 = load_const (0x00000001)
    32     %12 = load_const (0x00000001 = 0.000000)
    32     %13 = load_const (0x00000001)
    32     %14 = deref_var &in0 (function_temp highp mat2)
    32     %15 = load_const (0x00000000 = 0.000000)
    32     %16 = deref_array &(*%14)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %17 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%16, %17 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %18 = load_const (0x00000001 = 0.000000)
    32     %19 = deref_array &(*%14)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %20 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%19, %20 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %21 = load_const (0x00000000 = 0.000000)
    32x2   %22 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32     %23 = load_const (0x00000001 = 0.000000)
    32x2   %24 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %25 = load_const (0x00000000 = 0.000000)
    32     %26 = load_const (0x00000000 = 0.000000)
    32x2   %27 = mov %22 (0x3f19999a, 0x3f333333)
    32     %28 = load_const (0x00000001 = 0.000000)
    32     %29 = load_const (0x00000001 = 0.000000)
    32x2   %30 = mov %24 (0xbf800000, 0x3ecccccd)
    32     %31 = deref_var &in0 (function_temp highp mat2)
    32     %32 = load_const (0x00000000 = 0.000000)
    32     %33 = load_const (0x00000000 = 0.000000)
    32     %34 = deref_array &(*%31)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %35 = mov %27
                 @store_deref (%34, %35) (wrmask=xy, access=none)
    32     %36 = load_const (0x00000001 = 0.000000)
    32     %37 = load_const (0x00000001 = 0.000000)
    32     %38 = deref_array &(*%31)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %39 = mov %30
                 @store_deref (%38, %39) (wrmask=xy, access=none)
    32     %40 = mov %1 (0x0)
    32     %41 = deref_var &flattening_tmp (function_temp mat2)
    32     %42 = deref_array &(*%41)[%40] (function_temp vec2)  // &flattening_tmp[%40]
    32     %43 = mov %2 (0x0)
    32     %44 = deref_var &in0 (function_temp highp mat2)
    32     %45 = deref_array &(*%44)[%43] (function_temp highp vec2)  // &in0[%43]
    32x2   %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &v_coords (shader_in highp float)
    32     %48 = @load_deref (%47) (access=none)
    32x2   %49 = fmul %46, %48.xx
                 @store_deref (%42, %49) (wrmask=xy, access=none)
    32     %50 = mov %3 (0x1)
    32     %51 = deref_var &flattening_tmp (function_temp mat2)
    32     %52 = deref_array &(*%51)[%50] (function_temp vec2)  // &flattening_tmp[%50]
    32     %53 = mov %4 (0x1)
    32     %54 = deref_var &in0 (function_temp highp mat2)
    32     %55 = deref_array &(*%54)[%53] (function_temp highp vec2)  // &in0[%53]
    32x2   %56 = @load_deref (%55) (access=none)
    32     %57 = deref_var &v_coords (shader_in highp float)
    32     %58 = @load_deref (%57) (access=none)
    32x2   %59 = fmul %56, %58.xx
                 @store_deref (%52, %59) (wrmask=xy, access=none)
    32     %60 = deref_var &res (function_temp highp mat2)
    32     %61 = deref_var &flattening_tmp (function_temp mat2)
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%61)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%60)[0] (function_temp highp vec2)  // &res[0]
    32x2   %66 = @load_deref (%63) (access=none)
                 @store_deref (%65, %66) (wrmask=xy, access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%61)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%60)[1] (function_temp highp vec2)  // &res[1]
    32x2   %71 = @load_deref (%68) (access=none)
                 @store_deref (%70, %71) (wrmask=xy, access=none)
    32     %72 = deref_array &(*%61)[*] (function_temp vec2)  // &flattening_tmp[*]
    32     %73 = deref_array &(*%60)[*] (function_temp highp vec2)  // &res[*]
                 @copy_deref (%73, %72) (dst_access=0, src_access=0)
    32     %74 = mov %5 (0x3f800000)
    32x4   %75 = mov %74.xxxx
    32x4   %76 = vec4 %0.x, %0.y, %0.z, %75.w
    32     %77 = mov %6 (0x0)
    32     %78 = deref_var &res (function_temp highp mat2)
    32     %79 = deref_array &(*%78)[%77] (function_temp highp vec2)  // &res[%77]
    32x2   %80 = @load_deref (%79) (access=none)
    32     %81 = mov %7 (0x0)
    32     %82 = mov %80.x
    32     %83 = mov %80.y
    32     %84 = load_const (0x00000001)
    1      %85 = ilt %81, %84 (0x1)
    32     %86 = bcsel %85, %82, %83
    32x4   %87 = mov %86.xxxx
    32x4   %88 = vec4 %87.x, %76.y, %76.z, %76.w
    32     %89 = mov %8 (0x1)
    32     %90 = deref_var &res (function_temp highp mat2)
    32     %91 = deref_array &(*%90)[%89] (function_temp highp vec2)  // &res[%89]
    32x2   %92 = @load_deref (%91) (access=none)
    32     %93 = mov %9 (0x0)
    32     %94 = mov %92.x
    32     %95 = mov %92.y
    32     %96 = load_const (0x00000001)
    1      %97 = ilt %93, %96 (0x1)
    32     %98 = bcsel %97, %94, %95
    32x4   %99 = mov %98.xxxx
    32x4  %100 = vec4 %88.x, %99.y, %88.z, %88.w
    32    %101 = mov %10 (0x0)
    32    %102 = deref_var &res (function_temp highp mat2)
    32    %103 = deref_array &(*%102)[%101] (function_temp highp vec2)  // &res[%101]
    32x2  %104 = @load_deref (%103) (access=none)
    32    %105 = mov %11 (0x1)
    32    %106 = mov %104.x
    32    %107 = mov %104.y
    32    %108 = load_const (0x00000001)
    1     %109 = ilt %105, %108 (0x1)
    32    %110 = bcsel %109, %106, %107
    32    %111 = mov %12 (0x1)
    32    %112 = deref_var &res (function_temp highp mat2)
    32    %113 = deref_array &(*%112)[%111] (function_temp highp vec2)  // &res[%111]
    32x2  %114 = @load_deref (%113) (access=none)
    32    %115 = mov %13 (0x1)
    32    %116 = mov %114.x
    32    %117 = mov %114.y
    32    %118 = load_const (0x00000001)
    1     %119 = ilt %115, %118 (0x1)
    32    %120 = bcsel %119, %116, %117
    32    %121 = fadd %110, %120
    32x4  %122 = mov %121.xxxx
    32x4  %123 = vec4 %100.x, %100.y, %122.z, %100.w
    32    %124 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %125 = mov %123
                 @store_deref (%124, %125) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
";

const COPY_PROP_VARS: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:    // preds:
    32x4    %0 = undefined
    32      %1 = load_const (0x00000000 = 0.000000)
    32      %2 = load_const (0x00000000 = 0.000000)
    32      %3 = load_const (0x00000001 = 0.000000)
    32      %4 = load_const (0x00000001 = 0.000000)
    32      %5 = load_const (0x3f800000 = 1.000000)
    32      %6 = load_const (0x00000000 = 0.000000)
    32      %7 = load_const (0x00000000)
    32      %8 = load_const (0x00000001 = 0.000000)
    32      %9 = load_const (0x00000000)
    32     %10 = load_const (0x00000000 = 0.000000)
    32     %11 = load_const (0x00000001)
    32     %12 = load_const (0x00000001 = 0.000000)
    32     %13 = load_const (0x00000001)
    32     %14 = deref_var &in0 (function_temp highp mat2)
    32     %15 = load_const (0x00000000 = 0.000000)
    32     %16 = deref_array &(*%14)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %17 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
                 @store_deref (%16, %17 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %18 = load_const (0x00000001 = 0.000000)
    32     %19 = deref_array &(*%14)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %20 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
                 @store_deref (%19, %20 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %21 = load_const (0x00000000 = 0.000000)
    32x2   %22 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32     %23 = load_const (0x00000001 = 0.000000)
    32x2   %24 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %25 = load_const (0x00000000 = 0.000000)
    32     %26 = load_const (0x00000000 = 0.000000)
    32x2   %27 = mov %22 (0x3f19999a, 0x3f333333)
    32     %28 = load_const (0x00000001 = 0.000000)
    32     %29 = load_const (0x00000001 = 0.000000)
    32x2   %30 = mov %24 (0xbf800000, 0x3ecccccd)
    32     %31 = deref_var &in0 (function_temp highp mat2)
    32     %32 = load_const (0x00000000 = 0.000000)
    32     %33 = load_const (0x00000000 = 0.000000)
    32     %34 = deref_array &(*%31)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %35 = mov %27
                 @store_deref (%34, %35) (wrmask=xy, access=none)
    32     %36 = load_const (0x00000001 = 0.000000)
    32     %37 = load_const (0x00000001 = 0.000000)
    32     %38 = deref_array &(*%31)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %39 = mov %30
                 @store_deref (%38, %39) (wrmask=xy, access=none)
    32     %40 = mov %1 (0x0)
    32     %41 = deref_var &flattening_tmp (function_temp mat2)
    32     %42 = deref_array &(*%41)[%40] (function_temp vec2)  // &flattening_tmp[%40]
    32     %43 = mov %2 (0x0)
    32     %44 = deref_var &in0 (function_temp highp mat2)
    32     %45 = deref_array &(*%44)[%43] (function_temp highp vec2)  // &in0[%43]
    32x2   %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &v_coords (shader_in highp float)
    32     %48 = @load_deref (%47) (access=none)
    32x2   %49 = fmul %46, %48.xx
                 @store_deref (%42, %49) (wrmask=xy, access=none)
    32     %50 = mov %3 (0x1)
    32     %51 = deref_var &flattening_tmp (function_temp mat2)
    32     %52 = deref_array &(*%51)[%50] (function_temp vec2)  // &flattening_tmp[%50]
    32     %53 = mov %4 (0x1)
    32     %54 = deref_var &in0 (function_temp highp mat2)
    32     %55 = deref_array &(*%54)[%53] (function_temp highp vec2)  // &in0[%53]
    32x2   %56 = @load_deref (%55) (access=none)
    32     %57 = deref_var &v_coords (shader_in highp float)
    32     %58 = @load_deref (%57) (access=none)
    32x2   %59 = fmul %56, %58.xx
                 @store_deref (%52, %59) (wrmask=xy, access=none)
    32     %60 = deref_var &res (function_temp highp mat2)
    32     %61 = deref_var &flattening_tmp (function_temp mat2)
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%61)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%60)[0] (function_temp highp vec2)  // &res[0]
    32x2   %66 = @load_deref (%63) (access=none)
                 @store_deref (%65, %66) (wrmask=xy, access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%61)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%60)[1] (function_temp highp vec2)  // &res[1]
    32x2   %71 = @load_deref (%68) (access=none)
                 @store_deref (%70, %71) (wrmask=xy, access=none)
    32     %72 = deref_array &(*%61)[*] (function_temp vec2)  // &flattening_tmp[*]
    32     %73 = deref_array &(*%60)[*] (function_temp highp vec2)  // &res[*]
                 @copy_deref (%73, %72) (dst_access=0, src_access=0)
    32     %74 = mov %5 (0x3f800000)
    32x4   %75 = mov %74.xxxx
    32x4   %76 = vec4 %0.x, %0.y, %0.z, %75.w
    32     %77 = mov %6 (0x0)
    32     %78 = deref_var &res (function_temp highp mat2)
    32     %79 = deref_array &(*%78)[%77] (function_temp highp vec2)  // &res[%77]
    32     %80 = deref_array &(*%61)[%77] (function_temp vec2)  // &flattening_tmp[%77]
    32x2   %81 = @load_deref (%80) (access=none)
    32     %82 = mov %7 (0x0)
    32     %83 = mov %81.x
    32     %84 = mov %81.y
    32     %85 = load_const (0x00000001)
    1      %86 = ilt %82, %85 (0x1)
    32     %87 = bcsel %86, %83, %84
    32x4   %88 = mov %87.xxxx
    32x4   %89 = vec4 %88.x, %76.y, %76.z, %76.w
    32     %90 = mov %8 (0x1)
    32     %91 = deref_var &res (function_temp highp mat2)
    32     %92 = deref_array &(*%91)[%90] (function_temp highp vec2)  // &res[%90]
    32     %93 = deref_array &(*%61)[%90] (function_temp vec2)  // &flattening_tmp[%90]
    32x2   %94 = @load_deref (%93) (access=none)
    32     %95 = mov %9 (0x0)
    32     %96 = mov %94.x
    32     %97 = mov %94.y
    32     %98 = load_const (0x00000001)
    1      %99 = ilt %95, %98 (0x1)
    32    %100 = bcsel %99, %96, %97
    32x4  %101 = mov %100.xxxx
    32x4  %102 = vec4 %89.x, %101.y, %89.z, %89.w
    32    %103 = mov %10 (0x0)
    32    %104 = deref_var &res (function_temp highp mat2)
    32    %105 = deref_array &(*%104)[%103] (function_temp highp vec2)  // &res[%103]
    32    %106 = deref_array &(*%61)[%103] (function_temp vec2)  // &flattening_tmp[%103]
    32x2  %107 = @load_deref (%106) (access=none)
    32    %108 = mov %11 (0x1)
    32    %109 = mov %107.x
    32    %110 = mov %107.y
    32    %111 = load_const (0x00000001)
    1     %112 = ilt %108, %111 (0x1)
    32    %113 = bcsel %112, %109, %110
    32    %114 = mov %12 (0x1)
    32    %115 = deref_var &res (function_temp highp mat2)
    32    %116 = deref_array &(*%115)[%114] (function_temp highp vec2)  // &res[%114]
    32    %117 = deref_array &(*%61)[%114] (function_temp vec2)  // &flattening_tmp[%114]
    32x2  %118 = @load_deref (%117) (access=none)
    32    %119 = mov %13 (0x1)
    32    %120 = mov %118.x
    32    %121 = mov %118.y
    32    %122 = load_const (0x00000001)
    1     %123 = ilt %119, %122 (0x1)
    32    %124 = bcsel %123, %120, %121
    32    %125 = fadd %113, %124
    32x4  %126 = mov %125.xxxx
    32x4  %127 = vec4 %102.x, %102.y, %126.z, %102.w
    32    %128 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %129 = mov %127
                 @store_deref (%128, %129) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
";

const DEAD_WRITE_VARS: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:    // preds:
    32x4    %0 = undefined
    32      %1 = load_const (0x00000000 = 0.000000)
    32      %2 = load_const (0x00000000 = 0.000000)
    32      %3 = load_const (0x00000001 = 0.000000)
    32      %4 = load_const (0x00000001 = 0.000000)
    32      %5 = load_const (0x3f800000 = 1.000000)
    32      %6 = load_const (0x00000000 = 0.000000)
    32      %7 = load_const (0x00000000)
    32      %8 = load_const (0x00000001 = 0.000000)
    32      %9 = load_const (0x00000000)
    32     %10 = load_const (0x00000000 = 0.000000)
    32     %11 = load_const (0x00000001)
    32     %12 = load_const (0x00000001 = 0.000000)
    32     %13 = load_const (0x00000001)
    32     %14 = deref_var &in0 (function_temp highp mat2)
    32     %15 = load_const (0x00000000 = 0.000000)
    32     %16 = deref_array &(*%14)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %17 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000) = (1058642330, 1060320051)
    32     %18 = load_const (0x00000001 = 0.000000)
    32     %19 = deref_array &(*%14)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %20 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000) = (-1082130432, +1053609165) = (3212836864, 1053609165)
    32     %21 = load_const (0x00000000 = 0.000000)
    32x2   %22 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32     %23 = load_const (0x00000001 = 0.000000)
    32x2   %24 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %25 = load_const (0x00000000 = 0.000000)
    32     %26 = load_const (0x00000000 = 0.000000)
    32x2   %27 = mov %22 (0x3f19999a, 0x3f333333)
    32     %28 = load_const (0x00000001 = 0.000000)
    32     %29 = load_const (0x00000001 = 0.000000)
    32x2   %30 = mov %24 (0xbf800000, 0x3ecccccd)
    32     %31 = deref_var &in0 (function_temp highp mat2)
    32     %32 = load_const (0x00000000 = 0.000000)
    32     %33 = load_const (0x00000000 = 0.000000)
    32     %34 = deref_array &(*%31)[0] (function_temp highp vec2)  // &in0[0]
    32x2   %35 = mov %27
                 @store_deref (%34, %35) (wrmask=xy, access=none)
    32     %36 = load_const (0x00000001 = 0.000000)
    32     %37 = load_const (0x00000001 = 0.000000)
    32     %38 = deref_array &(*%31)[1] (function_temp highp vec2)  // &in0[1]
    32x2   %39 = mov %30
                 @store_deref (%38, %39) (wrmask=xy, access=none)
    32     %40 = mov %1 (0x0)
    32     %41 = deref_var &flattening_tmp (function_temp mat2)
    32     %42 = deref_array &(*%41)[%40] (function_temp vec2)  // &flattening_tmp[%40]
    32     %43 = mov %2 (0x0)
    32     %44 = deref_var &in0 (function_temp highp mat2)
    32     %45 = deref_array &(*%44)[%43] (function_temp highp vec2)  // &in0[%43]
    32x2   %46 = @load_deref (%45) (access=none)
    32     %47 = deref_var &v_coords (shader_in highp float)
    32     %48 = @load_deref (%47) (access=none)
    32x2   %49 = fmul %46, %48.xx
                 @store_deref (%42, %49) (wrmask=xy, access=none)
    32     %50 = mov %3 (0x1)
    32     %51 = deref_var &flattening_tmp (function_temp mat2)
    32     %52 = deref_array &(*%51)[%50] (function_temp vec2)  // &flattening_tmp[%50]
    32     %53 = mov %4 (0x1)
    32     %54 = deref_var &in0 (function_temp highp mat2)
    32     %55 = deref_array &(*%54)[%53] (function_temp highp vec2)  // &in0[%53]
    32x2   %56 = @load_deref (%55) (access=none)
    32     %57 = deref_var &v_coords (shader_in highp float)
    32     %58 = @load_deref (%57) (access=none)
    32x2   %59 = fmul %56, %58.xx
                 @store_deref (%52, %59) (wrmask=xy, access=none)
    32     %60 = deref_var &res (function_temp highp mat2)
    32     %61 = deref_var &flattening_tmp (function_temp mat2)
    32     %62 = load_const (0x00000000 = 0.000000)
    32     %63 = deref_array &(*%61)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %64 = load_const (0x00000000 = 0.000000)
    32     %65 = deref_array &(*%60)[0] (function_temp highp vec2)  // &res[0]
    32x2   %66 = @load_deref (%63) (access=none)
    32     %67 = load_const (0x00000001 = 0.000000)
    32     %68 = deref_array &(*%61)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %69 = load_const (0x00000001 = 0.000000)
    32     %70 = deref_array &(*%60)[1] (function_temp highp vec2)  // &res[1]
    32x2   %71 = @load_deref (%68) (access=none)
    32     %72 = deref_array &(*%61)[*] (function_temp vec2)  // &flattening_tmp[*]
    32     %73 = deref_array &(*%60)[*] (function_temp highp vec2)  // &res[*]
                 @copy_deref (%73, %72) (dst_access=0, src_access=0)
    32     %74 = mov %5 (0x3f800000)
    32x4   %75 = mov %74.xxxx
    32x4   %76 = vec4 %0.x, %0.y, %0.z, %75.w
    32     %77 = mov %6 (0x0)
    32     %78 = deref_var &res (function_temp highp mat2)
    32     %79 = deref_array &(*%78)[%77] (function_temp highp vec2)  // &res[%77]
    32     %80 = deref_array &(*%61)[%77] (function_temp vec2)  // &flattening_tmp[%77]
    32x2   %81 = @load_deref (%80) (access=none)
    32     %82 = mov %7 (0x0)
    32     %83 = mov %81.x
    32     %84 = mov %81.y
    32     %85 = load_const (0x00000001)
    1      %86 = ilt %82, %85 (0x1)
    32     %87 = bcsel %86, %83, %84
    32x4   %88 = mov %87.xxxx
    32x4   %89 = vec4 %88.x, %76.y, %76.z, %76.w
    32     %90 = mov %8 (0x1)
    32     %91 = deref_var &res (function_temp highp mat2)
    32     %92 = deref_array &(*%91)[%90] (function_temp highp vec2)  // &res[%90]
    32     %93 = deref_array &(*%61)[%90] (function_temp vec2)  // &flattening_tmp[%90]
    32x2   %94 = @load_deref (%93) (access=none)
    32     %95 = mov %9 (0x0)
    32     %96 = mov %94.x
    32     %97 = mov %94.y
    32     %98 = load_const (0x00000001)
    1      %99 = ilt %95, %98 (0x1)
    32    %100 = bcsel %99, %96, %97
    32x4  %101 = mov %100.xxxx
    32x4  %102 = vec4 %89.x, %101.y, %89.z, %89.w
    32    %103 = mov %10 (0x0)
    32    %104 = deref_var &res (function_temp highp mat2)
    32    %105 = deref_array &(*%104)[%103] (function_temp highp vec2)  // &res[%103]
    32    %106 = deref_array &(*%61)[%103] (function_temp vec2)  // &flattening_tmp[%103]
    32x2  %107 = @load_deref (%106) (access=none)
    32    %108 = mov %11 (0x1)
    32    %109 = mov %107.x
    32    %110 = mov %107.y
    32    %111 = load_const (0x00000001)
    1     %112 = ilt %108, %111 (0x1)
    32    %113 = bcsel %112, %109, %110
    32    %114 = mov %12 (0x1)
    32    %115 = deref_var &res (function_temp highp mat2)
    32    %116 = deref_array &(*%115)[%114] (function_temp highp vec2)  // &res[%114]
    32    %117 = deref_array &(*%61)[%114] (function_temp vec2)  // &flattening_tmp[%114]
    32x2  %118 = @load_deref (%117) (access=none)
    32    %119 = mov %13 (0x1)
    32    %120 = mov %118.x
    32    %121 = mov %118.y
    32    %122 = load_const (0x00000001)
    1     %123 = ilt %119, %122 (0x1)
    32    %124 = bcsel %123, %120, %121
    32    %125 = fadd %113, %124
    32x4  %126 = mov %125.xxxx
    32x4  %127 = vec4 %102.x, %102.y, %126.z, %102.w
    32    %128 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %129 = mov %127
                 @store_deref (%128, %129) (wrmask=xyzw, access=none)
                 // succs: b1
    block b1:
}
";

const ROUND2: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32x2   %3 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32x2   %4 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %5 = deref_var &in0 (function_temp highp mat2)
    32     %6 = deref_array &(*%5)[0] (function_temp highp vec2)  // &in0[0]
                @store_deref (%6, %3 (0.600000, 0.700000)) (wrmask=xy, access=none)
    32     %7 = deref_array &(*%5)[1] (function_temp highp vec2)  // &in0[1]
                @store_deref (%7, %4 (-1.000000, 0.400000)) (wrmask=xy, access=none)
    32     %8 = deref_var &flattening_tmp (function_temp mat2)
    32     %9 = deref_array &(*%8)[0] (function_temp vec2)  // &flattening_tmp[0]
    32x2  %10 = @load_deref (%6) (access=none)
    32    %11 = deref_var &v_coords (shader_in highp float)
    32    %12 = @load_deref (%11) (access=none)
    32x2  %13 = fmul %10, %12.xx
                @store_deref (%9, %13) (wrmask=xy, access=none)
    32    %14 = deref_array &(*%8)[1] (function_temp vec2)  // &flattening_tmp[1]
    32x2  %15 = @load_deref (%7) (access=none)
    32x2  %16 = fmul %15, %12.xx
                @store_deref (%14, %16) (wrmask=xy, access=none)
    32    %17 = deref_var &res (function_temp highp mat2)
    32    %18 = deref_array &(*%8)[*] (function_temp vec2)  // &flattening_tmp[*]
    32    %19 = deref_array &(*%17)[*] (function_temp highp vec2)  // &res[*]
                @copy_deref (%19, %18) (dst_access=0, src_access=0)
    32x2  %20 = @load_deref (%9) (access=none)
    1     %21 = load_const (true)
    32    %22 = bcsel %21 (true), %20.x, %20.y
    32x2  %23 = @load_deref (%14) (access=none)
    32    %24 = bcsel %21 (true), %23.x, %23.y
    32x2  %25 = @load_deref (%9) (access=none)
    1     %26 = load_const (false)
    32x2  %27 = @load_deref (%14) (access=none)
    32    %28 = fadd %25.y, %27.y
    32    %29 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %30 = vec4 %22, %24, %28, %2 (0x3f800000)
                @store_deref (%29, %30) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const VARS_TO_SSA: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    decl_var  INTERP_MODE_NONE none highp mat2 in0
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32x2   %3 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32x2   %4 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32     %5 = deref_var &in0 (function_temp highp mat2)
    32     %6 = deref_array &(*%5)[0] (function_temp highp vec2)  // &in0[0]
    32     %7 = deref_array &(*%5)[1] (function_temp highp vec2)  // &in0[1]
    32     %8 = deref_var &flattening_tmp (function_temp mat2)
    32     %9 = deref_array &(*%8)[0] (function_temp vec2)  // &flattening_tmp[0]
    32x2  %10 = mov %3 (0x3f19999a, 0x3f333333)
    32    %11 = deref_var &v_coords (shader_in highp float)
    32    %12 = @load_deref (%11) (access=none)
    32x2  %13 = fmul %10, %12.xx
    32    %14 = deref_array &(*%8)[1] (function_temp vec2)  // &flattening_tmp[1]
    32x2  %15 = mov %4 (0xbf800000, 0x3ecccccd)
    32x2  %16 = fmul %15, %12.xx
    32    %17 = deref_var &res (function_temp highp mat2)
    32    %18 = deref_array &(*%8)[*] (function_temp vec2)  // &flattening_tmp[*]
    32    %19 = deref_array &(*%17)[*] (function_temp highp vec2)  // &res[*]
    32    %20 = load_const (0x00000000 = 0.000000)
    32    %21 = deref_array &(*%8)[0] (function_temp vec2)  // &flattening_tmp[0]
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = deref_array &(*%17)[0] (function_temp highp vec2)  // &res[0]
    32x2  %24 = mov %13
                @store_deref (%23, %24) (wrmask=xy, access=none)
    32    %25 = load_const (0x00000001 = 0.000000)
    32    %26 = deref_array &(*%8)[1] (function_temp vec2)  // &flattening_tmp[1]
    32    %27 = load_const (0x00000001 = 0.000000)
    32    %28 = deref_array &(*%17)[1] (function_temp highp vec2)  // &res[1]
    32x2  %29 = mov %16
                @store_deref (%28, %29) (wrmask=xy, access=none)
    32x2  %30 = mov %13
    1     %31 = load_const (true)
    32    %32 = bcsel %31 (true), %30.x, %30.y
    32x2  %33 = mov %16
    32    %34 = bcsel %31 (true), %33.x, %33.y
    32x2  %35 = mov %13
    1     %36 = load_const (false)
    32x2  %37 = mov %16
    32    %38 = fadd %35.y, %37.y
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %40 = vec4 %32, %34, %38, %2 (0x3f800000)
                @store_deref (%39, %40) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

const DEAD_VARIABLES: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp float v_coords (VARYING_SLOT_VAR0.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32x2   %3 = load_const (0x3f19999a, 0x3f333333) = (0.600000, 0.700000)
    32x2   %4 = load_const (0xbf800000, 0x3ecccccd) = (-1.000000, 0.400000)
    32x2   %5 = mov %3 (0x3f19999a, 0x3f333333)
    32     %6 = deref_var &v_coords (shader_in highp float)
    32     %7 = @load_deref (%6) (access=none)
    32x2   %8 = fmul %5, %7.xx
    32x2   %9 = mov %4 (0xbf800000, 0x3ecccccd)
    32x2  %10 = fmul %9, %7.xx
    32    %11 = load_const (0x00000000 = 0.000000)
    32    %12 = load_const (0x00000000 = 0.000000)
    32x2  %13 = mov %8
    32    %14 = load_const (0x00000001 = 0.000000)
    32    %15 = load_const (0x00000001 = 0.000000)
    32x2  %16 = mov %10
    32x2  %17 = mov %8
    1     %18 = load_const (true)
    32    %19 = bcsel %18 (true), %17.x, %17.y
    32x2  %20 = mov %10
    32    %21 = bcsel %18 (true), %20.x, %20.y
    32x2  %22 = mov %8
    1     %23 = load_const (false)
    32x2  %24 = mov %10
    32    %25 = fadd %22.y, %24.y
    32    %26 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %27 = vec4 %19, %21, %25, %2 (0x3f800000)
                @store_deref (%26, %27) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
