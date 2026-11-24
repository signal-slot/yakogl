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

/// The passes between the two prints, as the pipeline runs them.
fn link(sh: &mut Shader) -> Result<bool, PassError> {
    let placed = link_varyings::assign_final_varying_locations(sh, Some(&PLACES))?;
    let packed = gl_nir_lower_packed_varyings(sh, &PLACES)?;
    io_link::lower_global_vars_to_local(sh)?;
    let m = if sh.stage == Stage::Vertex { mode::SHADER_OUT } else { mode::SHADER_IN };
    io_link::sort_variables_by_location(sh, m)?;
    io_vs::lower_outputs_to_temporaries(sh)?;
    Ok(placed && packed)
}

/// The shader `before` shows, through [`link`], prints as `after` does:
/// its impl byte for byte, and its shader inputs and outputs.
fn check(stage: Stage, before: &'static str, after: &'static str) {
    let mut buf = std::vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = shader(&arena, stage, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    assert_eq!(link(&mut sh), Ok(true));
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
    check(Stage::Vertex, VS_BEFORE, VS_AFTER);
}

/// The fragment shader: each input is copied out of its slots at the
/// start of `main`, in the order of the inputs, a part of a
/// double-parked one stored with its lanes' write mask.
#[test]
fn the_fragment_shader_unpacks_its_inputs() {
    check(Stage::Fragment, FS_BEFORE, FS_AFTER);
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
