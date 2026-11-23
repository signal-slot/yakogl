// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex IO passes against Mesa's NIR before and after each pass.
//!
//! Each case is a NIR Mesa 26.2.1 printed for a committed reference pair
//! (tools/mali/testdata/<pair>.vert and .frag), drawn on the drm-shim with
//! NIR_DEBUG=print_vs (tools/mali/drm_shim_ref.sh run ... --uniform-values):
//! the dump before the pass is read by [`parse`], the pass runs, and the
//! printer must give the dump after the pass byte for byte. Where a case
//! is cut down (instructions of a pass outside this step, or an intrinsic
//! the generated table does not have), the test says which lines went; the
//! rest is renumbered and spaced as `nir_print_shader` does.

extern crate std;
use std::string::String;
use std::vec;

use super::io_vs::*;
use super::parse;
use super::print;
use super::*;
use crate::shaderc::online::arena::Arena;

/// The printed impl of `sh`, numbered as `nir_print_shader` numbers it.
fn printed(sh: &mut Shader) -> String {
    sh.index_ssa_defs();
    let mut out = String::new();
    print::function_impl(sh, "main", &mut out).unwrap();
    out
}

/// The `impl main { ... }` part of a dump, as the printer writes it.
fn impl_of(dump: &str) -> String {
    let at = dump.find("impl main {").unwrap();
    let mut s = String::from("\n");
    s.push_str(&dump[at..]);
    s.push('\n');
    s
}

/// Run `pass` on the shader `before` shows and compare with `after`.
fn check(before: &'static str, after: &'static str, pass: &mut dyn FnMut(&mut Shader) -> Result<bool, IoVsError>) {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, before);
    assert_eq!(printed(&mut sh), impl_of(before), "the case does not read back");
    assert!(pass(&mut sh).unwrap(), "no progress");
    let got = printed(&mut sh);
    let want = impl_of(after);
    if got != want {
        for (k, (g, w)) in got.lines().zip(want.lines()).enumerate() {
            if g != w {
                panic!("line {}:\n got: {}\nwant: {}\n\n{}", k, g, w, got);
            }
        }
        panic!("lengths differ:\n{}", got);
    }
}

/// The parser and the printer agree on a dump with an `if`, a function
/// temporary and every intrinsic form of the vertex passes: the
/// uniload_vs_mat4col pair after pan_nir_lower_vs_outputs, without the
/// three dead lines pan_nir_lower_noperspective_vs left (`mov`, `frcp`,
/// `@load_noperspective_varyings_pan`, not in the generated table).
#[test]
fn a_dump_reads_back_as_printed() {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, MAT4COL_VS_OUTPUTS);
    assert_eq!(printed(&mut sh), impl_of(MAT4COL_VS_OUTPUTS));
}

/// nir_lower_viewport_transform on a position from a mat4 uniform, no
/// varying (uniload_vs_mat4col).
#[test]
fn viewport_transform_mat4_uniform() {
    check(MAT4COL_MOVE, MAT4COL_VIEWPORT, &mut lower_viewport_transform);
}

/// nir_lower_viewport_transform with gl_PointSize and a varying
/// (psiz_copy_attr).
#[test]
fn viewport_transform_with_point_size() {
    check(PSIZ_RESIZE, PSIZ_VIEWPORT, &mut lower_viewport_transform);
}

/// nir_lower_viewport_transform with a vec2 uniform and two vec2 varyings
/// (fvg_fill_color).
#[test]
fn viewport_transform_vec2_uniform_two_varyings() {
    check(FVG_MOVE, FVG_VIEWPORT, &mut lower_viewport_transform);
}

/// nir_lower_viewport_transform with three varyings (sel_v_sum_times).
#[test]
fn viewport_transform_three_varyings() {
    check(SUM3_RESIZE, SUM3_VIEWPORT, &mut lower_viewport_transform);
}

/// nir_lower_point_size(1.0, 0.0) (bifrost_nir.c:943): an fmax on the
/// 16-bit point size (psiz_copy_attr).
#[test]
fn point_size_clamps_the_store() {
    check(PSIZ_VIEWPORT, PSIZ_POINT_SIZE, &mut |sh| lower_point_size(sh, 1.0, 0.0));
}

