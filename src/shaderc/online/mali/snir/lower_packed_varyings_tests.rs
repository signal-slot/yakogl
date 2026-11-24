// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `gl_nir_lower_packed_varyings` (lower_packed_varyings.rs) against
//! Mesa's own NIR.
//!
//! The case is the pair gm2_varylink_pack_v3v2 (tools/mali/testdata), drawn
//! on Mesa 26.2.1's drm-shim with `NIR_DEBUG=print_vs` / `print_fs`. The
//! link packs its five varyings (a vec2 and four vec3s) into four slots:
//! vUv and vTangent.xy share VAR0, vTangent.z and vBinormal VAR1, vNormal
//! and vViewPosition.x VAR2, vViewPosition.yz VAR3.
//!
//! Mesa prints nothing between the link's last `gl_nir_opts` print (the
//! "before" text) and the print after `nir_lower_io_vars_to_temporaries`.
//! The passes between are `nir_link_varying_precision` (the varyings
//! become mediump: the "before" text has that change made by hand),
//! `assign_final_varying_locations` with `gl_nir_lower_packed_varyings`
//! and its `nir_lower_global_vars_to_local`, then `nir_lower_io_passes`'
//! `nir_sort_variables_by_location` and
//! `nir_lower_io_vars_to_temporaries`. The "after" text is the print two
//! passes later, after `nir_split_var_copies` and `nir_lower_var_copies`,
//! which [`io_vs::lower_outputs_to_temporaries`] makes in the same step.
//! The unused built-in uniforms are left out of both texts (they print
//! outside the impl).
//!
//! The matrix case is the pair fsload_mat3, drawn the same way: its one
//! varying, a mat3, takes nine components from VAR0 on, so its columns are
//! packed as m[0] and m[1].x in VAR0, m[1].yz and m[2].xy in VAR1 and
//! m[2].z in VAR2.
//!
//! The array case is the pair deqp_idxloc_fs_var_vec3_sd: its one varying,
//! a vec3[4], takes twelve components from VAR0 on: var[0] and var[1].x in
//! VAR0, var[1].yz and var[2].xy in VAR1, var[2].z and var[3] in VAR2. Its
//! fragment shader reads the array in a loop, through an index it does not
//! know.

extern crate std;
use std::string::String;
use std::vec::Vec;

use super::link_varyings::{Final, Place, VARYING_SLOT_VAR0};
use super::link_varyings_tests::io_decls;
use super::lower_packed_varyings::gl_nir_lower_packed_varyings;
use super::parse::{impl_of, printed, shader};
use super::{io_link, io_vs, link_varyings, mode, PassError, Shader, Stage};
use crate::shaderc::online::arena::Arena;

/// The link's places of the pair's varyings, in the vertex shader's order
/// (vTangent, vBinormal, vNormal, vUv, vViewPosition at VAR0 to VAR4):
/// `varying_matches_assign_locations` puts the vec2 first, then the vec3s
/// in that order, from component 0 of VAR0 on.
const PLACES: [Place; 5] =
    [place(0, 0, 2, 3), place(1, 1, 1, 3), place(2, 2, 0, 3), place(3, 0, 0, 2), place(4, 2, 3, 3)];

const fn place(temp: i32, slot: i32, frac: u8, comps: u8) -> Place {
    Place {
        temp: VARYING_SLOT_VAR0 + temp,
        fin: Final { location: VARYING_SLOT_VAR0 + slot, frac, comps, packed: true },
    }
}

/// The passes between the two prints, as the pipeline runs them, the
/// varyings at `places`: whether a place changed, and whether a varying
/// was packed.
fn link(sh: &mut Shader, places: &[Place]) -> Result<(bool, bool), PassError> {
    let placed = link_varyings::assign_final_varying_locations(sh, Some(places))?;
    let packed = gl_nir_lower_packed_varyings(sh, places)?;
    io_link::lower_global_vars_to_local(sh)?;
    let m = if sh.stage == Stage::Vertex { mode::SHADER_OUT } else { mode::SHADER_IN };
    io_link::sort_variables_by_location(sh, m)?;
    io_vs::lower_outputs_to_temporaries(sh)?;
    Ok((placed, packed))
}

/// The shader `before` shows, through [`link`] with `places`, prints as
/// `after` does: its impl byte for byte, and its shader inputs and
/// outputs. `moved`: whether a varying's place changes.
fn check(stage: Stage, before: &'static str, after: &'static str, places: &[Place], moved: bool) {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, stage, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    assert_eq!(link(&mut sh, places), Ok((moved, true)));
    let got = printed(&mut sh);
    let want = impl_of(after);
    for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
        assert_eq!(g, w, "line {}:\n{}", k, got);
    }
    assert_eq!(got, want);
    let decls: Vec<&str> = after
        .lines()
        .filter(|l| l.starts_with("decl_var shader_in ") || l.starts_with("decl_var shader_out "))
        .collect();
    let mut want = decls.join("\n");
    want.push('\n');
    assert_eq!(io_decls(&sh), want);
}

/// The vertex shader: each output is copied into its slots at the end of
/// `main`, the double-parked vTangent and vViewPosition in two parts,
/// each with its own load; the `undef`s of the unwritten lanes go to the
/// top of the impl, the last made first.
#[test]
fn the_vertex_shader_packs_its_outputs() {
    check(Stage::Vertex, VS_BEFORE, VS_AFTER, &PLACES, true);
}

/// The fragment shader: each input is copied out of its slots at the
/// start of `main`, in the order of the inputs, a part of a
/// double-parked one stored with its lanes' write mask.
#[test]
fn the_fragment_shader_unpacks_its_inputs() {
    check(Stage::Fragment, FS_BEFORE, FS_AFTER, &PLACES, true);
}

/// fsload_mat3's mat3 at VAR0, its nine components packed.
const MAT3: [Place; 1] = [place(0, 0, 0, 9)];

/// A matrix output is copied into its slots column by column, each column
/// of the variable through a `deref_array` of a constant index made just
/// before it; the column m[1] crosses from VAR0 into VAR1 and m[2] from
/// VAR1 into VAR2, each part with its own load of the column.
#[test]
fn the_vertex_shader_packs_a_matrix() {
    check(Stage::Vertex, MAT3_VS_BEFORE, MAT3_VS_AFTER, &MAT3, false);
}

/// A matrix input is copied out of its slots column by column, a column
/// that crosses a slot boundary stored in two parts with their lanes'
/// write masks.
#[test]
fn the_fragment_shader_unpacks_a_matrix() {
    check(Stage::Fragment, MAT3_FS_BEFORE, MAT3_FS_AFTER, &MAT3, false);
}

/// deqp_idxloc_fs_var_vec3_sd's vec3[4] at VAR0, its twelve components
/// packed.
const VEC3_ARRAY: [Place; 1] = [place(0, 0, 0, 12)];

/// An array output is copied into its slots element by element, each
/// element of the variable through a `deref_array` of a constant index;
/// var[1] and var[2] each cross a slot boundary.
#[test]
fn the_vertex_shader_packs_an_array() {
    check(Stage::Vertex, ARRAY_VS_BEFORE, ARRAY_VS_AFTER, &VEC3_ARRAY, false);
}

