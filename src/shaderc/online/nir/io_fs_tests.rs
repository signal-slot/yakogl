// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fragment IO passes (io_fs.rs) against Mesa's NIR text.
//!
//! Each case is Mesa 26.2.1's NIR of a committed reference pair's fragment
//! shader (tools/mali/testdata/<pair>.vert/.frag, drawn on the drm-shim
//! with NIR_DEBUG=print_fs): the dump before the pass (the last one before
//! the pass's name, with its `decl_var` lines) and the one after it (the
//! dump that follows the name). The cases of the last three passes are
//! cut down: the `deref_var` lines of shader variables (dead since
//! `nir_lower_io`) and, for the last two, the seven dead zero constants
//! that `panfrost_nir_remove_fragcolor_stores` leaves are taken out of
//! both texts, and the rest is numbered and padded again as
//! nir_print_shader does. None of these passes reads or makes such a line.
//! The test reads the "before" text ([`parse::shader`]), checks that the
//! printer gives it back, runs the pass and compares the printer's text
//! with "after", byte for byte.

extern crate std;
use std::string::String;

use super::io_fs::*;
use super::parse::{self, impl_of, printed};
use super::*;
use crate::shaderc::online::arena::Arena;

/// Reads `before`, checks the printer gives it back, runs `pass` and
/// returns its progress and the printer's text.
fn run<F>(before: &'static str, pass: F) -> (bool, String)
where
    F: FnOnce(&mut Shader) -> Result<bool, PassError>,
{
    let mut buf = std::vec![0u8; 1 << 18];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    let progress = pass(&mut sh).unwrap();
    (progress, printed(&mut sh))
}

/// Reads `before` and runs `pass`, which must refuse; the shader must
/// print as it did before.
fn refused<F>(before: &'static str, pass: F) -> PassError
where
    F: FnOnce(&mut Shader) -> Result<bool, PassError>,
{
    let mut buf = std::vec![0u8; 1 << 18];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, before);
    let was = printed(&mut sh);
    let err = pass(&mut sh).unwrap_err();
    assert_eq!(printed(&mut sh), was, "a refusal changed the shader");
    err
}

// ---- nir_lower_fragcolor (pan_shader.c:555-562, max_draw_buffers 8) ----

/// fvgtest_green, nir_lower_fragcolor: before.
const FRAGCOLOR_GREEN_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32    %1 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%1, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
/// fvgtest_green, nir_lower_fragcolor: after.
const FRAGCOLOR_GREEN_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32    %1 = deref_var &gl_FragData[0] (shader_out mediump vec4)
               @store_deref (%1, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %2 = deref_var &gl_FragData[1] (shader_out vec4)
               @store_deref (%2, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %3 = deref_var &gl_FragData[2] (shader_out vec4)
               @store_deref (%3, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %4 = deref_var &gl_FragData[3] (shader_out vec4)
               @store_deref (%4, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %5 = deref_var &gl_FragData[4] (shader_out vec4)
               @store_deref (%5, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %6 = deref_var &gl_FragData[5] (shader_out vec4)
               @store_deref (%6, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %7 = deref_var &gl_FragData[6] (shader_out vec4)
               @store_deref (%7, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
    32    %8 = deref_var &gl_FragData[7] (shader_out vec4)
               @store_deref (%8, %0 (0.000000, 1.000000, 0.000000, 1.000000)) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, nir_lower_fragcolor: before.
const FRAGCOLOR_FTCOORD_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32    %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %2 = @load_deref (%1) (access=none)
    32x4  %3 = vec4 %2.x, %2.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32    %4 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%4, %3) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, nir_lower_fragcolor: after.
const FRAGCOLOR_FTCOORD_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    32x4   %3 = vec4 %2.x, %2.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %4 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%4, %3) (wrmask=xyzw, access=none)
    32     %5 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%5, %3) (wrmask=xyzw, access=none)
    32     %6 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%6, %3) (wrmask=xyzw, access=none)
    32     %7 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%7, %3) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%8, %3) (wrmask=xyzw, access=none)
    32     %9 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%9, %3) (wrmask=xyzw, access=none)
    32    %10 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%10, %3) (wrmask=xyzw, access=none)
    32    %11 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%11, %3) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, nir_lower_fragcolor: before.
const FRAGCOLOR_ALPHA2_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec3 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyz, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR1 (shader_in mediump vec3)
    32x3   %1 = @load_deref (%0) (access=none)
    16x2   %2 = f2fmp %1.xy
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x2   %5 = f2fmp %4.zw
    16x2   %6 = f2fmp %4.xy
    16     %7 = f2fmp %1.z
    16x4   %8 = vec4 %2.x, %5.y, %6.x, %7
    32x4   %9 = f2f32 %8
    32    %10 = deref_var &gl_FragColor (shader_out mediump vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, nir_lower_fragcolor: after.
const FRAGCOLOR_ALPHA2_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR1 (shader_in mediump vec3)
    32x3   %1 = @load_deref (%0) (access=none)
    16x2   %2 = f2fmp %1.xy
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    16x2   %5 = f2fmp %4.zw
    16x2   %6 = f2fmp %4.xy
    16     %7 = f2fmp %1.z
    16x4   %8 = vec4 %2.x, %5.y, %6.x, %7
    32x4   %9 = f2f32 %8
    32    %10 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
    32    %11 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%11, %9) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%12, %9) (wrmask=xyzw, access=none)
    32    %13 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%13, %9) (wrmask=xyzw, access=none)
    32    %14 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%14, %9) (wrmask=xyzw, access=none)
    32    %15 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%15, %9) (wrmask=xyzw, access=none)
    32    %16 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%16, %9) (wrmask=xyzw, access=none)
    32    %17 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%17, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// negmul_vs_varying, nir_lower_fragcolor: before.
const FRAGCOLOR_NEGMUL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    16x2  %0 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32    %1 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2  %2 = @load_deref (%1) (access=none)
    16x2  %3 = f2fmp %2
    16x4  %4 = vec4 %3.x, %3.y, %0 (0x0, 0x3c00).x, %0 (0x0, 0x3c00).y
    32x4  %5 = f2f32 %4
    32    %6 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%6, %5) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
/// negmul_vs_varying, nir_lower_fragcolor: after.
const FRAGCOLOR_NEGMUL_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x2   %0 = load_const (0x0000, 0x3c00) = (0.000000, 1.000000)
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    16x2   %3 = f2fmp %2
    16x4   %4 = vec4 %3.x, %3.y, %0 (0x0, 0x3c00).x, %0 (0x0, 0x3c00).y
    32x4   %5 = f2f32 %4
    32     %6 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%6, %5) (wrmask=xyzw, access=none)
    32     %7 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%7, %5) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%8, %5) (wrmask=xyzw, access=none)
    32     %9 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%9, %5) (wrmask=xyzw, access=none)
    32    %10 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%10, %5) (wrmask=xyzw, access=none)
    32    %11 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%11, %5) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%12, %5) (wrmask=xyzw, access=none)
    32    %13 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%13, %5) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// case114_v, nir_lower_fragcolor: before.
const FRAGCOLOR_CASE114_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = deref_var &fragColor (shader_out highp vec4)
               @store_deref (%2, %1) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";