/// Without gl_PointSize nir_lower_point_size makes no progress, as in the
/// drm-shim stream of uniload_vs_mat4col (no dump after the pass).
#[test]
fn point_size_without_a_point_size_is_no_progress() {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, MAT4COL_VIEWPORT);
    assert!(!lower_point_size(&mut sh, 1.0, 0.0).unwrap());
    assert_eq!(printed(&mut sh), impl_of(MAT4COL_VIEWPORT));
}

/// A position that is not a vec4 is refused by name.
#[test]
fn viewport_transform_refuses_a_short_position() {
    const BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32x3   %0 = load_const (0x00000000, 0x00000000, 0x00000000)
    32     %1 = load_const (0x00000000)
               @store_output (%0, %1 (0x0)) (base=0, range=1, wrmask=xyz, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
               // succs: b1
    block b1:
}
";
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, BEFORE);
    assert_eq!(lower_viewport_transform(&mut sh), Err(IoVsError::Refused("a position of other than four components")));
}

const MAT4COL_VS_OUTPUTS: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_position (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000020 = 32)
    32x4   %5 = @load_ubo (%3 (0x0), %4 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = fmul %5.x, %2.x
    32     %7 = fmul %5.y, %2.x
    32     %8 = fmul %5.z, %2.x
    32     %9 = fmul %5.w, %2.x
    32x4  %10 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %11 = fadd %6, %10.x
    32    %12 = fadd %7, %10.x
    32    %13 = fadd %8, %10.x
    32    %14 = fadd %9, %10.x
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = load_const (0x00000000 = 0.000000)
    32x4  %17 = vec4 %11, %12, %13, %14
    32x3  %18 = @load_viewport_scale
    32x3  %19 = @load_viewport_offset
    32    %20 = mov %17.w
    32    %21 = frcp %20
    32    %22 = load_const (0x47000000 = 32768.000000)
    32    %23 = load_const (0xc7000000 = -32768.000000)
    32    %24 = fmax %21, %23 (-32768.000000)
    32    %25 = fmin %24, %22 (32768.000000)
    32x3  %26 = mov %17.xyz
    32x3  %27 = fmul %26, %25.xxx
    32x3  %28 = fmul %27, %18
    32x3  %29 = fadd %28, %19
    32    %30 = mov %29.z
    32    %31 = mov %29.y
    32    %32 = mov %29.x
    32x4  %33 = vec4 %32, %31, %30, %25
    32    %34 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%34, %33) (wrmask=xyzw, access=none)
    32    %35 = @load_shader_output_pan
    32    %36 = load_const (0x00000001)
    32    %37 = iand %35, %36 (0x1)
    32    %38 = load_const (0x00000000)
    1     %39 = ine %37, %38 (0x0)
                // succs: b1 b2
    if %39 {
        block b1:   // preds: b0
        32    %40 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %41 = @load_deref (%40) (access=none)
        32    %42 = @load_idvs_output_buf_index_pan
        32    %43 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %44 = @lea_buf_pan (%43 (0x3d000000), %42)
        64    %45 = pack_64_2x32 %44
        64    %46 = load_const (0x0000000000000000)
        64    %47 = iadd %45, %46 (0x0)
                    @store_global (%41, %47) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
const MAT4COL_MOVE: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_position (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000020 = 32)
    32x4   %5 = @load_ubo (%3 (0x0), %4 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = fmul %5.x, %2.x
    32     %7 = fmul %5.y, %2.x
    32     %8 = fmul %5.z, %2.x
    32     %9 = fmul %5.w, %2.x
    32x4  %10 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %11 = fadd %6, %10.x
    32    %12 = fadd %7, %10.x
    32    %13 = fadd %8, %10.x
    32    %14 = fadd %9, %10.x
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = load_const (0x00000000)
    32x4  %17 = vec4 %11, %12, %13, %14
                @store_output (%17, %16 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
                // succs: b1
    block b1:
}
";
const MAT4COL_VIEWPORT: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_position (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %3 = load_const (0x00000000)
    32     %4 = load_const (0x00000020 = 32)
    32x4   %5 = @load_ubo (%3 (0x0), %4 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = fmul %5.x, %2.x
    32     %7 = fmul %5.y, %2.x
    32     %8 = fmul %5.z, %2.x
    32     %9 = fmul %5.w, %2.x
    32x4  %10 = @load_ubo (%3 (0x0), %3 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %11 = fadd %6, %10.x
    32    %12 = fadd %7, %10.x
    32    %13 = fadd %8, %10.x
    32    %14 = fadd %9, %10.x
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
    32    %16 = load_const (0x00000000)
    32x4  %17 = vec4 %11, %12, %13, %14
    32x3  %18 = @load_viewport_scale
    32x3  %19 = @load_viewport_offset
    32    %20 = mov %17.w
    32    %21 = frcp %20
    32    %22 = load_const (0x47000000 = 32768.000000)
    32    %23 = load_const (0xc7000000 = -32768.000000)
    32    %24 = fmax %21, %23 (-32768.000000)
    32    %25 = fmin %24, %22 (32768.000000)
    32x3  %26 = mov %17.xyz
    32x3  %27 = fmul %26, %25.xxx
    32x3  %28 = fmul %27, %18
    32x3  %29 = fadd %28, %19
    32    %30 = mov %29.z
    32    %31 = mov %29.y
    32    %32 = mov %29.x
    32x4  %33 = vec4 %32, %31, %30, %25
                @store_output (%33, %16 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
                // succs: b1
    block b1:
}
";
const PSIZ_RESIZE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &p (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %3 = deref_var &d (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %6 = load_const (0x3f800000 = 1.000000)
    32     %7 = fadd %5.y, %6 (1.000000)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = load_const (0x00000000)
                @store_output (%2, %9 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %10 = deref_var &gl_PointSize (shader_out mediump float)
    32    %11 = load_const (0x00000000)
    16    %12 = f2f16 %7
                @store_output (%12, %11 (0x0)) (base=1, range=1, wrmask=x, component=0, src_type=float16, io location=VARYING_SLOT_PSIZ slots=1, xfb())  // gl_PointSize
    32    %13 = deref_var &v (shader_out mediump vec4)
    32    %14 = load_const (0x00000000)
                @store_output (%5, %14 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                // succs: b1
    block b1:
}
";
const PSIZ_VIEWPORT: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &p (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %3 = deref_var &d (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %6 = load_const (0x3f800000 = 1.000000)
    32     %7 = fadd %5.y, %6 (1.000000)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = load_const (0x00000000)
    32x3  %10 = @load_viewport_scale
    32x3  %11 = @load_viewport_offset
    32    %12 = mov %2.w
    32    %13 = frcp %12
    32    %14 = load_const (0x47000000 = 32768.000000)
    32    %15 = load_const (0xc7000000 = -32768.000000)
    32    %16 = fmax %13, %15 (-32768.000000)
    32    %17 = fmin %16, %14 (32768.000000)
    32x3  %18 = mov %2.xyz
    32x3  %19 = fmul %18, %17.xxx
    32x3  %20 = fmul %19, %10
    32x3  %21 = fadd %20, %11
    32    %22 = mov %21.z
    32    %23 = mov %21.y
    32    %24 = mov %21.x
    32x4  %25 = vec4 %24, %23, %22, %17
                @store_output (%25, %9 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %26 = deref_var &gl_PointSize (shader_out mediump float)
    32    %27 = load_const (0x00000000)
    16    %28 = f2f16 %7
                @store_output (%28, %27 (0x0)) (base=1, range=1, wrmask=x, component=0, src_type=float16, io location=VARYING_SLOT_PSIZ slots=1, xfb())  // gl_PointSize
    32    %29 = deref_var &v (shader_out mediump vec4)
    32    %30 = load_const (0x00000000)
                @store_output (%5, %30 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                // succs: b1
    block b1:
}
";
const PSIZ_POINT_SIZE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &p (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %3 = deref_var &d (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %6 = load_const (0x3f800000 = 1.000000)
    32     %7 = fadd %5.y, %6 (1.000000)
    32     %8 = deref_var &gl_Position (shader_out highp vec4)
    32     %9 = load_const (0x00000000)
    32x3  %10 = @load_viewport_scale
    32x3  %11 = @load_viewport_offset
    32    %12 = mov %2.w
    32    %13 = frcp %12
    32    %14 = load_const (0x47000000 = 32768.000000)
    32    %15 = load_const (0xc7000000 = -32768.000000)
    32    %16 = fmax %13, %15 (-32768.000000)
    32    %17 = fmin %16, %14 (32768.000000)
    32x3  %18 = mov %2.xyz
    32x3  %19 = fmul %18, %17.xxx
    32x3  %20 = fmul %19, %10
    32x3  %21 = fadd %20, %11
    32    %22 = mov %21.z
    32    %23 = mov %21.y
    32    %24 = mov %21.x
    32x4  %25 = vec4 %24, %23, %22, %17
                @store_output (%25, %9 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %26 = deref_var &gl_PointSize (shader_out mediump float)
    32    %27 = load_const (0x00000000)
    16    %28 = f2f16 %7
    16    %29 = load_const (0x3c00 = 1.000000)
    16    %30 = fmax %28, %29 (1.000000)
                @store_output (%30, %27 (0x0)) (base=1, range=1, wrmask=x, component=0, src_type=float16, io location=VARYING_SLOT_PSIZ slots=1, xfb())  // gl_PointSize
    32    %31 = deref_var &v (shader_out mediump vec4)
    32    %32 = load_const (0x00000000)
                @store_output (%5, %32 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v
                // succs: b1
    block b1:
}
";
const FVG_MOVE: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &tcoord (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32     %3 = deref_var &vertex (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %6 = load_const (0x40000000 = 2.000000)
    32     %7 = fmul %6 (2.000000), %5.x
    32     %8 = load_const (0x00000000 = 0.000000)
    32x2   %9 = @load_ubo (%8 (0x0), %8 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32    %10 = frcp %9.x
    32    %11 = fmul %7, %10
    32    %12 = load_const (0xbf800000 = -1.000000)
    32    %13 = fadd %11, %12 (-1.000000)
    32    %14 = fmul %6 (2.000000), %5.y
    32    %15 = frcp %9.y
    32    %16 = fmul %14, %15
    32    %17 = fneg %16
    32    %18 = load_const (0x3f800000 = 1.000000)
    32    %19 = fadd %18 (1.000000), %17
    32    %20 = deref_var &gl_Position (shader_out highp vec4)
    32    %21 = load_const (0x00000000)
    32x4  %22 = vec4 %13, %19, %8 (0x0), %18 (0x3f800000)
                @store_output (%22, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %23 = fmul %2.x, %6 (2.000000)
    32    %24 = fadd %23, %12 (-1.000000)
    32    %25 = deref_var &ftcoord (shader_out highp vec4)
    32    %26 = load_const (0x00000000)
    32x4  %27 = vec4 %24, %2.y, %5.x, %5.y
                @store_output (%27, %26 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=uint32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // ftcoord
                // succs: b1
    block b1:
}
";
const FVG_VIEWPORT: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &tcoord (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32     %3 = deref_var &vertex (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %6 = load_const (0x40000000 = 2.000000)
    32     %7 = fmul %6 (2.000000), %5.x
    32     %8 = load_const (0x00000000 = 0.000000)
    32x2   %9 = @load_ubo (%8 (0x0), %8 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32    %10 = frcp %9.x
    32    %11 = fmul %7, %10
    32    %12 = load_const (0xbf800000 = -1.000000)
    32    %13 = fadd %11, %12 (-1.000000)
    32    %14 = fmul %6 (2.000000), %5.y
    32    %15 = frcp %9.y
    32    %16 = fmul %14, %15
    32    %17 = fneg %16
    32    %18 = load_const (0x3f800000 = 1.000000)
    32    %19 = fadd %18 (1.000000), %17
    32    %20 = deref_var &gl_Position (shader_out highp vec4)
    32    %21 = load_const (0x00000000)
    32x4  %22 = vec4 %13, %19, %8 (0x0), %18 (0x3f800000)
    32x3  %23 = @load_viewport_scale
    32x3  %24 = @load_viewport_offset
    32    %25 = mov %22.w
    32    %26 = frcp %25
    32    %27 = load_const (0x47000000 = 32768.000000)
    32    %28 = load_const (0xc7000000 = -32768.000000)
    32    %29 = fmax %26, %28 (-32768.000000)
    32    %30 = fmin %29, %27 (32768.000000)
    32x3  %31 = mov %22.xyz
    32x3  %32 = fmul %31, %30.xxx
    32x3  %33 = fmul %32, %23
    32x3  %34 = fadd %33, %24
    32    %35 = mov %34.z
    32    %36 = mov %34.y
    32    %37 = mov %34.x
    32x4  %38 = vec4 %37, %36, %35, %30
                @store_output (%38, %21 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %39 = fmul %2.x, %6 (2.000000)
    32    %40 = fadd %39, %12 (-1.000000)
    32    %41 = deref_var &ftcoord (shader_out highp vec4)
    32    %42 = load_const (0x00000000)
    32x4  %43 = vec4 %40, %2.y, %5.x, %5.y
                @store_output (%43, %42 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=uint32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // ftcoord
                // succs: b1
    block b1:
}
";
const SUM3_RESIZE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &a_c (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32     %6 = deref_var &a_d (shader_in highp vec4)
    32     %7 = load_const (0x00000000)
    32x4   %8 = @load_input (%7 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32     %9 = deref_var &a_e (shader_in highp vec4)
    32    %10 = load_const (0x00000000)
    32x4  %11 = @load_input (%10 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
    32    %13 = load_const (0x00000000)
                @store_output (%2, %13 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %14 = deref_var &v_c (shader_out mediump vec4)
    32    %15 = load_const (0x00000000)
                @store_output (%5, %15 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v_c
    32    %16 = deref_var &v_d (shader_out mediump vec4)
    32    %17 = load_const (0x00000000)
                @store_output (%8, %17 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1, xfb())  // v_d
    32    %18 = deref_var &v_e (shader_out mediump vec4)
    32    %19 = load_const (0x00000000)
                @store_output (%11, %19 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR2 slots=1, xfb())  // v_e
                // succs: b1
    block b1:
}
";
const SUM3_VIEWPORT: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &a_c (shader_in highp vec4)
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32     %6 = deref_var &a_d (shader_in highp vec4)
    32     %7 = load_const (0x00000000)
    32x4   %8 = @load_input (%7 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32     %9 = deref_var &a_e (shader_in highp vec4)
    32    %10 = load_const (0x00000000)
    32x4  %11 = @load_input (%10 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32    %12 = deref_var &gl_Position (shader_out highp vec4)
    32    %13 = load_const (0x00000000)
    32x3  %14 = @load_viewport_scale
    32x3  %15 = @load_viewport_offset
    32    %16 = mov %2.w
    32    %17 = frcp %16
    32    %18 = load_const (0x47000000 = 32768.000000)
    32    %19 = load_const (0xc7000000 = -32768.000000)
    32    %20 = fmax %17, %19 (-32768.000000)
    32    %21 = fmin %20, %18 (32768.000000)
    32x3  %22 = mov %2.xyz
    32x3  %23 = fmul %22, %21.xxx
    32x3  %24 = fmul %23, %14
    32x3  %25 = fadd %24, %15
    32    %26 = mov %25.z
    32    %27 = mov %25.y
    32    %28 = mov %25.x
    32x4  %29 = vec4 %28, %27, %26, %21
                @store_output (%29, %13 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32    %30 = deref_var &v_c (shader_out mediump vec4)
    32    %31 = load_const (0x00000000)
                @store_output (%5, %31 (0x0)) (base=1, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1, xfb())  // v_c
    32    %32 = deref_var &v_d (shader_out mediump vec4)
    32    %33 = load_const (0x00000000)
                @store_output (%8, %33 (0x0)) (base=2, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1, xfb())  // v_d
    32    %34 = deref_var &v_e (shader_out mediump vec4)
    32    %35 = load_const (0x00000000)
                @store_output (%11, %35 (0x0)) (base=3, range=1, wrmask=xyzw, component=0, src_type=float32, io location=VARYING_SLOT_VAR2 slots=1, xfb())  // v_e
                // succs: b1
    block b1:
}
";