/// An array input is copied out of its slots element by element at the
/// start of `main`, before the loop that reads it.
#[test]
fn the_fragment_shader_unpacks_an_array() {
    check(Stage::Fragment, ARRAY_FS_BEFORE, ARRAY_FS_AFTER, &VEC3_ARRAY, false);
}

/// A varying the link does not pack (a vec4 alone in its slot) is left as
/// it is.
#[test]
fn a_varying_not_packed_is_left() {
    let mut places = PLACES;
    for p in places.iter_mut() {
        p.fin.packed = false;
    }
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, VS_BEFORE);
    let was: String = printed(&mut sh);
    assert_eq!(link_varyings::assign_final_varying_locations(&mut sh, Some(&places)), Ok(true));
    assert_eq!(gl_nir_lower_packed_varyings(&mut sh, &places), Ok(false));
    assert_eq!(printed(&mut sh), was);
}

/// A packed varying of another type than a float scalar or vector (its
/// place says 2 components, its type 3) is refused by the pass's name.
#[test]
fn a_varying_of_another_shape_is_refused() {
    let mut places = PLACES;
    places[0].fin.comps = 2;
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, Stage::Vertex, VS_BEFORE);
    assert_eq!(link_varyings::assign_final_varying_locations(&mut sh, Some(&places)), Ok(true));
    assert_eq!(
        gl_nir_lower_packed_varyings(&mut sh, &places),
        Err(PassError::Refused {
            pass: "gl_nir_lower_packed_varyings",
            shape: "a varying whose place has another component count than its type",
        })
    );
}

/// The vertex shader after the link's last `gl_nir_opts` print, the five
/// varyings made mediump.
const VS_BEFORE: &str = r#"decl_var uniform INTERP_MODE_NONE none highp mat4 mvp (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec3 normal (VERT_ATTRIB_GENERIC1.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec3 tangent (VERT_ATTRIB_GENERIC2.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uv (VERT_ATTRIB_GENERIC3.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 vTangent (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 vBinormal (VARYING_SLOT_VAR1.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 vNormal (VARYING_SLOT_VAR2.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec2 vUv (VARYING_SLOT_VAR3.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 vViewPosition (VARYING_SLOT_VAR4.xyz, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x00000002 = 0.000000)
    32     %3 = load_const (0x00000003 = 0.000000)
    32     %4 = deref_var &vViewPosition (shader_out mediump vec3)
    32     %5 = deref_var &position (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    32x3   %7 = mov %6.xyz
                @store_deref (%4, %7) (wrmask=xyz, access=none)
    32     %8 = deref_var &vNormal (shader_out mediump vec3)
    32     %9 = deref_var &normal (shader_in highp vec3)
    32x3  %10 = @load_deref (%9) (access=none)
                @store_deref (%8, %10) (wrmask=xyz, access=none)
    32    %11 = deref_var &vTangent (shader_out mediump vec3)
    32    %12 = deref_var &tangent (shader_in highp vec3)
    32x3  %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=xyz, access=none)
    32    %14 = deref_var &vBinormal (shader_out mediump vec3)
    32x3  %15 = fmul %10, %13
                @store_deref (%14, %15) (wrmask=xyz, access=none)
    32    %16 = deref_var &vUv (shader_out mediump vec2)
    32    %17 = deref_var &uv (shader_in highp vec2)
    32x2  %18 = @load_deref (%17) (access=none)
                @store_deref (%16, %18) (wrmask=xy, access=none)
    32    %19 = deref_var &mvp (uniform highp mat4)
    32    %20 = deref_array &(*%19)[0] (uniform highp vec4)  // &mvp[0]
    32x4  %21 = @load_deref (%20) (access=none)
    32x4  %22 = fmul %21, %6.xxxx
    32    %23 = deref_array &(*%19)[1] (uniform highp vec4)  // &mvp[1]
    32x4  %24 = @load_deref (%23) (access=none)
    32x4  %25 = fmul %24, %6.yyyy
    32x4  %26 = fadd %22, %25
    32    %27 = deref_array &(*%19)[2] (uniform highp vec4)  // &mvp[2]
    32x4  %28 = @load_deref (%27) (access=none)
    32x4  %29 = fmul %28, %6.zzzz
    32x4  %30 = fadd %26, %29
    32    %31 = deref_array &(*%19)[3] (uniform highp vec4)  // &mvp[3]
    32x4  %32 = @load_deref (%31) (access=none)
    32x4  %33 = fmul %32, %6.wwww
    32x4  %34 = fadd %30, %33
    32    %35 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%35, %34) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#;