/// Runs `nir_lower_fragcolor` with 8 draw buffers on a GLSL ES 1.00
/// shader's gl_FragColor store (`outputs_written` COLOR, `num_outputs` 1)
/// and checks Mesa's header facts after it: `outputs_written` 4-11 and
/// `outputs` 8.
fn fragcolor(before: &'static str, after: &'static str) {
    let mut info = FsInfo { outputs_written: 1 << FRAG_RESULT_COLOR, num_outputs: 1, ..FsInfo::default() };
    let (progress, text) = run(before, |sh| nir_lower_fragcolor(sh, 8, &mut info));
    assert!(progress);
    assert_eq!(text, impl_of(after));
    assert_eq!(info, FsInfo { outputs_written: 0xff << FRAG_RESULT_DATA0, num_outputs: 8, ..FsInfo::default() });
}

/// gl_FragColor from a constant (fvgtest_green).
#[test]
fn fragcolor_of_a_constant() {
    fragcolor(FRAGCOLOR_GREEN_BEFORE, FRAGCOLOR_GREEN_AFTER);
}

/// gl_FragColor from one highp varying (fvgtest_ftcoord).
#[test]
fn fragcolor_of_a_highp_varying() {
    fragcolor(FRAGCOLOR_FTCOORD_BEFORE, FRAGCOLOR_FTCOORD_AFTER);
}

/// gl_FragColor from two varyings of different widths, mediump
/// (fsconv_alpha2).
#[test]
fn fragcolor_of_varyings_of_two_widths() {
    fragcolor(FRAGCOLOR_ALPHA2_BEFORE, FRAGCOLOR_ALPHA2_AFTER);
}

/// gl_FragColor from one mediump varying (negmul_vs_varying).
#[test]
fn fragcolor_of_a_mediump_varying() {
    fragcolor(FRAGCOLOR_NEGMUL_BEFORE, FRAGCOLOR_NEGMUL_AFTER);
}

/// A GLSL ES 3.00 shader's own output at location 0 is not gl_FragColor:
/// no progress (Panfrost does not even call the pass, pan_shader.c:555-557;
/// the text is the NIR at its place, case114_v).
#[test]
fn fragcolor_leaves_another_output() {
    let mut info = FsInfo { outputs_written: 1 << FRAG_RESULT_DATA0, num_outputs: 1, ..FsInfo::default() };
    let (progress, text) = run(FRAGCOLOR_CASE114_BEFORE, |sh| nir_lower_fragcolor(sh, 8, &mut info));
    assert!(!progress);
    assert_eq!(text, impl_of(FRAGCOLOR_CASE114_BEFORE));
    assert_eq!(info, FsInfo { outputs_written: 1 << FRAG_RESULT_DATA0, num_outputs: 1, ..FsInfo::default() });
}

/// gl_FragData: a store through an element of the output array.
#[test]
fn fragcolor_refuses_gl_fragdata() {
    const BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4[8] gl_FragData (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
    32    %2 = deref_var &gl_FragData (shader_out mediump vec4[8])
    32    %3 = deref_array &(*%2)[0] (shader_out mediump vec4)  // &gl_FragData[0]
               @store_deref (%3, %0) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    let mut info = FsInfo::default();
    assert_eq!(
        refused(BEFORE, |sh| nir_lower_fragcolor(sh, 8, &mut info)),
        PassError::Refused {
            pass: "nir_lower_fragcolor",
            shape: "an output stored through an array element (gl_FragData)"
        }
    );
}

/// A texture look-up is passed over (Mesa's pass walks the intrinsics
/// only); more than 8 draw buffers are refused.
#[test]
fn fragcolor_passes_a_look_up_and_refuses_nine_buffers() {
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    let coord = b.load_const(32, &[0, 0]).unwrap();
    let mut tex = Tex::new(TexOp::Tex, SamplerDim::D2, AluType::FLOAT32);
    tex.coord_components = 2;
    let i = b.sh.tex_create(tex, &[(TexSrcType::Coord, coord)], 4, 32).unwrap();
    b.insert(i).unwrap();
    let mut info = FsInfo::default();
    assert_eq!(nir_lower_fragcolor(&mut sh, 8, &mut info), Ok(false));
    let err = refused(FRAGCOLOR_DEMOTE_BEFORE, |sh| nir_lower_fragcolor(sh, 9, &mut info));
    assert_eq!(err, PassError::Refused { pass: "nir_lower_fragcolor", shape: "more than 8 draw buffers" });
}

// ---- panfrost_nir_remove_fragcolor_stores (pan_shader.c:139-142) ----

/// fvgtest_green, panfrost_nir_remove_fragcolor_stores: before.
const REMOVE_GREEN_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %2 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %2 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA1 slots=1, xfb())  // gl_FragData[1]
    32    %3 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %3 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA2 slots=1, xfb())  // gl_FragData[2]
    32    %4 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %4 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA3 slots=1, xfb())  // gl_FragData[3]
    32    %5 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %5 (0x0)) (base=4, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA4 slots=1, xfb())  // gl_FragData[4]
    32    %6 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %6 (0x0)) (base=5, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA5 slots=1, xfb())  // gl_FragData[5]
    32    %7 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %7 (0x0)) (base=6, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA6 slots=1, xfb())  // gl_FragData[6]
    32    %8 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %8 (0x0)) (base=7, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA7 slots=1, xfb())  // gl_FragData[7]
               // succs: b1
    block b1:
}
";
/// fvgtest_green, panfrost_nir_remove_fragcolor_stores: after.
const REMOVE_GREEN_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x4  %0 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    32    %1 = load_const (0x00000000)
               @store_output (%0 (0.000000, 1.000000, 0.000000, 1.000000), %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %2 = load_const (0x00000000 = 0.000000)
    32    %3 = load_const (0x00000000 = 0.000000)
    32    %4 = load_const (0x00000000 = 0.000000)
    32    %5 = load_const (0x00000000 = 0.000000)
    32    %6 = load_const (0x00000000 = 0.000000)
    32    %7 = load_const (0x00000000 = 0.000000)
    32    %8 = load_const (0x00000000 = 0.000000)
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, panfrost_nir_remove_fragcolor_stores: before.
const REMOVE_FTCOORD_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32x4   %4 = vec4 %3.x, %3.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %5 = load_const (0x00000000)
                @store_output (%4, %5 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %6 = load_const (0x00000000)
                @store_output (%4, %6 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA1 slots=1, xfb())  // gl_FragData[1]
    32     %7 = load_const (0x00000000)
                @store_output (%4, %7 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA2 slots=1, xfb())  // gl_FragData[2]
    32     %8 = load_const (0x00000000)
                @store_output (%4, %8 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA3 slots=1, xfb())  // gl_FragData[3]
    32     %9 = load_const (0x00000000)
                @store_output (%4, %9 (0x0)) (base=4, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA4 slots=1, xfb())  // gl_FragData[4]
    32    %10 = load_const (0x00000000)
                @store_output (%4, %10 (0x0)) (base=5, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA5 slots=1, xfb())  // gl_FragData[5]
    32    %11 = load_const (0x00000000)
                @store_output (%4, %11 (0x0)) (base=6, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA6 slots=1, xfb())  // gl_FragData[6]
    32    %12 = load_const (0x00000000)
                @store_output (%4, %12 (0x0)) (base=7, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA7 slots=1, xfb())  // gl_FragData[7]
                // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, panfrost_nir_remove_fragcolor_stores: after.
const REMOVE_FTCOORD_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = load_const (0x00000000)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %3 = @load_interpolated_input (%2, %1 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32x4   %4 = vec4 %3.x, %3.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %5 = load_const (0x00000000)
                @store_output (%4, %5 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = load_const (0x00000000 = 0.000000)
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = load_const (0x00000000 = 0.000000)
    32    %12 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, panfrost_nir_remove_fragcolor_stores: before.
const REMOVE_ALPHA2_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec3 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyz, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x3   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // VARYING_SLOT_VAR1
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x4   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    32x4   %6 = vec4 %2.x, %5.w, %5.x, %2.z
    32     %7 = load_const (0x00000000)
                @store_output (%6, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %8 = load_const (0x00000000)
                @store_output (%6, %8 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA1 slots=1, xfb())  // gl_FragData[1]
    32     %9 = load_const (0x00000000)
                @store_output (%6, %9 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA2 slots=1, xfb())  // gl_FragData[2]
    32    %10 = load_const (0x00000000)
                @store_output (%6, %10 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA3 slots=1, xfb())  // gl_FragData[3]
    32    %11 = load_const (0x00000000)
                @store_output (%6, %11 (0x0)) (base=4, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA4 slots=1, xfb())  // gl_FragData[4]
    32    %12 = load_const (0x00000000)
                @store_output (%6, %12 (0x0)) (base=5, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA5 slots=1, xfb())  // gl_FragData[5]
    32    %13 = load_const (0x00000000)
                @store_output (%6, %13 (0x0)) (base=6, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA6 slots=1, xfb())  // gl_FragData[6]
    32    %14 = load_const (0x00000000)
                @store_output (%6, %14 (0x0)) (base=7, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA7 slots=1, xfb())  // gl_FragData[7]
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, panfrost_nir_remove_fragcolor_stores: after.
const REMOVE_ALPHA2_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x3   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump)  // VARYING_SLOT_VAR1
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x4   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    32x4   %6 = vec4 %2.x, %5.w, %5.x, %2.z
    32     %7 = load_const (0x00000000)
                @store_output (%6, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %8 = load_const (0x00000000 = 0.000000)
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = load_const (0x00000000 = 0.000000)
    32    %12 = load_const (0x00000000 = 0.000000)
    32    %13 = load_const (0x00000000 = 0.000000)
    32    %14 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// negmul_vs_varying, panfrost_nir_remove_fragcolor_stores: before.
const REMOVE_NEGMUL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x3f800000 = 1.000000)
    32x4   %5 = vec4 %2.x, %2.y, %3 (0x0), %4 (0x3f800000)
    32     %6 = load_const (0x00000000)
                @store_output (%5, %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %7 = load_const (0x00000000)
                @store_output (%5, %7 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA1 slots=1, xfb())  // gl_FragData[1]
    32     %8 = load_const (0x00000000)
                @store_output (%5, %8 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA2 slots=1, xfb())  // gl_FragData[2]
    32     %9 = load_const (0x00000000)
                @store_output (%5, %9 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA3 slots=1, xfb())  // gl_FragData[3]
    32    %10 = load_const (0x00000000)
                @store_output (%5, %10 (0x0)) (base=4, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA4 slots=1, xfb())  // gl_FragData[4]
    32    %11 = load_const (0x00000000)
                @store_output (%5, %11 (0x0)) (base=5, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA5 slots=1, xfb())  // gl_FragData[5]
    32    %12 = load_const (0x00000000)
                @store_output (%5, %12 (0x0)) (base=6, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA6 slots=1, xfb())  // gl_FragData[6]
    32    %13 = load_const (0x00000000)
                @store_output (%5, %13 (0x0)) (base=7, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA7 slots=1, xfb())  // gl_FragData[7]
                // succs: b1
    block b1:
}
";
/// negmul_vs_varying, panfrost_nir_remove_fragcolor_stores: after.
const REMOVE_NEGMUL_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %2 = @load_interpolated_input (%1, %0 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x3f800000 = 1.000000)
    32x4   %5 = vec4 %2.x, %2.y, %3 (0x0), %4 (0x3f800000)
    32     %6 = load_const (0x00000000)
                @store_output (%5, %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = load_const (0x00000000 = 0.000000)
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = load_const (0x00000000 = 0.000000)
    32    %12 = load_const (0x00000000 = 0.000000)
    32    %13 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";

/// The cases' framebuffer has one colour buffer: the key's
/// `nr_cbufs_for_fragcolor` is 1.
fn remove(before: &'static str, after: &'static str) {
    let (progress, text) = run(before, |sh| panfrost_nir_remove_fragcolor_stores(sh, 1));
    assert!(progress);
    assert_eq!(text, impl_of(after));
}

/// The stores of a constant to gl_FragData[1..8] go (fvgtest_green).
#[test]
fn remove_stores_of_a_constant() {
    remove(REMOVE_GREEN_BEFORE, REMOVE_GREEN_AFTER);
}

/// Of a highp varying (fvgtest_ftcoord).
#[test]
fn remove_stores_of_a_highp_varying() {
    remove(REMOVE_FTCOORD_BEFORE, REMOVE_FTCOORD_AFTER);
}

/// Of two varyings of different widths (fsconv_alpha2).
#[test]
fn remove_stores_of_varyings_of_two_widths() {
    remove(REMOVE_ALPHA2_BEFORE, REMOVE_ALPHA2_AFTER);
}

/// Of a mediump varying (negmul_vs_varying).
#[test]
fn remove_stores_of_a_mediump_varying() {
    remove(REMOVE_NEGMUL_BEFORE, REMOVE_NEGMUL_AFTER);
}

/// With 8 colour buffers every store stays (`location - DATA0 >=
/// nr_cbufs` holds for none).
#[test]
fn remove_stores_keeps_the_stores_of_bound_buffers() {
    let (progress, text) = run(REMOVE_GREEN_BEFORE, |sh| panfrost_nir_remove_fragcolor_stores(sh, 8));
    assert!(!progress);
    assert_eq!(text, impl_of(REMOVE_GREEN_BEFORE));
}

// ---- pan_nir_lower_fs_inputs (bifrost_nir.c:927-928, arch 10) ----

use super::io_vs::{slot, VaryingSection, VaryingSlot};

/// The Mali-G610's arch.
const ARCH: u32 = 10;

/// A generic slot of the vertex shader's varying layout. The pass reads
/// only its location and offset; the type and size are not read.
const fn generic(location: u8, offset: i32) -> Option<VaryingSlot> {
    Some(VaryingSlot { location, alu_type: AluType::FLOAT32, ncomps: 4, section: VaryingSection::Generic, offset })
}

/// The layout as the cases' loads read it, by driver location: the byte
/// offsets are those of Mesa's `load_var_buf_pan` in the text after the
/// pass.
const LAYOUT: [Option<VaryingSlot>; 2] = [generic(slot::VAR0, 0), generic(slot::VAR0 + 1, 16)];

/// fvgtest_green, pan_nir_lower_fs_inputs: before.
const INPUTS_GREEN_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x4  %1 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    16x4  %2 = f2fmp %1 (0.000000, 1.000000, 0.000000, 1.000000)
               @store_output (%2, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, pan_nir_lower_fs_inputs: before.
const INPUTS_FTCOORD_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_interpolated_input (%0, %1 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %3 = load_const (0x00000000)
    32x2  %4 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4  %5 = vec4 %2.x, %2.y, %4 (0x0, 0x3f800000).x, %4 (0x0, 0x3f800000).y
    16x4  %6 = f2fmp %5
               @store_output (%6, %3 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, pan_nir_lower_fs_inputs: after.
const INPUTS_FTCOORD_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x2  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
    32x2  %5 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4  %6 = vec4 %3.x, %3.y, %5 (0x0, 0x3f800000).x, %5 (0x0, 0x3f800000).y
    16x4  %7 = f2fmp %6
               @store_output (%7, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fsconv_alpha2, pan_nir_lower_fs_inputs: before.
const INPUTS_ALPHA2_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec3 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyz, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000)
    32x3  %2 = @load_interpolated_input (%0, %1 (0x0)) (base=16777217, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1)  // VARYING_SLOT_VAR1
    32x2  %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %4 = load_const (0x00000000)
    32x4  %5 = @load_interpolated_input (%3, %4 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %6 = load_const (0x00000000)
    32x4  %7 = vec4 %2.x, %5.w, %5.x, %2.z
    16x4  %8 = f2fmp %7
               @store_output (%8, %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fsconv_alpha2, pan_nir_lower_fs_inputs: after.
const INPUTS_ALPHA2_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000010 = 0.000000 = 16)
    32x3   %3 = @load_var_buf_pan (%2 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %5 = load_const (0x00000000 = 0.000000)
    32     %6 = load_const (0x00000000 = 0.000000)
    32x4   %7 = @load_var_buf_pan (%6 (0x0), %4) (src_type=float32, io location=32 slots=1)
    32     %8 = load_const (0x00000000)
    32x4   %9 = vec4 %3.x, %7.w, %7.x, %3.z
    16x4  %10 = f2fmp %9
                @store_output (%10, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
                // succs: b1
    block b1:
}
";
/// negmul_vs_varying, pan_nir_lower_fs_inputs: before.
const INPUTS_NEGMUL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_interpolated_input (%0, %1 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %3 = load_const (0x00000000)
    32    %4 = load_const (0x00000000 = 0.000000)
    32    %5 = load_const (0x3f800000 = 1.000000)
    32x4  %6 = vec4 %2.x, %2.y, %4 (0x0), %5 (0x3f800000)
    16x4  %7 = f2fmp %6
               @store_output (%7, %3 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// negmul_vs_varying, pan_nir_lower_fs_inputs: after.
const INPUTS_NEGMUL_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x2  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
    32    %5 = load_const (0x00000000 = 0.000000)
    32    %6 = load_const (0x3f800000 = 1.000000)
    32x4  %7 = vec4 %3.x, %3.y, %5 (0x0), %6 (0x3f800000)
    16x4  %8 = f2fmp %7
               @store_output (%8, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// case114_v, pan_nir_lower_fs_inputs: before.
const INPUTS_CASE114_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000)
    32x4  %2 = @load_interpolated_input (%0, %1 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %3 = load_const (0x00000000)
               @store_output (%2, %3 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
               // succs: b1
    block b1:
}
";
/// case114_v, pan_nir_lower_fs_inputs: after.
const INPUTS_CASE114_AFTER: &str = r"impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x4  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
               @store_output (%3, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
               // succs: b1
    block b1:
}
";

fn inputs(before: &'static str, after: &'static str) {
    let (progress, text) = run(before, |sh| pan_nir_lower_fs_inputs(sh, ARCH, Some(&LAYOUT)));
    assert!(progress);
    assert_eq!(text, impl_of(after));
}

/// No varying, no progress (fvgtest_green).
#[test]
fn fs_inputs_of_a_constant() {
    let (progress, text) = run(INPUTS_GREEN_BEFORE, |sh| pan_nir_lower_fs_inputs(sh, ARCH, Some(&LAYOUT)));
    assert!(!progress);
    assert_eq!(text, impl_of(INPUTS_GREEN_BEFORE));
}

/// One highp vec2 varying (fvgtest_ftcoord).
#[test]
fn fs_inputs_of_a_highp_varying() {
    inputs(INPUTS_FTCOORD_BEFORE, INPUTS_FTCOORD_AFTER);
}

/// A vec3 and a vec4 varying, the first at byte 16 (fsconv_alpha2).
#[test]
fn fs_inputs_of_varyings_of_two_widths() {
    inputs(INPUTS_ALPHA2_BEFORE, INPUTS_ALPHA2_AFTER);
}

/// One mediump vec2 varying (negmul_vs_varying).
#[test]
fn fs_inputs_of_a_mediump_varying() {
    inputs(INPUTS_NEGMUL_BEFORE, INPUTS_NEGMUL_AFTER);
}

/// A highp vec4 varying of a GLSL ES 3.00 shader (case114_v).
#[test]
fn fs_inputs_of_an_es3_varying() {
    inputs(INPUTS_CASE114_BEFORE, INPUTS_CASE114_AFTER);
}

/// The layout of fsload_qual1's vertex shader: its flat vec2 at byte 8,
/// after the smooth one (the offset of Mesa's `load_var_buf_flat_pan`).
const LAYOUT_QUAL1: [Option<VaryingSlot>; 2] = [generic(slot::VAR0, 0), generic(slot::VAR0 + 1, 8)];

// The flat cases are Mesa's dumps as printed, only the header dropped.
/// alu_flatlast, pan_nir_lower_fs_inputs: before.
const INPUTS_FLATLAST_BEFORE: &str = r"decl_var shader_in INTERP_MODE_FLAT none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32    %1 = load_const (0x00000000)
    32x4  %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32    %3 = deref_var &fragColor (shader_out mediump vec4)
    32    %4 = load_const (0x00000000)
    16x4  %5 = f2fmp %2
               @store_output (%5, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // fragColor
               // succs: b1
    block b1:
}
";
/// alu_flatlast, pan_nir_lower_fs_inputs: after.
const INPUTS_FLATLAST_AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x4  %3 = @load_var_buf_flat_pan (%2 (0x0)) (src_type=uint32, io location=32 slots=1)
    32    %4 = deref_var &fragColor (shader_out mediump vec4)
    32    %5 = load_const (0x00000000)
    16x4  %6 = f2fmp %3
               @store_output (%6, %5 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // fragColor
               // succs: b1
    block b1:
}
";
/// fsload_qual1, pan_nir_lower_fs_inputs: before.
const INPUTS_QUAL1_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_in INTERP_MODE_FLAT none mediump vec2 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xy, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 o (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32     %4 = deref_var &VARYING_SLOT_VAR1 (shader_in mediump vec2)
    32     %5 = load_const (0x00000000)
    32x2   %6 = @load_input (%5 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VARYING_SLOT_VAR1 slots=1)  // VARYING_SLOT_VAR1
    32     %7 = deref_var &o (shader_out mediump vec4)
    32     %8 = load_const (0x00000000)
    32     %9 = load_const (0x3f000000 = 0.500000)
    32    %10 = load_const (0x3f800000 = 1.000000)
    32x4  %11 = vec4 %3.x, %6.y, %9 (0x3f000000), %10 (0x3f800000)
    16x4  %12 = f2fmp %11
                @store_output (%12, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // o
                // succs: b1
    block b1:
}
";
/// fsload_qual1, pan_nir_lower_fs_inputs: after.
const INPUTS_QUAL1_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x2   %4 = @load_var_buf_pan (%3 (0x0), %1) (src_type=float32, io location=32 slots=1)
    32     %5 = deref_var &VARYING_SLOT_VAR1 (shader_in mediump vec2)
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = load_const (0x00000008 = 0.000000)
    32x2   %8 = @load_var_buf_flat_pan (%7 (0x8)) (src_type=uint32, io location=33 slots=1)
    32     %9 = deref_var &o (shader_out mediump vec4)
    32    %10 = load_const (0x00000000)
    32    %11 = load_const (0x3f000000 = 0.500000)
    32    %12 = load_const (0x3f800000 = 1.000000)
    32x4  %13 = vec4 %4.x, %8.y, %11 (0x3f000000), %12 (0x3f800000)
    16x4  %14 = f2fmp %13
                @store_output (%14, %10 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // o
                // succs: b1
    block b1:
}
";

/// A flat vec4 (alu_flatlast): `load_input` becomes `load_var_buf_flat_pan`
/// of type `uint32`, the type `pan_varying_collect_formats` gives a 32-bit
/// flat varying (the load says float32).
#[test]
fn fs_inputs_of_a_flat_varying() {
    inputs(INPUTS_FLATLAST_BEFORE, INPUTS_FLATLAST_AFTER);
}

/// A flat vec2 at byte 8 beside a smooth vec2 (fsload_qual1).
#[test]
fn fs_inputs_of_a_flat_and_a_smooth_varying() {
    let (progress, text) = run(INPUTS_QUAL1_BEFORE, |sh| pan_nir_lower_fs_inputs(sh, ARCH, Some(&LAYOUT_QUAL1)));
    assert!(progress);
    assert_eq!(text, impl_of(INPUTS_QUAL1_AFTER));
}

fn inputs_refusal(before: &'static str, layout: Option<&[Option<VaryingSlot>]>) -> &'static str {
    match refused(before, |sh| pan_nir_lower_fs_inputs(sh, ARCH, layout)) {
        PassError::Refused { pass: "pan_nir_lower_fs_inputs", shape } => shape,
        e => panic!("{:?}", e),
    }
}

/// One interpolated load of `location` at `component`, as Mesa writes it.
fn one_load(location: u8, component: u8) -> &'static str {
    std::format!(
        "impl main {{
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000)
    32x2  %2 = @load_interpolated_input (%0, %1 (0x0)) (base=0, component={}, dest_type=float32, io location={} slots=1)
               // succs: b1
    block b1:
}}
",
        component,
        location
    )
    .leak()
}

/// One flat load of `location` of `bits` and `dest_type`, with `sem` more
/// io semantics (" mediump"), as Mesa writes it.
fn one_flat_load(location: u8, bits: u8, dest_type: &str, sem: &str) -> &'static str {
    std::format!(
        "impl main {{
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    {bits:<6}%1 = @load_input (%0 (0x0)) (base=0, range=1, component=0, dest_type={dest_type}, io location={location} slots=1{sem})
               // succs: b1
    block b1:
}}
"
    )
    .leak()
}

/// Each shape the port refuses, by name; the shader stays as it was.
#[test]
fn fs_inputs_refusals() {
    assert_eq!(
        inputs_refusal(one_flat_load(slot::VAR0, 16, "float16", ""), Some(&LAYOUT)),
        "a flat input that is not of 32 bits"
    );
    assert_eq!(
        inputs_refusal(one_flat_load(slot::VAR0, 32, "float32", " mediump"), Some(&LAYOUT)),
        "a flat input of medium precision or marked no_varying"
    );
    let var0 = one_load(slot::VAR0, 0);
    assert_eq!(
        inputs_refusal(one_load(0, 0), Some(&LAYOUT)),
        "a built-in input (gl_FragCoord, gl_PointCoord, gl_FrontFacing)"
    );
    assert_eq!(inputs_refusal(one_load(slot::VAR0, 1), Some(&LAYOUT)), "a varying load at a component other than x");
    assert_eq!(inputs_refusal(var0, None), "LD_VAR (no varying layout)");
    assert_eq!(inputs_refusal(var0, Some(&LAYOUT[1..])), "a varying the vertex shader's layout does not have");
    assert_eq!(inputs_refusal(var0, Some(&[None])), "a varying the vertex shader's layout does not have");
    assert_eq!(inputs_refusal(var0, Some(&[generic(slot::VAR0, -1)])), "a varying layout without offsets");
    assert_eq!(inputs_refusal(var0, Some(&[generic(slot::VAR0, 256)])), "LD_VAR (an offset past LD_VAR_BUF's range)");
}

/// The vertex layout a Mesa dump after `pan_nir_lower_fs_inputs` shows:
/// each `load_var_buf_pan` / `load_var_buf_flat_pan` gives its location's
/// byte offset (its constant source). The layout is the driver's input to
/// the pass (the vertex shader's `pan_build_varying_layout_compact`), and
/// the dump is the only print of it.
fn layout_of(after: &str) -> std::vec::Vec<Option<VaryingSlot>> {
    let mut layout = std::vec::Vec::new();
    for l in after.lines().filter(|l| l.contains("@load_var_buf")) {
        let offset = l.split("(0x").nth(1).and_then(|r| r.split(')').next()).unwrap();
        let location = l.split("io location=").nth(1).and_then(|r| r.split(' ').next()).unwrap();
        let (offset, location) = (i32::from_str_radix(offset, 16).unwrap(), location.parse().unwrap());
        if !layout.iter().flatten().any(|s: &VaryingSlot| s.location == location) {
            layout.push(generic(location, offset));
        }
    }
    layout
}

/// The exploration over the pairs Mesa lowers flat varyings in:
/// `SNIR_FS_INPUTS_TEXTS=<dir>` names, per pair, `<pair>.before` (the last
/// dump before the name `pan_nir_lower_fs_inputs` in the pair's
/// NIR_DEBUG=print_fs stream, drawn as tools/mali/nir_refs.py's `draw`) and
/// `<pair>.after` (the dump after the name; none when the pass made no
/// progress). Each `before` goes through the pass with the layout of its
/// `after` ([`layout_of`]) and must print as `after`: equal or refused,
/// never differ. Not a gate: the dumps are not in the tree, so without
/// the variable it does nothing.
#[test]
fn explore_the_fs_inputs_of_the_drawn_pairs() {
    let Some(texts) = std::env::var_os("SNIR_FS_INPUTS_TEXTS") else { return };
    let texts = std::path::PathBuf::from(texts);
    let mut names: std::vec::Vec<String> = std::fs::read_dir(&texts)
        .expect("the texts")
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".before").map(String::from))
        .collect();
    names.sort();
    let (mut equal, mut refused, mut differ) = (0, std::vec::Vec::new(), std::vec::Vec::new());
    for name in &names {
        let before: &'static str = std::fs::read_to_string(texts.join(std::format!("{name}.before"))).unwrap().leak();
        let after = std::fs::read_to_string(texts.join(std::format!("{name}.after"))).ok();
        let layout = layout_of(after.as_deref().unwrap_or(""));
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = match parse::try_shader(&arena, Stage::Fragment, before) {
            Ok(sh) => sh,
            Err(form) => {
                refused.push(std::format!("{name}: the test reader: {form}"));
                continue;
            }
        };
        match pan_nir_lower_fs_inputs(&mut sh, ARCH, Some(&layout)).map(|p| (p, printed(&mut sh))) {
            Err(e) => refused.push(std::format!("{name}: {e:?}")),
            Ok((progress, text)) => {
                let want = impl_of(after.as_deref().unwrap_or(before));
                if progress == after.is_some() && text == want {
                    equal += 1;
                } else {
                    differ.push(std::format!("{name}: progress {progress}\n{text}\nMesa:\n{want}"));
                }
            }
        }
    }
    std::println!("{} pairs: {equal} equal, {} refused, {} differ", names.len(), refused.len(), differ.len());
    for r in &refused {
        std::println!("refused {r}");
    }
    assert!(differ.is_empty(), "the pass differs from Mesa:\n{}", differ.join("\n"));
}

// ---- pan_nir_lower_fs_outputs (bifrost_nir.c:940, skip_atest false) ----

/// fvgtest_green, pan_nir_lower_fs_outputs: before.
const OUTPUTS_GREEN_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32x4  %1 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    16x4  %2 = f2fmp %1 (0.000000, 1.000000, 0.000000, 1.000000)
               @store_output (%2, %0 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fvgtest_green, pan_nir_lower_fs_outputs: after.
const OUTPUTS_GREEN_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = load_const (0x00000000 = 0.000000)
    32x4   %3 = load_const (0x00000000, 0x3f800000, 0x00000000, 0x3f800000) = (0.000000, 1.000000, 0.000000, 1.000000)
    16x4   %4 = f2fmp %3 (0.000000, 1.000000, 0.000000, 1.000000)
    32     %5 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%5, %4) (wrmask=xyzw, access=none)
    32     %6 = @load_cumulative_coverage_pan
    32     %7 = deref_var &data_tmp (function_temp f16vec4)
    16x4   %8 = @load_deref (%7) (access=none)
    16     %9 = mov %8.w
    32    %10 = @atest_pan (%6, %9)
    32    %11 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %12 = @load_deref (%11) (access=none)
    64    %13 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%10, %13, %12) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, pan_nir_lower_fs_outputs: before.
const OUTPUTS_FTCOORD_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x2  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
    32x2  %5 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4  %6 = vec4 %3.x, %3.y, %5 (0x0, 0x3f800000).x, %5 (0x0, 0x3f800000).y
    16x4  %7 = f2fmp %6
               @store_output (%7, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// fvgtest_ftcoord, pan_nir_lower_fs_outputs: after.
const OUTPUTS_FTCOORD_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x2   %5 = @load_var_buf_pan (%4 (0x0), %2) (src_type=float32, io location=32 slots=1)
    32     %6 = load_const (0x00000000 = 0.000000)
    32x2   %7 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4   %8 = vec4 %5.x, %5.y, %7 (0x0, 0x3f800000).x, %7 (0x0, 0x3f800000).y
    16x4   %9 = f2fmp %8
    32    %10 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
    32    %11 = @load_cumulative_coverage_pan
    32    %12 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %13 = @load_deref (%12) (access=none)
    16    %14 = mov %13.w
    32    %15 = @atest_pan (%11, %14)
    32    %16 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %17 = @load_deref (%16) (access=none)
    64    %18 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%15, %18, %17) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, pan_nir_lower_fs_outputs: before.
const OUTPUTS_ALPHA2_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec3 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyz, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = load_const (0x00000010 = 0.000000 = 16)
    32x3   %3 = @load_var_buf_pan (%2 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %5 = load_const (0x00000000 = 0.000000)
    32     %6 = load_const (0x00000000 = 0.000000)
    32x4   %7 = @load_var_buf_pan (%6 (0x0), %4) (src_type=float32, io location=32 slots=1)
    32     %8 = load_const (0x00000000)
    32x4   %9 = vec4 %3.x, %7.w, %7.x, %3.z
    16x4  %10 = f2fmp %9
                @store_output (%10, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
                // succs: b1
    block b1:
}
";
/// fsconv_alpha2, pan_nir_lower_fs_outputs: after.
const OUTPUTS_ALPHA2_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000010 = 0.000000 = 16)
    32x3   %5 = @load_var_buf_pan (%4 (0x10), %2) (src_type=float32, io location=33 slots=1)
    32x2   %6 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = load_const (0x00000000 = 0.000000)
    32x4   %9 = @load_var_buf_pan (%8 (0x0), %6) (src_type=float32, io location=32 slots=1)
    32    %10 = load_const (0x00000000 = 0.000000)
    32x4  %11 = vec4 %5.x, %9.w, %9.x, %5.z
    16x4  %12 = f2fmp %11
    32    %13 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
    32    %14 = @load_cumulative_coverage_pan
    32    %15 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %16 = @load_deref (%15) (access=none)
    16    %17 = mov %16.w
    32    %18 = @atest_pan (%14, %17)
    32    %19 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %20 = @load_deref (%19) (access=none)
    64    %21 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%18, %21, %20) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// negmul_vs_varying, pan_nir_lower_fs_outputs: before.
const OUTPUTS_NEGMUL_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x2  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
    32    %5 = load_const (0x00000000 = 0.000000)
    32    %6 = load_const (0x3f800000 = 1.000000)
    32x4  %7 = vec4 %3.x, %3.y, %5 (0x0), %6 (0x3f800000)
    16x4  %8 = f2fmp %7
               @store_output (%8, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
               // succs: b1
    block b1:
}
";
/// negmul_vs_varying, pan_nir_lower_fs_outputs: after.
const OUTPUTS_NEGMUL_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x2   %5 = @load_var_buf_pan (%4 (0x0), %2) (src_type=float32, io location=32 slots=1)
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = load_const (0x00000000 = 0.000000)
    32     %8 = load_const (0x3f800000 = 1.000000)
    32x4   %9 = vec4 %5.x, %5.y, %7 (0x0), %8 (0x3f800000)
    16x4  %10 = f2fmp %9
    32    %11 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%11, %10) (wrmask=xyzw, access=none)
    32    %12 = @load_cumulative_coverage_pan
    32    %13 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %14 = @load_deref (%13) (access=none)
    16    %15 = mov %14.w
    32    %16 = @atest_pan (%12, %15)
    32    %17 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %18 = @load_deref (%17) (access=none)
    64    %19 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%16, %19, %18) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
/// case114_v, pan_nir_lower_fs_outputs: before.
const OUTPUTS_CASE114_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32    %1 = load_const (0x00000000 = 0.000000)
    32    %2 = load_const (0x00000000 = 0.000000)
    32x4  %3 = @load_var_buf_pan (%2 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32    %4 = load_const (0x00000000)
               @store_output (%3, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
               // succs: b1
    block b1:
}
";
/// case114_v, pan_nir_lower_fs_outputs: after.
const OUTPUTS_CASE114_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none vec4 data_tmp
    block b0:   // preds:
    32x4   %0 = load_const (0x00000000, 0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32x2   %2 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %3 = load_const (0x00000000 = 0.000000)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x4   %5 = @load_var_buf_pan (%4 (0x0), %2) (src_type=float32, io location=32 slots=1)
    32     %6 = load_const (0x00000000 = 0.000000)
    32     %7 = deref_var &data_tmp (function_temp vec4)
                @store_deref (%7, %5) (wrmask=xyzw, access=none)
    32     %8 = @load_cumulative_coverage_pan
    32     %9 = deref_var &data_tmp (function_temp vec4)
    32x4  %10 = @load_deref (%9) (access=none)
    32    %11 = mov %10.w
    32    %12 = @atest_pan (%8, %11)
    32    %13 = deref_var &data_tmp (function_temp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    64    %15 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%12, %15, %14) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float32)
                // succs: b1
    block b1:
}
";

fn outputs(before: &'static str, after: &'static str) {
    let (progress, text) = run(before, |sh| pan_nir_lower_fs_outputs(sh, false));
    assert!(progress);
    assert_eq!(text, impl_of(after));
}

/// A mediump constant colour: an f16vec4 local (fvgtest_green).
#[test]
fn fs_outputs_of_a_constant() {
    outputs(OUTPUTS_GREEN_BEFORE, OUTPUTS_GREEN_AFTER);
}

/// The colour of a highp varying (fvgtest_ftcoord).
#[test]
fn fs_outputs_of_a_highp_varying() {
    outputs(OUTPUTS_FTCOORD_BEFORE, OUTPUTS_FTCOORD_AFTER);
}

/// Of two varyings of different widths (fsconv_alpha2).
#[test]
fn fs_outputs_of_varyings_of_two_widths() {
    outputs(OUTPUTS_ALPHA2_BEFORE, OUTPUTS_ALPHA2_AFTER);
}

/// Of a mediump varying (negmul_vs_varying).
#[test]
fn fs_outputs_of_a_mediump_varying() {
    outputs(OUTPUTS_NEGMUL_BEFORE, OUTPUTS_NEGMUL_AFTER);
}

/// A highp output of a GLSL ES 3.00 shader: a 32-bit vec4 local and a
/// 32-bit alpha (case114_v).
#[test]
fn fs_outputs_of_a_highp_output() {
    outputs(OUTPUTS_CASE114_BEFORE, OUTPUTS_CASE114_AFTER);
}

/// One store of a constant (a vec4 unless `comps` is 3) to `location`
/// with `src_type`, as Mesa writes it.
fn one_store(location: &str, src_type: &str, comps: u8) -> &'static str {
    let (size, values) = match comps {
        3 => ("32x3", "(0x00000000, 0x00000000, 0x00000000)"),
        _ => ("32x4", "(0x00000000, 0x00000000, 0x00000000, 0x3f800000)"),
    };
    std::format!(
        "impl main {{
    block b0:  // preds:
    {}  %0 = load_const {}
    32    %1 = load_const (0x00000000)
               @store_output (%0, %1 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type={}, io location={} slots=1, xfb())
               // succs: b1
    block b1:
}}
",
        size, values, src_type, location
    )
    .leak()
}