/// The vertex shader after `nir_lower_var_copies`.
const VS_AFTER: &str = r#"decl_var uniform INTERP_MODE_NONE none highp mat4 mvp (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec3 normal (VERT_ATTRIB_GENERIC1.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec3 tangent (VERT_ATTRIB_GENERIC2.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 uv (VERT_ATTRIB_GENERIC3.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:vTangent.xy,vUv (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:vTangent.z,vBinormal (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:vNormal,vViewPosition.x (VARYING_SLOT_VAR2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec2 packed:vViewPosition.yz (VARYING_SLOT_VAR3.xy, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:vTangent.xy,vUv-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:vTangent.z,vBinormal-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:vNormal,vViewPosition.x-temp
decl_var  INTERP_MODE_NONE none mediump vec2 out@packed:vViewPosition.yz-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump vec3 vTangent
    decl_var  INTERP_MODE_NONE none mediump vec3 vBinormal
    decl_var  INTERP_MODE_NONE none mediump vec3 vNormal
    decl_var  INTERP_MODE_NONE none mediump vec2 vUv
    decl_var  INTERP_MODE_NONE none mediump vec3 vViewPosition
    block b0:    // preds:
    32      %0 = undefined
    32      %1 = undefined
    32      %2 = undefined
    32      %3 = undefined
    32      %4 = undefined
    32      %5 = undefined
    32      %6 = undefined
    32      %7 = undefined
    32      %8 = undefined
    32      %9 = undefined
    32     %10 = undefined
    32     %11 = undefined
    32     %12 = load_const (0x00000000 = 0.000000)
    32     %13 = load_const (0x00000001 = 0.000000)
    32     %14 = load_const (0x00000002 = 0.000000)
    32     %15 = load_const (0x00000003 = 0.000000)
    32     %16 = deref_var &vViewPosition (function_temp mediump vec3)
    32     %17 = deref_var &position (shader_in highp vec4)
    32x4   %18 = @load_deref (%17) (access=none)
    32x3   %19 = mov %18.xyz
                 @store_deref (%16, %19) (wrmask=xyz, access=none)
    32     %20 = deref_var &vNormal (function_temp mediump vec3)
    32     %21 = deref_var &normal (shader_in highp vec3)
    32x3   %22 = @load_deref (%21) (access=none)
                 @store_deref (%20, %22) (wrmask=xyz, access=none)
    32     %23 = deref_var &vTangent (function_temp mediump vec3)
    32     %24 = deref_var &tangent (shader_in highp vec3)
    32x3   %25 = @load_deref (%24) (access=none)
                 @store_deref (%23, %25) (wrmask=xyz, access=none)
    32     %26 = deref_var &vBinormal (function_temp mediump vec3)
    32x3   %27 = fmul %22, %25
                 @store_deref (%26, %27) (wrmask=xyz, access=none)
    32     %28 = deref_var &vUv (function_temp mediump vec2)
    32     %29 = deref_var &uv (shader_in highp vec2)
    32x2   %30 = @load_deref (%29) (access=none)
                 @store_deref (%28, %30) (wrmask=xy, access=none)
    32     %31 = deref_var &mvp (uniform highp mat4)
    32     %32 = deref_array &(*%31)[0] (uniform highp vec4)  // &mvp[0]
    32x4   %33 = @load_deref (%32) (access=none)
    32x4   %34 = fmul %33, %18.xxxx
    32     %35 = deref_array &(*%31)[1] (uniform highp vec4)  // &mvp[1]
    32x4   %36 = @load_deref (%35) (access=none)
    32x4   %37 = fmul %36, %18.yyyy
    32x4   %38 = fadd %34, %37
    32     %39 = deref_array &(*%31)[2] (uniform highp vec4)  // &mvp[2]
    32x4   %40 = @load_deref (%39) (access=none)
    32x4   %41 = fmul %40, %18.zzzz
    32x4   %42 = fadd %38, %41
    32     %43 = deref_array &(*%31)[3] (uniform highp vec4)  // &mvp[3]
    32x4   %44 = @load_deref (%43) (access=none)
    32x4   %45 = fmul %44, %18.wwww
    32x4   %46 = fadd %42, %45
    32     %47 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
                 @store_deref (%47, %46) (wrmask=xyzw, access=none)
    32     %48 = deref_var &vTangent (function_temp mediump vec3)
    32x3   %49 = @load_deref (%48) (access=none)
    32x2   %50 = mov %49.xy
    32     %51 = deref_var &out@packed:vTangent.xy,vUv-temp (shader_temp mediump vec4)
    32     %52 = mov %50.x
    32     %53 = mov %50.y
    32x4   %54 = vec4 %11, %10, %52, %53
                 @store_deref (%51, %54) (wrmask=zw, access=none)
    32x3   %55 = @load_deref (%48) (access=none)
    32     %56 = mov %55.z
    32     %57 = deref_var &out@packed:vTangent.z,vBinormal-temp (shader_temp mediump vec4)
    32x4   %58 = vec4 %56, %9, %8, %7
                 @store_deref (%57, %58) (wrmask=x, access=none)
    32     %59 = deref_var &vBinormal (function_temp mediump vec3)
    32     %60 = deref_var &out@packed:vTangent.z,vBinormal-temp (shader_temp mediump vec4)
    32x3   %61 = @load_deref (%59) (access=none)
    32     %62 = mov %61.x
    32     %63 = mov %61.y
    32     %64 = mov %61.z
    32x4   %65 = vec4 %6, %62, %63, %64
                 @store_deref (%60, %65) (wrmask=yzw, access=none)
    32     %66 = deref_var &vNormal (function_temp mediump vec3)
    32     %67 = deref_var &out@packed:vNormal,vViewPosition.x-temp (shader_temp mediump vec4)
    32x3   %68 = @load_deref (%66) (access=none)
    32     %69 = mov %68.x
    32     %70 = mov %68.y
    32     %71 = mov %68.z
    32x4   %72 = vec4 %69, %70, %71, %5
                 @store_deref (%67, %72) (wrmask=xyz, access=none)
    32     %73 = deref_var &vUv (function_temp mediump vec2)
    32     %74 = deref_var &out@packed:vTangent.xy,vUv-temp (shader_temp mediump vec4)
    32x2   %75 = @load_deref (%73) (access=none)
    32     %76 = mov %75.x
    32     %77 = mov %75.y
    32x4   %78 = vec4 %76, %77, %4, %3
                 @store_deref (%74, %78) (wrmask=xy, access=none)
    32     %79 = deref_var &vViewPosition (function_temp mediump vec3)
    32x3   %80 = @load_deref (%79) (access=none)
    32     %81 = mov %80.x
    32     %82 = deref_var &out@packed:vNormal,vViewPosition.x-temp (shader_temp mediump vec4)
    32x4   %83 = vec4 %2, %1, %0, %81
                 @store_deref (%82, %83) (wrmask=w, access=none)
    32x3   %84 = @load_deref (%79) (access=none)
    32x2   %85 = mov %84.yz
    32     %86 = deref_var &out@packed:vViewPosition.yz-temp (shader_temp mediump vec2)
                 @store_deref (%86, %85) (wrmask=xy, access=none)
    32     %87 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32     %88 = deref_var &gl_Position (shader_out highp vec4)
    32x4   %89 = @load_deref (%87) (access=none)
                 @store_deref (%88, %89) (wrmask=xyzw, access=none)
    32     %90 = deref_var &out@packed:vTangent.xy,vUv-temp (shader_temp mediump vec4)
    32     %91 = deref_var &packed:vTangent.xy,vUv (shader_out mediump vec4)
    32x4   %92 = @load_deref (%90) (access=none)
                 @store_deref (%91, %92) (wrmask=xyzw, access=none)
    32     %93 = deref_var &out@packed:vTangent.z,vBinormal-temp (shader_temp mediump vec4)
    32     %94 = deref_var &packed:vTangent.z,vBinormal (shader_out mediump vec4)
    32x4   %95 = @load_deref (%93) (access=none)
                 @store_deref (%94, %95) (wrmask=xyzw, access=none)
    32     %96 = deref_var &out@packed:vNormal,vViewPosition.x-temp (shader_temp mediump vec4)
    32     %97 = deref_var &packed:vNormal,vViewPosition.x (shader_out mediump vec4)
    32x4   %98 = @load_deref (%96) (access=none)
                 @store_deref (%97, %98) (wrmask=xyzw, access=none)
    32     %99 = deref_var &out@packed:vViewPosition.yz-temp (shader_temp mediump vec2)
    32    %100 = deref_var &packed:vViewPosition.yz (shader_out mediump vec2)
    32x2  %101 = @load_deref (%99) (access=none)
                 @store_deref (%100, %101) (wrmask=xy, access=none)
                 // succs: b1
    block b1:
}
"#;

/// The fragment shader after the link's last `gl_nir_opts` print.
const FS_BEFORE: &str = r#"decl_var shader_in INTERP_MODE_NONE none mediump vec3 vTangent (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 vBinormal (VARYING_SLOT_VAR1.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 vNormal (VARYING_SLOT_VAR2.xyz, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec2 vUv (VARYING_SLOT_VAR3.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3 vViewPosition (VARYING_SLOT_VAR4.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3c00 = 1.000000)
    32     %1 = deref_var &vTangent (shader_in mediump vec3)
    32x3   %2 = @load_deref (%1) (access=none)
    16x3   %3 = f2fmp %2
    32     %4 = deref_var &vBinormal (shader_in mediump vec3)
    32x3   %5 = @load_deref (%4) (access=none)
    16x3   %6 = f2fmp %5
    16x3   %7 = fadd %3, %6
    32     %8 = deref_var &vNormal (shader_in mediump vec3)
    32x3   %9 = @load_deref (%8) (access=none)
    16x3  %10 = f2fmp %9
    16x3  %11 = fadd %7, %10
    32    %12 = deref_var &vViewPosition (shader_in mediump vec3)
    32x3  %13 = @load_deref (%12) (access=none)
    16x3  %14 = f2fmp %13
    16x3  %15 = fadd %11, %14
    16x2  %16 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    32    %17 = deref_var &vUv (shader_in mediump vec2)
    32x2  %18 = @load_deref (%17) (access=none)
    16x2  %19 = f2fmp %18
    32    %20 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %21 = vec4 %15.x, %15.y, %15.z, %0 (0x3c00)
    16x4  %22 = vec4 %19.x, %19.y, %16 (0x0, 0x0).x, %16 (0x0, 0x0).y
    16x4  %23 = fadd %21, %22
    32x4  %24 = f2f32 %23
                @store_deref (%20, %24) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#;