fn outputs_refusal(before: &'static str, skip_atest: bool) -> &'static str {
    match refused(before, |sh| pan_nir_lower_fs_outputs(sh, skip_atest)) {
        PassError::Refused { pass: "pan_nir_lower_fs_outputs", shape } => shape,
        e => panic!("{:?}", e),
    }
}

/// Each shape the port refuses, by name; the shader stays as it was.
#[test]
fn fs_outputs_refusals() {
    let ok = one_store("FRAG_RESULT_DATA0", "float32", 4);
    assert_eq!(outputs_refusal(ok, true), "skip_atest (a blit shader)");
    assert_eq!(
        outputs_refusal(one_store("FRAG_RESULT_DEPTH", "float32", 4), false),
        "a depth output that is not a 32-bit float"
    );
    assert_eq!(outputs_refusal(one_store("FRAG_RESULT_STENCIL", "int32", 4), false), "a stencil or sample mask output");
    assert_eq!(
        outputs_refusal(one_store("FRAG_RESULT_COLOR", "float32", 4), false),
        "FRAG_RESULT_COLOR (nir_lower_fragcolor has not run)"
    );
    assert_eq!(
        outputs_refusal(one_store("FRAG_RESULT_DATA0", "int8", 4), false),
        "a colour output that is not a 16- or 32-bit float or integer"
    );
    const NOTHING: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
               // succs: b1
    block b1:
}
";
    assert_eq!(outputs_refusal(NOTHING, false), "a fragment shader without a colour or depth store");
}

/// gl_FragData[1] alone and an integer colour are lowered
/// (pan_nir_lower_fs_outputs.c:90-203): render target 1's descriptor and
/// location, the colour's type, an alpha of 1.0 when colour 0 is not a
/// float or not written. Mesa's prints of
/// deqp_audit_o_fragdata_valid_dynamic_index and intuni_intrt hold the
/// pass end to end.
#[test]
fn fs_outputs_of_another_target_and_an_integer_colour() {
    for (location, ty, rt) in [("FRAG_RESULT_DATA1", "float32", 1), ("FRAG_RESULT_DATA0", "int32", 0)] {
        let mut buf = std::vec![0u8; 1 << 18];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Fragment, one_store(location, ty, 4));
        assert_eq!(pan_nir_lower_fs_outputs(&mut sh, false), Ok(true));
        let text = printed(&mut sh);
        assert!(!text.contains("@store_output"), "{text}");
        assert!(text.contains(&std::format!("@load_blend_descriptor_pan (base={rt})")), "{text}");
        assert!(text.contains(&std::format!("io location={location} slots=1, src_type={ty})")), "{text}");
        /* no alpha default: colour 0 is not a float, or not written */
        assert!(!text.contains("wrmask=w"), "{text}");
        assert!(text.contains("load_const (0x3f800000 = 1.000000"), "{text}");
    }
}