/// The fragment shader after `nir_lower_var_copies`.
const FS_AFTER: &str = r#"decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:vTangent.xy,vUv (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:vTangent.z,vBinormal (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:vNormal,vViewPosition.x (VARYING_SLOT_VAR2.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec2 packed:vViewPosition.yz (VARYING_SLOT_VAR3.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none mediump vec4 out@gl_FragColor-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump vec3 vTangent
    decl_var  INTERP_MODE_NONE none mediump vec3 vBinormal
    decl_var  INTERP_MODE_NONE none mediump vec3 vNormal
    decl_var  INTERP_MODE_NONE none mediump vec2 vUv
    decl_var  INTERP_MODE_NONE none mediump vec3 vViewPosition
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = deref_var &vTangent (function_temp mediump vec3)
    32     %7 = deref_var &packed:vTangent.xy,vUv (shader_in mediump vec4)
    32x4   %8 = @load_deref (%7) (access=none)
    32x2   %9 = mov %8.zw
    32    %10 = mov %9.x
    32    %11 = mov %9.y
    32x3  %12 = vec3 %10, %11, %5
                @store_deref (%6, %12) (wrmask=xy, access=none)
    32    %13 = deref_var &packed:vTangent.z,vBinormal (shader_in mediump vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32    %15 = mov %14.x
    32x3  %16 = vec3 %4, %3, %15
                @store_deref (%6, %16) (wrmask=z, access=none)
    32    %17 = deref_var &vBinormal (function_temp mediump vec3)
    32    %18 = deref_var &packed:vTangent.z,vBinormal (shader_in mediump vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x3  %20 = mov %19.yzw
                @store_deref (%17, %20) (wrmask=xyz, access=none)
    32    %21 = deref_var &vNormal (function_temp mediump vec3)
    32    %22 = deref_var &packed:vNormal,vViewPosition.x (shader_in mediump vec4)
    32x4  %23 = @load_deref (%22) (access=none)
    32x3  %24 = mov %23.xyz
                @store_deref (%21, %24) (wrmask=xyz, access=none)
    32    %25 = deref_var &vUv (function_temp mediump vec2)
    32    %26 = deref_var &packed:vTangent.xy,vUv (shader_in mediump vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32x2  %28 = mov %27.xy
                @store_deref (%25, %28) (wrmask=xy, access=none)
    32    %29 = deref_var &vViewPosition (function_temp mediump vec3)
    32    %30 = deref_var &packed:vNormal,vViewPosition.x (shader_in mediump vec4)
    32x4  %31 = @load_deref (%30) (access=none)
    32    %32 = mov %31.w
    32x3  %33 = vec3 %32, %2, %1
                @store_deref (%29, %33) (wrmask=x, access=none)
    32    %34 = deref_var &packed:vViewPosition.yz (shader_in mediump vec2)
    32x2  %35 = @load_deref (%34) (access=none)
    32    %36 = mov %35.x
    32    %37 = mov %35.y
    32x3  %38 = vec3 %0, %36, %37
                @store_deref (%29, %38) (wrmask=yz, access=none)
    16    %39 = load_const (0x3c00 = 1.000000)
    32    %40 = deref_var &vTangent (function_temp mediump vec3)
    32x3  %41 = @load_deref (%40) (access=none)
    16x3  %42 = f2fmp %41
    32    %43 = deref_var &vBinormal (function_temp mediump vec3)
    32x3  %44 = @load_deref (%43) (access=none)
    16x3  %45 = f2fmp %44
    16x3  %46 = fadd %42, %45
    32    %47 = deref_var &vNormal (function_temp mediump vec3)
    32x3  %48 = @load_deref (%47) (access=none)
    16x3  %49 = f2fmp %48
    16x3  %50 = fadd %46, %49
    32    %51 = deref_var &vViewPosition (function_temp mediump vec3)
    32x3  %52 = @load_deref (%51) (access=none)
    16x3  %53 = f2fmp %52
    16x3  %54 = fadd %50, %53
    16x2  %55 = load_const (0x0000, 0x0000) = (0.000000, 0.000000)
    32    %56 = deref_var &vUv (function_temp mediump vec2)
    32x2  %57 = @load_deref (%56) (access=none)
    16x2  %58 = f2fmp %57
    32    %59 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    16x4  %60 = vec4 %54.x, %54.y, %54.z, %39 (0x3c00)
    16x4  %61 = vec4 %58.x, %58.y, %55 (0x0, 0x0).x, %55 (0x0, 0x0).y
    16x4  %62 = fadd %60, %61
    32x4  %63 = f2f32 %62
                @store_deref (%59, %63) (wrmask=xyzw, access=none)
    32    %64 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    32    %65 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %66 = @load_deref (%64) (access=none)
                @store_deref (%65, %66) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#;

/// fsload_mat3's vertex shader after the link's last `gl_nir_opts` print,
/// its varying made mediump.
const MAT3_VS_BEFORE: &str = r#"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_a (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump mat3 m (VARYING_SLOT_VAR0.abcdefghi, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x00000002 = 0.000000)
    32     %3 = deref_var &gl_Position (shader_out highp vec4)
    32     %4 = deref_var &a_pos (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &a_b (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &a_a (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
    32    %10 = deref_var &m (shader_out mediump mat3)
    32    %11 = deref_array &(*%10)[0] (shader_out mediump vec3)  // &m[0]
    32x3  %12 = mov %7.xyz
                @store_deref (%11, %12) (wrmask=xyz, access=none)
    32    %13 = deref_array &(*%10)[1] (shader_out mediump vec3)  // &m[1]
    32x3  %14 = mov %9.xyz
                @store_deref (%13, %14) (wrmask=xyz, access=none)
    32    %15 = deref_array &(*%10)[2] (shader_out mediump vec3)  // &m[2]
    32x3  %16 = mov %7.yzw
                @store_deref (%15, %16) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
"#;

/// fsload_mat3's vertex shader after `nir_lower_var_copies`.
const MAT3_VS_AFTER: &str = r#"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_a (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_b (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:m[0],m[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:m[1].yz,m[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float packed:m[2].z (VARYING_SLOT_VAR2.x, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:m[0],m[1].x-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:m[1].yz,m[2].xy-temp
decl_var  INTERP_MODE_NONE none mediump float out@packed:m[2].z-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump mat3 m
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = undefined
    32     %7 = undefined
    32     %8 = load_const (0x00000000 = 0.000000)
    32     %9 = load_const (0x00000001 = 0.000000)
    32    %10 = load_const (0x00000002 = 0.000000)
    32    %11 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %12 = deref_var &a_pos (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
                @store_deref (%11, %13) (wrmask=xyzw, access=none)
    32    %14 = deref_var &a_b (shader_in highp vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    32    %16 = deref_var &a_a (shader_in highp vec4)
    32x4  %17 = @load_deref (%16) (access=none)
    32    %18 = deref_var &m (function_temp mediump mat3)
    32    %19 = deref_array &(*%18)[0] (function_temp mediump vec3)  // &m[0]
    32x3  %20 = mov %15.xyz
                @store_deref (%19, %20) (wrmask=xyz, access=none)
    32    %21 = deref_array &(*%18)[1] (function_temp mediump vec3)  // &m[1]
    32x3  %22 = mov %17.xyz
                @store_deref (%21, %22) (wrmask=xyz, access=none)
    32    %23 = deref_array &(*%18)[2] (function_temp mediump vec3)  // &m[2]
    32x3  %24 = mov %15.yzw
                @store_deref (%23, %24) (wrmask=xyz, access=none)
    32    %25 = deref_var &m (function_temp mediump mat3)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = deref_array &(*%25)[0] (function_temp mediump vec3)  // &m[0]
    32    %28 = deref_var &out@packed:m[0],m[1].x-temp (shader_temp mediump vec4)
    32x3  %29 = @load_deref (%27) (access=none)
    32    %30 = mov %29.x
    32    %31 = mov %29.y
    32    %32 = mov %29.z
    32x4  %33 = vec4 %30, %31, %32, %7
                @store_deref (%28, %33) (wrmask=xyz, access=none)
    32    %34 = load_const (0x00000001 = 0.000000)
    32    %35 = deref_array &(*%25)[1] (function_temp mediump vec3)  // &m[1]
    32x3  %36 = @load_deref (%35) (access=none)
    32    %37 = mov %36.x
    32    %38 = deref_var &out@packed:m[0],m[1].x-temp (shader_temp mediump vec4)
    32x4  %39 = vec4 %6, %5, %4, %37
                @store_deref (%38, %39) (wrmask=w, access=none)
    32x3  %40 = @load_deref (%35) (access=none)
    32x2  %41 = mov %40.yz
    32    %42 = deref_var &out@packed:m[1].yz,m[2].xy-temp (shader_temp mediump vec4)
    32    %43 = mov %41.x
    32    %44 = mov %41.y
    32x4  %45 = vec4 %43, %44, %3, %2
                @store_deref (%42, %45) (wrmask=xy, access=none)
    32    %46 = load_const (0x00000002 = 0.000000)
    32    %47 = deref_array &(*%25)[2] (function_temp mediump vec3)  // &m[2]
    32x3  %48 = @load_deref (%47) (access=none)
    32x2  %49 = mov %48.xy
    32    %50 = deref_var &out@packed:m[1].yz,m[2].xy-temp (shader_temp mediump vec4)
    32    %51 = mov %49.x
    32    %52 = mov %49.y
    32x4  %53 = vec4 %1, %0, %51, %52
                @store_deref (%50, %53) (wrmask=zw, access=none)
    32x3  %54 = @load_deref (%47) (access=none)
    32    %55 = mov %54.z
    32    %56 = deref_var &out@packed:m[2].z-temp (shader_temp mediump float)
                @store_deref (%56, %55) (wrmask=x, access=none)
    32    %57 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %58 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %59 = @load_deref (%57) (access=none)
                @store_deref (%58, %59) (wrmask=xyzw, access=none)
    32    %60 = deref_var &out@packed:m[0],m[1].x-temp (shader_temp mediump vec4)
    32    %61 = deref_var &packed:m[0],m[1].x (shader_out mediump vec4)
    32x4  %62 = @load_deref (%60) (access=none)
                @store_deref (%61, %62) (wrmask=xyzw, access=none)
    32    %63 = deref_var &out@packed:m[1].yz,m[2].xy-temp (shader_temp mediump vec4)
    32    %64 = deref_var &packed:m[1].yz,m[2].xy (shader_out mediump vec4)
    32x4  %65 = @load_deref (%63) (access=none)
                @store_deref (%64, %65) (wrmask=xyzw, access=none)
    32    %66 = deref_var &out@packed:m[2].z-temp (shader_temp mediump float)
    32    %67 = deref_var &packed:m[2].z (shader_out mediump float)
    32    %68 = @load_deref (%66) (access=none)
                @store_deref (%67, %68) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
"#;

/// fsload_mat3's fragment shader after the link's last `gl_nir_opts` print.
const MAT3_FS_BEFORE: &str = r#"decl_var shader_in INTERP_MODE_NONE none mediump mat3 m (VARYING_SLOT_VAR0.abcdefghi, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001 = 0.000000)
    16x3  %1 = load_const (0x3800, 0x3400, 0x3c00) = (0.500000, 0.250000, 1.000000)
    32    %2 = deref_var &m (shader_in mediump mat3)
    32    %3 = deref_array &(*%2)[1] (shader_in mediump vec3)  // &m[1]
    32x3  %4 = @load_deref (%3) (access=none)
    16x3  %5 = f2fmp %4
    32    %6 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %7 = vec4 %5.y, %1 (0x3800, 0x3400, 0x3c00).x, %1 (0x3800, 0x3400, 0x3c00).y, %1 (0x3800, 0x3400, 0x3c00).z
    32x4  %8 = f2f32 %7
               @store_deref (%6, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
"#;

/// fsload_mat3's fragment shader after `nir_lower_var_copies`.
const MAT3_FS_AFTER: &str = r#"decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:m[0],m[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:m[1].yz,m[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float packed:m[2].z (VARYING_SLOT_VAR2.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none mediump vec4 out@gl_FragColor-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump mat3 m
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = deref_var &m (function_temp mediump mat3)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = deref_array &(*%6)[0] (function_temp mediump vec3)  // &m[0]
    32     %9 = deref_var &packed:m[0],m[1].x (shader_in mediump vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x3  %11 = mov %10.xyz
                @store_deref (%8, %11) (wrmask=xyz, access=none)
    32    %12 = load_const (0x00000001 = 0.000000)
    32    %13 = deref_array &(*%6)[1] (function_temp mediump vec3)  // &m[1]
    32    %14 = deref_var &packed:m[0],m[1].x (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    32    %16 = mov %15.w
    32x3  %17 = vec3 %16, %5, %4
                @store_deref (%13, %17) (wrmask=x, access=none)
    32    %18 = deref_var &packed:m[1].yz,m[2].xy (shader_in mediump vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x2  %20 = mov %19.xy
    32    %21 = mov %20.x
    32    %22 = mov %20.y
    32x3  %23 = vec3 %3, %21, %22
                @store_deref (%13, %23) (wrmask=yz, access=none)
    32    %24 = load_const (0x00000002 = 0.000000)
    32    %25 = deref_array &(*%6)[2] (function_temp mediump vec3)  // &m[2]
    32    %26 = deref_var &packed:m[1].yz,m[2].xy (shader_in mediump vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32x2  %28 = mov %27.zw
    32    %29 = mov %28.x
    32    %30 = mov %28.y
    32x3  %31 = vec3 %29, %30, %2
                @store_deref (%25, %31) (wrmask=xy, access=none)
    32    %32 = deref_var &packed:m[2].z (shader_in mediump float)
    32    %33 = @load_deref (%32) (access=none)
    32x3  %34 = vec3 %1, %0, %33
                @store_deref (%25, %34) (wrmask=z, access=none)
    32    %35 = load_const (0x00000001 = 0.000000)
    16x3  %36 = load_const (0x3800, 0x3400, 0x3c00) = (0.500000, 0.250000, 1.000000)
    32    %37 = deref_var &m (function_temp mediump mat3)
    32    %38 = deref_array &(*%37)[1] (function_temp mediump vec3)  // &m[1]
    32x3  %39 = @load_deref (%38) (access=none)
    16x3  %40 = f2fmp %39
    32    %41 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    16x4  %42 = vec4 %40.y, %36 (0x3800, 0x3400, 0x3c00).x, %36 (0x3800, 0x3400, 0x3c00).y, %36 (0x3800, 0x3400, 0x3c00).z
    32x4  %43 = f2f32 %42
                @store_deref (%41, %43) (wrmask=xyzw, access=none)
    32    %44 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    32    %45 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %46 = @load_deref (%44) (access=none)
                @store_deref (%45, %46) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#;

/// deqp_idxloc_fs_var_vec3_sd's vertex shader after the link's last
/// `gl_nir_opts` print.
const ARRAY_VS_BEFORE: &str = r#"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3[4] var (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x3f000000 = 0.500000)
    32     %3 = load_const (0x00000002 = 0.000000)
    32     %4 = load_const (0x3e800000 = 0.250000)
    32     %5 = load_const (0x00000003 = 0.000000)
    32     %6 = load_const (0x3e000000 = 0.125000)
    32     %7 = deref_var &gl_Position (shader_out highp vec4)
    32     %8 = deref_var &a_position (shader_in highp vec4)
    32x4   %9 = @load_deref (%8) (access=none)
                @store_deref (%7, %9) (wrmask=xyzw, access=none)
    32    %10 = deref_var &var (shader_out mediump vec3[4])
    32    %11 = deref_array &(*%10)[0] (shader_out mediump vec3)  // &var[0]
    32    %12 = deref_var &a_coords (shader_in highp vec4)
    32x4  %13 = @load_deref (%12) (access=none)
    32x3  %14 = mov %13.xyz
                @store_deref (%11, %14) (wrmask=xyz, access=none)
    32    %15 = deref_array &(*%10)[1] (shader_out mediump vec3)  // &var[1]
    32x3  %16 = fmul %13.xyz, %2 (0.500000).xxx
                @store_deref (%15, %16) (wrmask=xyz, access=none)
    32    %17 = deref_array &(*%10)[2] (shader_out mediump vec3)  // &var[2]
    32x3  %18 = fmul %13.xyz, %4 (0.250000).xxx
                @store_deref (%17, %18) (wrmask=xyz, access=none)
    32    %19 = deref_array &(*%10)[3] (shader_out mediump vec3)  // &var[3]
    32x3  %20 = fmul %13.xyz, %6 (0.125000).xxx
                @store_deref (%19, %20) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
"#;

/// deqp_idxloc_fs_var_vec3_sd's vertex shader after `nir_lower_var_copies`.
const ARRAY_VS_AFTER: &str = r#"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[0],var[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[1].yz,var[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 packed:var[2].z,var[3] (VARYING_SLOT_VAR2.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:var[0],var[1].x-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:var[1].yz,var[2].xy-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@packed:var[2].z,var[3]-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump vec3[4] var
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = undefined
    32     %7 = undefined
    32     %8 = undefined
    32     %9 = undefined
    32    %10 = undefined
    32    %11 = undefined
    32    %12 = load_const (0x00000000 = 0.000000)
    32    %13 = load_const (0x00000001 = 0.000000)
    32    %14 = load_const (0x3f000000 = 0.500000)
    32    %15 = load_const (0x00000002 = 0.000000)
    32    %16 = load_const (0x3e800000 = 0.250000)
    32    %17 = load_const (0x00000003 = 0.000000)
    32    %18 = load_const (0x3e000000 = 0.125000)
    32    %19 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %20 = deref_var &a_position (shader_in highp vec4)
    32x4  %21 = @load_deref (%20) (access=none)
                @store_deref (%19, %21) (wrmask=xyzw, access=none)
    32    %22 = deref_var &var (function_temp mediump vec3[4])
    32    %23 = deref_array &(*%22)[0] (function_temp mediump vec3)  // &var[0]
    32    %24 = deref_var &a_coords (shader_in highp vec4)
    32x4  %25 = @load_deref (%24) (access=none)
    32x3  %26 = mov %25.xyz
                @store_deref (%23, %26) (wrmask=xyz, access=none)
    32    %27 = deref_array &(*%22)[1] (function_temp mediump vec3)  // &var[1]
    32x3  %28 = fmul %25.xyz, %14 (0.500000).xxx
                @store_deref (%27, %28) (wrmask=xyz, access=none)
    32    %29 = deref_array &(*%22)[2] (function_temp mediump vec3)  // &var[2]
    32x3  %30 = fmul %25.xyz, %16 (0.250000).xxx
                @store_deref (%29, %30) (wrmask=xyz, access=none)
    32    %31 = deref_array &(*%22)[3] (function_temp mediump vec3)  // &var[3]
    32x3  %32 = fmul %25.xyz, %18 (0.125000).xxx
                @store_deref (%31, %32) (wrmask=xyz, access=none)
    32    %33 = deref_var &var (function_temp mediump vec3[4])
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = deref_array &(*%33)[0] (function_temp mediump vec3)  // &var[0]
    32    %36 = deref_var &out@packed:var[0],var[1].x-temp (shader_temp mediump vec4)
    32x3  %37 = @load_deref (%35) (access=none)
    32    %38 = mov %37.x
    32    %39 = mov %37.y
    32    %40 = mov %37.z
    32x4  %41 = vec4 %38, %39, %40, %11
                @store_deref (%36, %41) (wrmask=xyz, access=none)
    32    %42 = load_const (0x00000001 = 0.000000)
    32    %43 = deref_array &(*%33)[1] (function_temp mediump vec3)  // &var[1]
    32x3  %44 = @load_deref (%43) (access=none)
    32    %45 = mov %44.x
    32    %46 = deref_var &out@packed:var[0],var[1].x-temp (shader_temp mediump vec4)
    32x4  %47 = vec4 %10, %9, %8, %45
                @store_deref (%46, %47) (wrmask=w, access=none)
    32x3  %48 = @load_deref (%43) (access=none)
    32x2  %49 = mov %48.yz
    32    %50 = deref_var &out@packed:var[1].yz,var[2].xy-temp (shader_temp mediump vec4)
    32    %51 = mov %49.x
    32    %52 = mov %49.y
    32x4  %53 = vec4 %51, %52, %7, %6
                @store_deref (%50, %53) (wrmask=xy, access=none)
    32    %54 = load_const (0x00000002 = 0.000000)
    32    %55 = deref_array &(*%33)[2] (function_temp mediump vec3)  // &var[2]
    32x3  %56 = @load_deref (%55) (access=none)
    32x2  %57 = mov %56.xy
    32    %58 = deref_var &out@packed:var[1].yz,var[2].xy-temp (shader_temp mediump vec4)
    32    %59 = mov %57.x
    32    %60 = mov %57.y
    32x4  %61 = vec4 %5, %4, %59, %60
                @store_deref (%58, %61) (wrmask=zw, access=none)
    32x3  %62 = @load_deref (%55) (access=none)
    32    %63 = mov %62.z
    32    %64 = deref_var &out@packed:var[2].z,var[3]-temp (shader_temp mediump vec4)
    32x4  %65 = vec4 %63, %3, %2, %1
                @store_deref (%64, %65) (wrmask=x, access=none)
    32    %66 = load_const (0x00000003 = 0.000000)
    32    %67 = deref_array &(*%33)[3] (function_temp mediump vec3)  // &var[3]
    32    %68 = deref_var &out@packed:var[2].z,var[3]-temp (shader_temp mediump vec4)
    32x3  %69 = @load_deref (%67) (access=none)
    32    %70 = mov %69.x
    32    %71 = mov %69.y
    32    %72 = mov %69.z
    32x4  %73 = vec4 %0, %70, %71, %72
                @store_deref (%68, %73) (wrmask=yzw, access=none)
    32    %74 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %75 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %76 = @load_deref (%74) (access=none)
                @store_deref (%75, %76) (wrmask=xyzw, access=none)
    32    %77 = deref_var &out@packed:var[0],var[1].x-temp (shader_temp mediump vec4)
    32    %78 = deref_var &packed:var[0],var[1].x (shader_out mediump vec4)
    32x4  %79 = @load_deref (%77) (access=none)
                @store_deref (%78, %79) (wrmask=xyzw, access=none)
    32    %80 = deref_var &out@packed:var[1].yz,var[2].xy-temp (shader_temp mediump vec4)
    32    %81 = deref_var &packed:var[1].yz,var[2].xy (shader_out mediump vec4)
    32x4  %82 = @load_deref (%80) (access=none)
                @store_deref (%81, %82) (wrmask=xyzw, access=none)
    32    %83 = deref_var &out@packed:var[2].z,var[3]-temp (shader_temp mediump vec4)
    32    %84 = deref_var &packed:var[2].z,var[3] (shader_out mediump vec4)
    32x4  %85 = @load_deref (%83) (access=none)
                @store_deref (%84, %85) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
"#;

/// deqp_idxloc_fs_var_vec3_sd's fragment shader after the link's last
/// `gl_nir_opts` print.
const ARRAY_FS_BEFORE: &str = r#"decl_var uniform INTERP_MODE_NONE none mediump int ui_four (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec3[4] var (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32     %1 = load_const (0x00000001)
    16x3   %2 = load_const (0x0000, 0x0000, 0x0000) = (0.000000, 0.000000, 0.000000)
    32     %3 = deref_var &ui_four (uniform mediump int)
    32     %4 = @load_deref (%3) (access=none)
    1      %5 = ilt %0 (0x0), %4
                // succs: b1 b19
    if %5 {
        block b1:   // preds: b0
        32     %6 = deref_var &var (shader_in mediump vec3[4])
        32     %7 = deref_array &(*%6)[0] (shader_in mediump vec3)  // &var[0]
        32x3   %8 = @load_deref (%7) (access=none)
        16x3   %9 = f2fmp %8
        1     %10 = ilt %1 (0x1), %4
                    // succs: b2 b17
        if %10 {
            block b2:   // preds: b1
            32    %11 = deref_array &(*%6)[1] (shader_in mediump vec3)  // &var[1]
            32x3  %12 = @load_deref (%11) (access=none)
            16x3  %13 = f2fmp %12
            16x3  %14 = fadd %9, %13
            32    %15 = load_const (0x00000002)
            1     %16 = ilt %15 (0x2), %4
                        // succs: b3 b15
            if %16 {
                block b3:   // preds: b2
                32    %17 = deref_array &(*%6)[2] (shader_in mediump vec3)  // &var[2]
                32x3  %18 = @load_deref (%17) (access=none)
                16x3  %19 = f2fmp %18
                16x3  %20 = fadd %14, %19
                32    %21 = load_const (0x00000003)
                1     %22 = ilt %21 (0x3), %4
                            // succs: b4 b13
                if %22 {
                    block b4:   // preds: b3
                    32    %23 = deref_array &(*%6)[3] (shader_in mediump vec3)  // &var[3]
                    32x3  %24 = @load_deref (%23) (access=none)
                    16x3  %25 = f2fmp %24
                    16x3  %26 = fadd %20, %25
                    32    %27 = load_const (0x00000004)
                    1     %28 = ilt %27 (0x4), %4
                                // succs: b5 b11
                    if %28 {
                        block b5:  // preds: b4, succs: b6
                        loop {
                            block b6:   // preds: b5 b9
                            32    %29 = phi b5: %27 (0x4), b9: %31
                            16x3  %30 = load_const (0x7e00, 0x7e00, 0x7e00) = (nan, nan, nan)
                            32    %31 = iadd %29, %1 (0x1)
                            1     %32 = ige %31, %4
                                        // succs: b7 b8
                            if %32 {
                                block b7:// preds: b6
                                break
                                // succs: b10
                            } else {
                                block b8:  // preds: b6, succs: b9
                            }
                            block b9:  // preds: b8, succs: b6
                        }
                        block b10:  // preds: b7, succs: b12
                    } else {
                        block b11:  // preds: b4, succs: b12
                    }
                    block b12:  // preds: b10 b11
                    16x3  %33 = phi b10: %30 (nan, nan, nan), b11: %26
                                // succs: b14
                } else {
                    block b13:  // preds: b3, succs: b14
                }
                block b14:  // preds: b12 b13
                16x3  %34 = phi b12: %33, b13: %20
                            // succs: b16
            } else {
                block b15:  // preds: b2, succs: b16
            }
            block b16:  // preds: b14 b15
            16x3  %35 = phi b14: %34, b15: %14
                        // succs: b18
        } else {
            block b17:  // preds: b1, succs: b18
        }
        block b18:  // preds: b16 b17
        16x3  %36 = phi b16: %35, b17: %9
                    // succs: b20
    } else {
        block b19:  // preds: b0, succs: b20
    }
    block b20:  // preds: b18 b19
    16x3  %37 = phi b18: %36, b19: %2 (0.000000, 0.000000, 0.000000)
    16    %38 = load_const (0x3c00 = 1.000000)
    32    %39 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %40 = vec4 %37.x, %37.y, %37.z, %38 (0x3c00)
    32x4  %41 = f2f32 %40
                @store_deref (%39, %41) (wrmask=xyzw, access=none)
                // succs: b21
    block b21:
}
"#;

/// deqp_idxloc_fs_var_vec3_sd's fragment shader after
/// `nir_lower_var_copies`.
const ARRAY_FS_AFTER: &str = r#"decl_var uniform INTERP_MODE_NONE none mediump int ui_four (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[0],var[1].x (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[1].yz,var[2].xy (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 packed:var[2].z,var[3] (VARYING_SLOT_VAR2.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none mediump vec4 out@gl_FragColor-temp
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none mediump vec3[4] var
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = undefined
    32     %5 = undefined
    32     %6 = deref_var &var (function_temp mediump vec3[4])
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = deref_array &(*%6)[0] (function_temp mediump vec3)  // &var[0]
    32     %9 = deref_var &packed:var[0],var[1].x (shader_in mediump vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32x3  %11 = mov %10.xyz
                @store_deref (%8, %11) (wrmask=xyz, access=none)
    32    %12 = load_const (0x00000001 = 0.000000)
    32    %13 = deref_array &(*%6)[1] (function_temp mediump vec3)  // &var[1]
    32    %14 = deref_var &packed:var[0],var[1].x (shader_in mediump vec4)
    32x4  %15 = @load_deref (%14) (access=none)
    32    %16 = mov %15.w
    32x3  %17 = vec3 %16, %5, %4
                @store_deref (%13, %17) (wrmask=x, access=none)
    32    %18 = deref_var &packed:var[1].yz,var[2].xy (shader_in mediump vec4)
    32x4  %19 = @load_deref (%18) (access=none)
    32x2  %20 = mov %19.xy
    32    %21 = mov %20.x
    32    %22 = mov %20.y
    32x3  %23 = vec3 %3, %21, %22
                @store_deref (%13, %23) (wrmask=yz, access=none)
    32    %24 = load_const (0x00000002 = 0.000000)
    32    %25 = deref_array &(*%6)[2] (function_temp mediump vec3)  // &var[2]
    32    %26 = deref_var &packed:var[1].yz,var[2].xy (shader_in mediump vec4)
    32x4  %27 = @load_deref (%26) (access=none)
    32x2  %28 = mov %27.zw
    32    %29 = mov %28.x
    32    %30 = mov %28.y
    32x3  %31 = vec3 %29, %30, %2
                @store_deref (%25, %31) (wrmask=xy, access=none)
    32    %32 = deref_var &packed:var[2].z,var[3] (shader_in mediump vec4)
    32x4  %33 = @load_deref (%32) (access=none)
    32    %34 = mov %33.x
    32x3  %35 = vec3 %1, %0, %34
                @store_deref (%25, %35) (wrmask=z, access=none)
    32    %36 = load_const (0x00000003 = 0.000000)
    32    %37 = deref_array &(*%6)[3] (function_temp mediump vec3)  // &var[3]
    32    %38 = deref_var &packed:var[2].z,var[3] (shader_in mediump vec4)
    32x4  %39 = @load_deref (%38) (access=none)
    32x3  %40 = mov %39.yzw
                @store_deref (%37, %40) (wrmask=xyz, access=none)
    32    %41 = load_const (0x00000000)
    32    %42 = load_const (0x00000001)
    16x3  %43 = load_const (0x0000, 0x0000, 0x0000) = (0.000000, 0.000000, 0.000000)
    32    %44 = deref_var &ui_four (uniform mediump int)
    32    %45 = @load_deref (%44) (access=none)
    1     %46 = ilt %41 (0x0), %45
                // succs: b1 b19
    if %46 {
        block b1:   // preds: b0
        32    %47 = deref_var &var (function_temp mediump vec3[4])
        32    %48 = deref_array &(*%47)[0] (function_temp mediump vec3)  // &var[0]
        32x3  %49 = @load_deref (%48) (access=none)
        16x3  %50 = f2fmp %49
        1     %51 = ilt %42 (0x1), %45
                    // succs: b2 b17
        if %51 {
            block b2:   // preds: b1
            32    %52 = deref_array &(*%47)[1] (function_temp mediump vec3)  // &var[1]
            32x3  %53 = @load_deref (%52) (access=none)
            16x3  %54 = f2fmp %53
            16x3  %55 = fadd %50, %54
            32    %56 = load_const (0x00000002)
            1     %57 = ilt %56 (0x2), %45
                        // succs: b3 b15
            if %57 {
                block b3:   // preds: b2
                32    %58 = deref_array &(*%47)[2] (function_temp mediump vec3)  // &var[2]
                32x3  %59 = @load_deref (%58) (access=none)
                16x3  %60 = f2fmp %59
                16x3  %61 = fadd %55, %60
                32    %62 = load_const (0x00000003)
                1     %63 = ilt %62 (0x3), %45
                            // succs: b4 b13
                if %63 {
                    block b4:   // preds: b3
                    32    %64 = deref_array &(*%47)[3] (function_temp mediump vec3)  // &var[3]
                    32x3  %65 = @load_deref (%64) (access=none)
                    16x3  %66 = f2fmp %65
                    16x3  %67 = fadd %61, %66
                    32    %68 = load_const (0x00000004)
                    1     %69 = ilt %68 (0x4), %45
                                // succs: b5 b11
                    if %69 {
                        block b5:  // preds: b4, succs: b6
                        loop {
                            block b6:   // preds: b5 b9
                            32    %70 = phi b5: %68 (0x4), b9: %72
                            16x3  %71 = load_const (0x7e00, 0x7e00, 0x7e00) = (nan, nan, nan)
                            32    %72 = iadd %70, %42 (0x1)
                            1     %73 = ige %72, %45
                                        // succs: b7 b8
                            if %73 {
                                block b7:// preds: b6
                                break
                                // succs: b10
                            } else {
                                block b8:  // preds: b6, succs: b9
                            }
                            block b9:  // preds: b8, succs: b6
                        }
                        block b10:  // preds: b7, succs: b12
                    } else {
                        block b11:  // preds: b4, succs: b12
                    }
                    block b12:  // preds: b10 b11
                    16x3  %74 = phi b10: %71 (nan, nan, nan), b11: %67
                                // succs: b14
                } else {
                    block b13:  // preds: b3, succs: b14
                }
                block b14:  // preds: b12 b13
                16x3  %75 = phi b12: %74, b13: %61
                            // succs: b16
            } else {
                block b15:  // preds: b2, succs: b16
            }
            block b16:  // preds: b14 b15
            16x3  %76 = phi b14: %75, b15: %55
                        // succs: b18
        } else {
            block b17:  // preds: b1, succs: b18
        }
        block b18:  // preds: b16 b17
        16x3  %77 = phi b16: %76, b17: %50
                    // succs: b20
    } else {
        block b19:  // preds: b0, succs: b20
    }
    block b20:  // preds: b18 b19
    16x3  %78 = phi b18: %77, b19: %43 (0.000000, 0.000000, 0.000000)
    16    %79 = load_const (0x3c00 = 1.000000)
    32    %80 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    16x4  %81 = vec4 %78.x, %78.y, %78.z, %79 (0x3c00)
    32x4  %82 = f2f32 %81
                @store_deref (%80, %82) (wrmask=xyzw, access=none)
    32    %83 = deref_var &out@gl_FragColor-temp (shader_temp mediump vec4)
    32    %84 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %85 = @load_deref (%83) (access=none)
                @store_deref (%84, %85) (wrmask=xyzw, access=none)
                // succs: b21
    block b21:
}
"#;