/// A shader without `store_output` that has the Panfrost output
/// intrinsics already (a blend shader), and a blit shader without one,
/// are left as they are (pan_nir_lower_fs_outputs.c:96-101). The blend
/// shader is the end of tools/mali/testdata/blend_stream_c_ic.txt
/// (`pan_shc --blend`), cut to its output (and printed at its size).
#[test]
fn fs_outputs_leave_a_blend_shader_and_an_empty_blit() {
    const BLEND: &str = r"impl main {
    block b0:  // preds:
    16x4  %0 = @load_blend_input_pan (io location=FRAG_RESULT_DATA0 slots=1, dest_type=float16)
    32    %1 = @load_cumulative_coverage_pan
    64    %2 = load_const (0x000ed00000000019 = 0.000000 = 4169348092526617)
               @blend_pan (%1, %2 (0xed00000000019), %0) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
               @blend_return_pan
               // succs: b1
    block b1:
}
";
    let (progress, after) = run(BLEND, |sh| pan_nir_lower_fs_outputs(sh, false));
    assert!(!progress);
    assert_eq!(after, impl_of(BLEND));
    const EMPTY: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000 = 0.000000)
               // succs: b1
    block b1:
}
";
    let (progress, after) = run(EMPTY, |sh| pan_nir_lower_fs_outputs(sh, true));
    assert!(!progress);
    assert_eq!(after, impl_of(EMPTY));
}

// ---- a discard: each pass goes past the demote_if ----
//
// Mesa 26.2.1's dumps (NIR_DEBUG=print_fs on the drm-shim, uncut) of
//   varying vec2 v; void main() { if (v.y < v.x) discard;
//                                 gl_FragColor = vec4(v, 0.0, 1.0); }
// (precision highp). The four passes take only their own intrinsics
// (nir_lower_fragcolor.c:56-57, pan_nir_remove_fragcolor_stores.c:12-13,
// pan_nir_lower_fs_inputs.c:24-26, pan_nir_lower_fs_outputs.c:29-30) and
// leave the demote_if where it was.

/// demote, nir_lower_fragcolor: before.
const FRAGCOLOR_DEMOTE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x2  %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32    %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2  %2 = @load_deref (%1) (access=none)
    1     %3 = flt %2.y, %2.x // preserve:inf
               @demote_if (%3)
    32x4  %4 = vec4 %2.x, %2.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32    %5 = deref_var &gl_FragColor (shader_out mediump vec4)
               @store_deref (%5, %4) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
/// demote, nir_lower_fragcolor: after.
const FRAGCOLOR_DEMOTE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %2 = @load_deref (%1) (access=none)
    1      %3 = flt %2.y, %2.x // preserve:inf
                @demote_if (%3)
    32x4   %4 = vec4 %2.x, %2.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %5 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%5, %4) (wrmask=xyzw, access=none)
    32     %6 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%6, %4) (wrmask=xyzw, access=none)
    32     %7 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%7, %4) (wrmask=xyzw, access=none)
    32     %8 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%8, %4) (wrmask=xyzw, access=none)
    32     %9 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%9, %4) (wrmask=xyzw, access=none)
    32    %10 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%10, %4) (wrmask=xyzw, access=none)
    32    %11 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%11, %4) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%12, %4) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
/// demote, panfrost_nir_remove_fragcolor_stores: before.
const REMOVE_DEMOTE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    1      %5 = flt %4.y, %4.x // preserve:inf
                @demote_if (%5)
    32x4   %6 = vec4 %4.x, %4.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %7 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %8 = load_const (0x00000000)
                @store_output (%6, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %9 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %10 = load_const (0x00000000)
                @store_output (%6, %10 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA1 slots=1, xfb())  // gl_FragData[1]
    32    %11 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %12 = load_const (0x00000000)
                @store_output (%6, %12 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA2 slots=1, xfb())  // gl_FragData[2]
    32    %13 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %14 = load_const (0x00000000)
                @store_output (%6, %14 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA3 slots=1, xfb())  // gl_FragData[3]
    32    %15 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %16 = load_const (0x00000000)
                @store_output (%6, %16 (0x0)) (base=4, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA4 slots=1, xfb())  // gl_FragData[4]
    32    %17 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %18 = load_const (0x00000000)
                @store_output (%6, %18 (0x0)) (base=5, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA5 slots=1, xfb())  // gl_FragData[5]
    32    %19 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %20 = load_const (0x00000000)
                @store_output (%6, %20 (0x0)) (base=6, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA6 slots=1, xfb())  // gl_FragData[6]
    32    %21 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %22 = load_const (0x00000000)
                @store_output (%6, %22 (0x0)) (base=7, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA7 slots=1, xfb())  // gl_FragData[7]
                // succs: b1
    block b1:
}
";
/// demote, panfrost_nir_remove_fragcolor_stores: after.
const REMOVE_DEMOTE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    1      %5 = flt %4.y, %4.x // preserve:inf
                @demote_if (%5)
    32x4   %6 = vec4 %4.x, %4.y, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
    32     %7 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %8 = load_const (0x00000000)
                @store_output (%6, %8 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32     %9 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %10 = load_const (0x00000000 = 0.000000)
    32    %11 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %12 = load_const (0x00000000 = 0.000000)
    32    %13 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %14 = load_const (0x00000000 = 0.000000)
    32    %15 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %16 = load_const (0x00000000 = 0.000000)
    32    %17 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %18 = load_const (0x00000000 = 0.000000)
    32    %19 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %20 = load_const (0x00000000 = 0.000000)
    32    %21 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %22 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// demote, pan_nir_lower_fs_inputs: before.
const INPUTS_DEMOTE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    1      %4 = flt %3.y, %3.x // preserve:inf
                @demote_if (%4)
    32     %5 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %6 = load_const (0x00000000)
    32x2   %7 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4   %8 = vec4 %3.x, %3.y, %7 (0x0, 0x3f800000).x, %7 (0x0, 0x3f800000).y
    16x4   %9 = f2fmp %8
                @store_output (%9, %6 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %10 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %11 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %12 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %13 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %14 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %15 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %16 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %17 = load_const (0x00000000 = 0.000000)
    32    %18 = load_const (0x00000000 = 0.000000)
    32    %19 = load_const (0x00000000 = 0.000000)
    32    %20 = load_const (0x00000000 = 0.000000)
    32    %21 = load_const (0x00000000 = 0.000000)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// demote, pan_nir_lower_fs_inputs: after.
const INPUTS_DEMOTE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x2   %4 = @load_var_buf_pan (%3 (0x0), %1) (src_type=float32, io location=32 slots=1)
    1      %5 = flt %4.y, %4.x // preserve:inf
                @demote_if (%5)
    32     %6 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %7 = load_const (0x00000000)
    32x2   %8 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4   %9 = vec4 %4.x, %4.y, %8 (0x0, 0x3f800000).x, %8 (0x0, 0x3f800000).y
    16x4  %10 = f2fmp %9
                @store_output (%10, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %11 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %12 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %13 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %14 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %15 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %16 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %17 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %18 = load_const (0x00000000 = 0.000000)
    32    %19 = load_const (0x00000000 = 0.000000)
    32    %20 = load_const (0x00000000 = 0.000000)
    32    %21 = load_const (0x00000000 = 0.000000)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = load_const (0x00000000 = 0.000000)
    32    %24 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// demote, pan_nir_lower_fs_outputs: before.
const OUTPUTS_DEMOTE_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x2   %4 = @load_var_buf_pan (%3 (0x0), %1) (src_type=float32, io location=32 slots=1)
    1      %5 = flt %4.y, %4.x // preserve:inf
                @demote_if (%5)
    32     %6 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %7 = load_const (0x00000000)
    32x2   %8 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4   %9 = vec4 %4.x, %4.y, %8 (0x0, 0x3f800000).x, %8 (0x0, 0x3f800000).y
    16x4  %10 = f2fmp %9
                @store_output (%10, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %11 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %12 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %13 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %14 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %15 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %16 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %17 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %18 = load_const (0x00000000 = 0.000000)
    32    %19 = load_const (0x00000000 = 0.000000)
    32    %20 = load_const (0x00000000 = 0.000000)
    32    %21 = load_const (0x00000000 = 0.000000)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = load_const (0x00000000 = 0.000000)
    32    %24 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
/// demote, pan_nir_lower_fs_outputs: after.
const OUTPUTS_DEMOTE_AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none f16vec4 data_tmp
    block b0:   // preds:
    16x4   %0 = load_const (0x0000, 0x0000, 0x0000, 0x3c00) = (0.000000, 0.000000, 0.000000, 1.000000)
    32     %1 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%1, %0 (0.000000, 0.000000, 0.000000, 1.000000)) (wrmask=w, access=none)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x2   %6 = @load_var_buf_pan (%5 (0x0), %3) (src_type=float32, io location=32 slots=1)
    1      %7 = flt %6.y, %6.x // preserve:inf
                @demote_if (%7)
    32     %8 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %9 = load_const (0x00000000 = 0.000000)
    32x2  %10 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32x4  %11 = vec4 %6.x, %6.y, %10 (0x0, 0x3f800000).x, %10 (0x0, 0x3f800000).y
    16x4  %12 = f2fmp %11
    32    %13 = deref_var &data_tmp (function_temp f16vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
    32    %14 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %15 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %16 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %17 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %18 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %19 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %20 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %21 = load_const (0x00000000 = 0.000000)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = load_const (0x00000000 = 0.000000)
    32    %24 = load_const (0x00000000 = 0.000000)
    32    %25 = load_const (0x00000000 = 0.000000)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = load_const (0x00000000 = 0.000000)
    32    %28 = @load_cumulative_coverage_pan
    32    %29 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %30 = @load_deref (%29) (access=none)
    16    %31 = mov %30.w
    32    %32 = @atest_pan (%28, %31)
    32    %33 = deref_var &data_tmp (function_temp f16vec4)
    16x4  %34 = @load_deref (%33) (access=none)
    64    %35 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%32, %35, %34) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";

#[test]
fn fragcolor_goes_past_a_demote_if() {
    fragcolor(FRAGCOLOR_DEMOTE_BEFORE, FRAGCOLOR_DEMOTE_AFTER);
}

#[test]
fn remove_stores_go_past_a_demote_if() {
    remove(REMOVE_DEMOTE_BEFORE, REMOVE_DEMOTE_AFTER);
}

#[test]
fn fs_inputs_go_past_a_demote_if() {
    inputs(INPUTS_DEMOTE_BEFORE, INPUTS_DEMOTE_AFTER);
}

#[test]
fn fs_outputs_go_past_a_demote_if() {
    outputs(OUTPUTS_DEMOTE_BEFORE, OUTPUTS_DEMOTE_AFTER);
}
