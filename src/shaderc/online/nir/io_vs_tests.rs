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
use std::vec;

use super::io_vs::*;
use super::parse::{self, impl_of, printed};
use super::*;
use crate::shaderc::online::arena::Arena;

/// Run `pass` on the shader `before` shows and compare with `after`.
fn check(before: &'static str, after: &'static str, pass: &mut dyn FnMut(&mut Shader) -> Result<bool, PassError>) {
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
    assert_eq!(
        lower_viewport_transform(&mut sh),
        Err(PassError::Refused {
            pass: "nir_lower_viewport_transform",
            shape: "a position of other than four components"
        })
    );
}

/// panfrost_nir_lower_sysvals after its clean-up loop (the dump after the
/// loop's last progress is the case's input; the pass's own dump is the
/// output): `run` with the sysval table it must give.
fn check_sysvals(before: &'static str, after: &'static str) {
    let mut table = Sysvals { sysvals: [0; MAX_SYSVAL_COUNT], count: 0 };
    check(before, after, &mut |sh| lower_sysvals(sh, &mut table));
    assert_eq!(&table.sysvals[..table.count], &[PAN_SYSVAL_VIEWPORT_SCALE, PAN_SYSVAL_VIEWPORT_OFFSET]);
}

/// The viewport sysvals become load_ubo of UBO 1 at vec4 0 and 1, beside
/// the UBO 0 loads of a mat4 uniform, which keep their index
/// (uniload_vs_mat4col).
#[test]
fn sysvals_mat4_uniform() {
    check_sysvals(MAT4COL_SYSVALS_IN, MAT4COL_SYSVALS);
}

/// With gl_PointSize and a varying, the stores in their ifs
/// (psiz_copy_attr).
#[test]
fn sysvals_with_point_size() {
    check_sysvals(PSIZ_SYSVALS_IN, PSIZ_SYSVALS);
}

/// With a vec2 uniform and two varyings (fvg_fill_color).
#[test]
fn sysvals_vec2_uniform_two_varyings() {
    check_sysvals(FVG_SYSVALS_IN, FVG_SYSVALS);
}

/// With three varyings and no uniform (sel_v_sum_times).
#[test]
fn sysvals_three_varyings() {
    check_sysvals(SUM3_SYSVALS_IN, SUM3_SYSVALS);
}

/// A fragment shader always uses the blend constants sysval: it takes the
/// table's first slot and the pass reports progress with no instruction
/// changed (cmp_fne's fragment shader: Mesa's print after the clean-up
/// loop's last progress, `nir_opt_dce`, and its print after the pass are
/// the same text).
#[test]
fn sysvals_of_a_fragment_shader() {
    const FS: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = @load_var_buf_pan (%1 (0x0), %0) (src_type=float32, io location=32 slots=1)
    1      %3 = fneu %2.x, %2.y // preserve:inf,nan
    16     %4 = b2f16 %3
    16     %5 = load_const (0x0000 = 0.000000)
    16     %6 = load_const (0x3c00 = 1.000000)
    32     %7 = @load_cumulative_coverage_pan
    32     %8 = @atest_pan (%7, %6 (1.000000))
    16x4   %9 = vec4 %4, %5 (0x0), %5 (0x0), %6 (0x3c00)
    64    %10 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%8, %10, %9) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Fragment, FS);
    let mut table = Sysvals { sysvals: [0; MAX_SYSVAL_COUNT], count: 0 };
    assert_eq!(lower_sysvals(&mut sh, &mut table), Ok(true));
    assert_eq!(printed(&mut sh), impl_of(FS));
    assert_eq!(&table.sysvals[..table.count], &[PAN_SYSVAL_BLEND_CONSTANTS]);
}

const fn vslot(location: u8, section: VaryingSection, offset: i32, alu_type: AluType) -> Option<VaryingSlot> {
    Some(VaryingSlot { location, alu_type, ncomps: if location == slot::PSIZ { 1 } else { 4 }, section, offset })
}

const POS_SLOT: Option<VaryingSlot> = vslot(slot::POS, VaryingSection::Position, 0, AluType::FLOAT32);

/// pan_nir_lower_vs_outputs on the Mali-G610 (arch 10, IDVS) with
/// `layout`, the vertex varying layout Mesa built for the pair.
fn check_vs_outputs(before: &'static str, after: &'static str, layout: &[Option<VaryingSlot>], ext: bool) {
    check(before, after, &mut |sh| {
        let out = lower_vs_outputs(sh, 10, layout, true)?;
        assert_eq!(out.needs_extended_fifo, ext);
        Ok(true)
    });
}

/// The position alone, from a mat4 uniform (uniload_vs_mat4col). The cases
/// of this pass are cut: pan_nir_lower_noperspective_vs, which runs just
/// before, leaves a `mov`, an `frcp` and `@load_noperspective_varyings_pan`
/// (not in the generated table), and per varying an iand, ine, fmul and
/// bcsel that choose the stored value; those lines go and the store reads
/// the value they chose from.
#[test]
fn vs_outputs_position_only() {
    check_vs_outputs(MAT4COL_NOPERSP, MAT4COL_VS_OUTPUTS, &[POS_SLOT], false);
}

/// gl_PointSize (16-bit, the attribute FIFO: index + 4, store_global_psiz_pan)
/// and a varying, three ifs (psiz_copy_attr). The no-psiz variant does not
/// need the extended FIFO.
#[test]
fn vs_outputs_with_point_size() {
    let layout = [
        POS_SLOT,
        vslot(slot::PSIZ, VaryingSection::Attribs, 0, AluType::FLOAT16),
        vslot(slot::VAR0, VaryingSection::Generic, 0, AluType::FLOAT32),
    ];
    check_vs_outputs(PSIZ_NOPERSP, PSIZ_VS_OUTPUTS, &layout, false);
}

/// Two vec2 varyings packed into one uint32 vec4 slot by the linker
/// (fvg_fill_color, a vec2 uniform): a `uvec4` temporary.
#[test]
fn vs_outputs_packed_varyings() {
    let layout = [POS_SLOT, vslot(slot::VAR0, VaryingSection::Generic, 0, AluType::UINT32)];
    check_vs_outputs(FVG_NOPERSP, FVG_VS_OUTPUTS, &layout, false);
}

/// Three varyings in one if, at offsets 0, 16 and 32 (sel_v_sum_times).
#[test]
fn vs_outputs_three_varyings() {
    let layout = [
        POS_SLOT,
        vslot(slot::VAR0, VaryingSection::Generic, 0, AluType::FLOAT32),
        vslot(slot::VAR0 + 1, VaryingSection::Generic, 16, AluType::FLOAT32),
        vslot(slot::VAR0 + 2, VaryingSection::Generic, 32, AluType::FLOAT32),
    ];
    check_vs_outputs(SUM3_NOPERSP, SUM3_VS_OUTPUTS, &layout, false);
}

/// An output the layout does not hold, and a shader without IDVS, are
/// refused by name.
#[test]
fn vs_outputs_refusals() {
    let mut buf = vec![0u8; 1 << 20];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, MAT4COL_NOPERSP);
    assert_eq!(
        lower_vs_outputs(&mut sh, 10, &[], true),
        Err(PassError::Refused {
            pass: "pan_nir_lower_vs_outputs",
            shape: "an output the varying layout does not hold"
        })
    );
    let mut sh = parse::shader(&arena, Stage::Vertex, MAT4COL_NOPERSP);
    assert_eq!(
        lower_vs_outputs(&mut sh, 10, &[POS_SLOT], false),
        Err(PassError::Refused {
            pass: "pan_nir_lower_vs_outputs",
            shape: "a vertex shader without IDVS on arch 9 or later (build_attr_desc_write)"
        })
    );
}

/// nir_lower_mem_access_bit_sizes: each vec4 load_ubo of the mat4 column
/// becomes four 32-bit loads and a vec4, and the position's vec4
/// store_global four 32-bit stores (uniload_vs_mat4col).
#[test]
fn mem_access_mat4_uniform() {
    check(MAT4COL_MEM_IN, MAT4COL_MEM, &mut |sh| lower_mem_access_bit_sizes(sh, 10));
}

/// The stores in three ifs; the 16-bit point size store is no
/// store_global and stays (psiz_copy_attr). Cut as the
/// pan_nir_lower_vs_outputs cases: the noperspective lines go.
#[test]
fn mem_access_with_point_size() {
    check(PSIZ_MEM_IN, PSIZ_MEM, &mut |sh| lower_mem_access_bit_sizes(sh, 10));
}

/// A vec2 uniform load (two 32-bit loads) and a uint32 varying store
/// (fvg_fill_color).
#[test]
fn mem_access_vec2_uniform_packed_varying() {
    check(FVG_MEM_IN, FVG_MEM, &mut |sh| lower_mem_access_bit_sizes(sh, 10));
}

/// Three varying stores at offsets 0, 16, 32, no uniform
/// (sel_v_sum_times).
#[test]
fn mem_access_three_varyings() {
    check(SUM3_MEM_IN, SUM3_MEM, &mut |sh| lower_mem_access_bit_sizes(sh, 10));
}

/// A 32-bit store on a 2-byte alignment splits into 16-bit halves, which
/// nir_extract_bits makes with unpack_32_2x16; no Mesa print checks that
/// form here, so it is refused by name. (The
/// atomics branch is not reachable with Bifrost's callback, which never
/// asks for more than the chunk's alignment and size.)
#[test]
fn mem_access_refuses_a_split_across_bit_sizes() {
    const BEFORE: &str = r"impl main {
    block b0:  // preds:
    32x2   %0 = load_const (0x00000000, 0x00000000)
    64     %1 = load_const (0x0000000000000000)
               @store_global (%0, %1) (wrmask=xy, access=none, align_mul=2, align_offset=0)
               // succs: b1
    block b1:
}
";
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = parse::shader(&arena, Stage::Vertex, BEFORE);
    assert_eq!(
        lower_mem_access_bit_sizes(&mut sh, 10),
        Err(PassError::Refused {
            pass: "nir_lower_mem_access_bit_sizes",
            shape:
                "a chunk of another bit size than the access (no Mesa print checks nir_extract_bits' repacking here)"
        })
    );
}

/// The outputs written at the end: nir_lower_io_vars_to_temporaries of
/// the outputs, with nir_split_var_copies and nir_lower_var_copies after
/// it (the dump of nir_lower_var_copies is the output), on the position
/// alone (uniload_vs_mat4col).
#[test]
fn outputs_at_the_end_position_only() {
    check(MAT4COL_GLSL, MAT4COL_TEMPS, &mut lower_outputs_to_temporaries);
}

/// gl_PointSize and a varying, written in the order position, varying,
/// point size and copied in the variable order (psiz_copy_attr).
#[test]
fn outputs_at_the_end_with_point_size() {
    check(PSIZ_GLSL, PSIZ_TEMPS, &mut lower_outputs_to_temporaries);
}

/// Two vec2 varyings and a vec2 uniform (fvg_fill_color).
#[test]
fn outputs_at_the_end_vec2_uniform_two_varyings() {
    check(FVG_GLSL, FVG_TEMPS, &mut lower_outputs_to_temporaries);
}

/// Three varyings (sel_v_sum_times). The varyings have no location yet,
/// so Mesa prints no `decl_var` of them, and between the two dumps the
/// linker gives them the fragment shader's precision (mediump) outside a
/// NIR_PASS; the case declares them, mediump.
#[test]
fn outputs_at_the_end_three_varyings() {
    check(SUM3_GLSL, SUM3_TEMPS, &mut lower_outputs_to_temporaries);
}

/// The load_ubo form of a uniform: the first load of the mat4 column of
/// uniload_vs_mat4col as Mesa has it after the create-time nir_lower_io
/// (its first three lines; the rest of the shader is cut). In the dump
/// `%0` is also the offset of the second load (after nir_opt_cse), which
/// makes it an integer for nir_gather_types; alone it is only a UBO index
/// and prints with its float reading too.
#[test]
fn load_ubo_form_of_a_uniform() {
    const WANT: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000 = 0.000000)
    32    %1 = load_const (0x00000020 = 32)
    32x4  %2 = @load_ubo (%0 (0x0), %1 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
               // succs: b1
    block b1:
}
";
    let mut buf = vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let at = sh.after_impl();
    let mut b = Builder::at(&mut sh, at);
    load_uniform_ubo(&mut b, 4, 32, 32, 0, 64).unwrap();
    assert_eq!(printed(&mut sh), impl_of(WANT));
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
const MAT4COL_SYSVALS_IN: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %2 = load_const (0x00000020 = 32)
    32     %3 = @load_ubo (%0 (0x0), %2 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %4 = load_const (0x00000024 = 36)
    32     %5 = @load_ubo (%0 (0x0), %4 (0x24)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = load_const (0x00000028 = 40)
    32     %7 = @load_ubo (%0 (0x0), %6 (0x28)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %8 = load_const (0x0000002c = 44)
    32     %9 = @load_ubo (%0 (0x0), %8 (0x2c)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %10 = fmul %3, %1.x
    32    %11 = fmul %5, %1.x
    32    %12 = fmul %7, %1.x
    32    %13 = fmul %9, %1.x
    32    %14 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %15 = fadd %10, %14
    32    %16 = fadd %11, %14
    32    %17 = fadd %12, %14
    32    %18 = fadd %13, %14
    32x3  %19 = @load_viewport_scale
    32x3  %20 = @load_viewport_offset
    32    %21 = frcp %18
    32    %22 = load_const (0x47000000 = 32768.000000)
    32    %23 = load_const (0xc7000000 = -32768.000000)
    32    %24 = fmax %21, %23 (-32768.000000)
    32    %25 = fmin %24, %22 (32768.000000)
    32    %26 = fmul %15, %25
    32    %27 = fmul %16, %25
    32    %28 = fmul %17, %25
    32    %29 = fmul %26, %19.x
    32    %30 = fmul %27, %19.y
    32    %31 = fmul %28, %19.z
    32    %32 = fadd %29, %20.x
    32    %33 = fadd %30, %20.y
    32    %34 = fadd %31, %20.z
    32    %35 = @load_shader_output_pan
    32    %36 = load_const (0x00000001)
    32    %37 = iand %35, %36 (0x1)
    1     %38 = ine %37, %0 (0x0)
                // succs: b1 b2
    if %38 {
        block b1:   // preds: b0
        32    %39 = @load_idvs_output_buf_index_pan
        32    %40 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %41 = @lea_buf_pan (%40 (0x3d000000), %39)
        64    %42 = pack_64_2x32 %41
                    @store_global (%32, %42) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %43 = load_const (0x0000000000000004)
        64    %44 = iadd %43 (0x4), %42
                    @store_global (%33, %44) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %45 = load_const (0x0000000000000008)
        64    %46 = iadd %45 (0x8), %42
                    @store_global (%34, %46) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %47 = load_const (0x000000000000000c = 12)
        64    %48 = iadd %47 (0xc), %42
                    @store_global (%25, %48) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
const MAT4COL_SYSVALS: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %2 = load_const (0x00000020 = 32)
    32     %3 = @load_ubo (%0 (0x0), %2 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %4 = load_const (0x00000024 = 36)
    32     %5 = @load_ubo (%0 (0x0), %4 (0x24)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %6 = load_const (0x00000028 = 40)
    32     %7 = @load_ubo (%0 (0x0), %6 (0x28)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %8 = load_const (0x0000002c = 44)
    32     %9 = @load_ubo (%0 (0x0), %8 (0x2c)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %10 = fmul %3, %1.x
    32    %11 = fmul %5, %1.x
    32    %12 = fmul %7, %1.x
    32    %13 = fmul %9, %1.x
    32    %14 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %15 = fadd %10, %14
    32    %16 = fadd %11, %14
    32    %17 = fadd %12, %14
    32    %18 = fadd %13, %14
    32x3  %19 = @load_viewport_scale
    32    %20 = load_const (0x00000000)
    32    %21 = load_const (0x00000001 = 0.000000)
    32x3  %22 = @load_ubo (%21 (0x1), %20 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32x3  %23 = @load_viewport_offset
    32    %24 = load_const (0x00000010 = 16)
    32    %25 = load_const (0x00000001 = 0.000000)
    32x3  %26 = @load_ubo (%25 (0x1), %24 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %27 = frcp %18
    32    %28 = load_const (0x47000000 = 32768.000000)
    32    %29 = load_const (0xc7000000 = -32768.000000)
    32    %30 = fmax %27, %29 (-32768.000000)
    32    %31 = fmin %30, %28 (32768.000000)
    32    %32 = fmul %15, %31
    32    %33 = fmul %16, %31
    32    %34 = fmul %17, %31
    32    %35 = fmul %32, %22.x
    32    %36 = fmul %33, %22.y
    32    %37 = fmul %34, %22.z
    32    %38 = fadd %35, %26.x
    32    %39 = fadd %36, %26.y
    32    %40 = fadd %37, %26.z
    32    %41 = @load_shader_output_pan
    32    %42 = load_const (0x00000001)
    32    %43 = iand %41, %42 (0x1)
    1     %44 = ine %43, %0 (0x0)
                // succs: b1 b2
    if %44 {
        block b1:   // preds: b0
        32    %45 = @load_idvs_output_buf_index_pan
        32    %46 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %47 = @lea_buf_pan (%46 (0x3d000000), %45)
        64    %48 = pack_64_2x32 %47
                    @store_global (%38, %48) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %49 = load_const (0x0000000000000004)
        64    %50 = iadd %49 (0x4), %48
                    @store_global (%39, %50) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %51 = load_const (0x0000000000000008)
        64    %52 = iadd %51 (0x8), %48
                    @store_global (%40, %52) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %53 = load_const (0x000000000000000c = 12)
        64    %54 = iadd %53 (0xc), %48
                    @store_global (%31, %54) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
const PSIZ_SYSVALS_IN: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32x4   %2 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = fadd %2.y, %3 (1.000000)
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = frcp %1.w
    32     %8 = load_const (0x47000000 = 32768.000000)
    32     %9 = load_const (0xc7000000 = -32768.000000)
    32    %10 = fmax %7, %9 (-32768.000000)
    32    %11 = fmin %10, %8 (32768.000000)
    32    %12 = fmul %1.x, %11
    32    %13 = fmul %1.y, %11
    32    %14 = fmul %1.z, %11
    32    %15 = fmul %12, %5.x
    32    %16 = fmul %13, %5.y
    32    %17 = fmul %14, %5.z
    32    %18 = fadd %15, %6.x
    32    %19 = fadd %16, %6.y
    32    %20 = fadd %17, %6.z
    32    %21 = frcp %11
    16    %22 = f2f16 %4
    16    %23 = load_const (0x3c00 = 1.000000)
    16    %24 = fmax %22, %23 (1.000000)
    32    %25 = load_const (0x00000001)
    1     %26 = load_const (false)
    32    %27 = fmul %2.x, %21
    32    %28 = fmul %2.y, %21
    32    %29 = fmul %2.z, %21
    32    %30 = fmul %2.w, %21
    32    %31 = bcsel %26 (false), %27, %2.x
    32    %32 = bcsel %26 (false), %28, %2.y
    32    %33 = bcsel %26 (false), %29, %2.z
    32    %34 = bcsel %26 (false), %30, %2.w
    32    %35 = @load_shader_output_pan
    32    %36 = iand %35, %25 (0x1)
    1     %37 = ine %36, %0 (0x0)
                // succs: b1 b2
    if %37 {
        block b1:   // preds: b0
        32    %38 = @load_idvs_output_buf_index_pan
        32    %39 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %40 = @lea_buf_pan (%39 (0x3d000000), %38)
        64    %41 = pack_64_2x32 %40
                    @store_global (%18, %41) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %42 = load_const (0x0000000000000004)
        64    %43 = iadd %42 (0x4), %41
                    @store_global (%19, %43) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %44 = load_const (0x0000000000000008)
        64    %45 = iadd %44 (0x8), %41
                    @store_global (%20, %45) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %46 = load_const (0x000000000000000c = 12)
        64    %47 = iadd %46 (0xc), %41
                    @store_global (%11, %47) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %48 = load_const (0x00000002)
    32    %49 = iand %35, %48 (0x2)
    1     %50 = ine %49, %0 (0x0)
                // succs: b4 b5
    if %50 {
        block b4:   // preds: b3
        32    %51 = @load_idvs_output_buf_index_pan
        32    %52 = load_const (0x00000004)
        32    %53 = iadd %51, %52 (0x4)
        32    %54 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %55 = @lea_buf_pan (%54 (0x3d000000), %53)
        64    %56 = pack_64_2x32 %55
                    @store_global_psiz_pan (%24, %56) (wrmask=x, access=istream-pan)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %57 = load_const (0x00000004)
    32    %58 = iand %35, %57 (0x4)
    1     %59 = ine %58, %0 (0x0)
                // succs: b7 b8
    if %59 {
        block b7:   // preds: b6
        32    %60 = @load_idvs_output_buf_index_pan
        32    %61 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %62 = @lea_buf_pan (%61 (0x3d000000), %60)
        64    %63 = pack_64_2x32 %62
                    @store_global (%31, %63) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %64 = load_const (0x0000000000000004)
        64    %65 = iadd %64 (0x4), %63
                    @store_global (%32, %65) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %66 = load_const (0x0000000000000008)
        64    %67 = iadd %66 (0x8), %63
                    @store_global (%33, %67) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %68 = load_const (0x000000000000000c = 12)
        64    %69 = iadd %68 (0xc), %63
                    @store_global (%34, %69) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:  // preds: b7 b8, succs: b10
    block b10:
}
";
const PSIZ_SYSVALS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32x4   %2 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = fadd %2.y, %3 (1.000000)
    32x3   %5 = @load_viewport_scale
    32     %6 = load_const (0x00000000)
    32     %7 = load_const (0x00000001 = 0.000000)
    32x3   %8 = @load_ubo (%7 (0x1), %6 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32x3   %9 = @load_viewport_offset
    32    %10 = load_const (0x00000010 = 16)
    32    %11 = load_const (0x00000001 = 0.000000)
    32x3  %12 = @load_ubo (%11 (0x1), %10 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %13 = frcp %1.w
    32    %14 = load_const (0x47000000 = 32768.000000)
    32    %15 = load_const (0xc7000000 = -32768.000000)
    32    %16 = fmax %13, %15 (-32768.000000)
    32    %17 = fmin %16, %14 (32768.000000)
    32    %18 = fmul %1.x, %17
    32    %19 = fmul %1.y, %17
    32    %20 = fmul %1.z, %17
    32    %21 = fmul %18, %8.x
    32    %22 = fmul %19, %8.y
    32    %23 = fmul %20, %8.z
    32    %24 = fadd %21, %12.x
    32    %25 = fadd %22, %12.y
    32    %26 = fadd %23, %12.z
    32    %27 = frcp %17
    16    %28 = f2f16 %4
    16    %29 = load_const (0x3c00 = 1.000000)
    16    %30 = fmax %28, %29 (1.000000)
    32    %31 = load_const (0x00000001)
    1     %32 = load_const (false)
    32    %33 = fmul %2.x, %27
    32    %34 = fmul %2.y, %27
    32    %35 = fmul %2.z, %27
    32    %36 = fmul %2.w, %27
    32    %37 = bcsel %32 (false), %33, %2.x
    32    %38 = bcsel %32 (false), %34, %2.y
    32    %39 = bcsel %32 (false), %35, %2.z
    32    %40 = bcsel %32 (false), %36, %2.w
    32    %41 = @load_shader_output_pan
    32    %42 = iand %41, %31 (0x1)
    1     %43 = ine %42, %0 (0x0)
                // succs: b1 b2
    if %43 {
        block b1:   // preds: b0
        32    %44 = @load_idvs_output_buf_index_pan
        32    %45 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %46 = @lea_buf_pan (%45 (0x3d000000), %44)
        64    %47 = pack_64_2x32 %46
                    @store_global (%24, %47) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %48 = load_const (0x0000000000000004)
        64    %49 = iadd %48 (0x4), %47
                    @store_global (%25, %49) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %50 = load_const (0x0000000000000008)
        64    %51 = iadd %50 (0x8), %47
                    @store_global (%26, %51) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %52 = load_const (0x000000000000000c = 12)
        64    %53 = iadd %52 (0xc), %47
                    @store_global (%17, %53) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %54 = load_const (0x00000002)
    32    %55 = iand %41, %54 (0x2)
    1     %56 = ine %55, %0 (0x0)
                // succs: b4 b5
    if %56 {
        block b4:   // preds: b3
        32    %57 = @load_idvs_output_buf_index_pan
        32    %58 = load_const (0x00000004)
        32    %59 = iadd %57, %58 (0x4)
        32    %60 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %61 = @lea_buf_pan (%60 (0x3d000000), %59)
        64    %62 = pack_64_2x32 %61
                    @store_global_psiz_pan (%30, %62) (wrmask=x, access=istream-pan)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %63 = load_const (0x00000004)
    32    %64 = iand %41, %63 (0x4)
    1     %65 = ine %64, %0 (0x0)
                // succs: b7 b8
    if %65 {
        block b7:   // preds: b6
        32    %66 = @load_idvs_output_buf_index_pan
        32    %67 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %68 = @lea_buf_pan (%67 (0x3d000000), %66)
        64    %69 = pack_64_2x32 %68
                    @store_global (%37, %69) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %70 = load_const (0x0000000000000004)
        64    %71 = iadd %70 (0x4), %69
                    @store_global (%38, %71) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %72 = load_const (0x0000000000000008)
        64    %73 = iadd %72 (0x8), %69
                    @store_global (%39, %73) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %74 = load_const (0x000000000000000c = 12)
        64    %75 = iadd %74 (0xc), %69
                    @store_global (%40, %75) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:  // preds: b7 b8, succs: b10
    block b10:
}
";
const FVG_SYSVALS_IN: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32x4   %2 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = fmul %3 (2.000000), %2.x
    32x2   %5 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32     %6 = frcp %5.x
    32     %7 = fmul %4, %6
    32     %8 = load_const (0xbf800000 = -1.000000)
    32     %9 = fadd %7, %8 (-1.000000)
    32    %10 = fmul %3 (2.000000), %2.y
    32    %11 = frcp %5.y
    32    %12 = fmul %10, %11
    32    %13 = fneg %12
    32    %14 = load_const (0x3f800000 = 1.000000)
    32    %15 = fadd %14 (1.000000), %13
    32x3  %16 = @load_viewport_scale
    32x3  %17 = @load_viewport_offset
    32    %18 = fmul %9, %16.x
    32    %19 = fmul %15, %16.y
    32    %20 = fadd %18, %17.x
    32    %21 = fadd %19, %17.y
    32    %22 = mov %17.z
    32    %23 = fmul %1.x, %3 (2.000000)
    32    %24 = fadd %23, %8 (-1.000000)
    32    %25 = load_const (0x00000001)
    32    %26 = mov %1.y
    32    %27 = mov %2.x
    32    %28 = mov %2.y
    32    %29 = @load_shader_output_pan
    32    %30 = iand %29, %25 (0x1)
    1     %31 = ine %30, %0 (0x0)
                // succs: b1 b2
    if %31 {
        block b1:   // preds: b0
        32    %32 = @load_idvs_output_buf_index_pan
        32    %33 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %34 = @lea_buf_pan (%33 (0x3d000000), %32)
        64    %35 = pack_64_2x32 %34
                    @store_global (%20, %35) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %36 = load_const (0x0000000000000004)
        64    %37 = iadd %36 (0x4), %35
                    @store_global (%21, %37) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %38 = load_const (0x0000000000000008)
        64    %39 = iadd %38 (0x8), %35
                    @store_global (%22, %39) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %40 = load_const (0x000000000000000c = 12)
        64    %41 = iadd %40 (0xc), %35
                    @store_global (%14 (1.000000), %41) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %42 = load_const (0x00000004)
    32    %43 = iand %29, %42 (0x4)
    1     %44 = ine %43, %0 (0x0)
                // succs: b4 b5
    if %44 {
        block b4:   // preds: b3
        32    %45 = @load_idvs_output_buf_index_pan
        32    %46 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %47 = @lea_buf_pan (%46 (0x3d000000), %45)
        64    %48 = pack_64_2x32 %47
                    @store_global (%24, %48) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %49 = load_const (0x0000000000000004)
        64    %50 = iadd %49 (0x4), %48
                    @store_global (%26, %50) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %51 = load_const (0x0000000000000008)
        64    %52 = iadd %51 (0x8), %48
                    @store_global (%27, %52) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %53 = load_const (0x000000000000000c = 12)
        64    %54 = iadd %53 (0xc), %48
                    @store_global (%28, %54) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const FVG_SYSVALS: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32x4   %2 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %3 = load_const (0x40000000 = 2.000000)
    32     %4 = fmul %3 (2.000000), %2.x
    32x2   %5 = @load_ubo (%0 (0x0), %0 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32     %6 = frcp %5.x
    32     %7 = fmul %4, %6
    32     %8 = load_const (0xbf800000 = -1.000000)
    32     %9 = fadd %7, %8 (-1.000000)
    32    %10 = fmul %3 (2.000000), %2.y
    32    %11 = frcp %5.y
    32    %12 = fmul %10, %11
    32    %13 = fneg %12
    32    %14 = load_const (0x3f800000 = 1.000000)
    32    %15 = fadd %14 (1.000000), %13
    32x3  %16 = @load_viewport_scale
    32    %17 = load_const (0x00000000)
    32    %18 = load_const (0x00000001 = 0.000000)
    32x3  %19 = @load_ubo (%18 (0x1), %17 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32x3  %20 = @load_viewport_offset
    32    %21 = load_const (0x00000010 = 16)
    32    %22 = load_const (0x00000001 = 0.000000)
    32x3  %23 = @load_ubo (%22 (0x1), %21 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %24 = fmul %9, %19.x
    32    %25 = fmul %15, %19.y
    32    %26 = fadd %24, %23.x
    32    %27 = fadd %25, %23.y
    32    %28 = mov %23.z
    32    %29 = fmul %1.x, %3 (2.000000)
    32    %30 = fadd %29, %8 (-1.000000)
    32    %31 = load_const (0x00000001)
    32    %32 = mov %1.y
    32    %33 = mov %2.x
    32    %34 = mov %2.y
    32    %35 = @load_shader_output_pan
    32    %36 = iand %35, %31 (0x1)
    1     %37 = ine %36, %0 (0x0)
                // succs: b1 b2
    if %37 {
        block b1:   // preds: b0
        32    %38 = @load_idvs_output_buf_index_pan
        32    %39 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %40 = @lea_buf_pan (%39 (0x3d000000), %38)
        64    %41 = pack_64_2x32 %40
                    @store_global (%26, %41) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %42 = load_const (0x0000000000000004)
        64    %43 = iadd %42 (0x4), %41
                    @store_global (%27, %43) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %44 = load_const (0x0000000000000008)
        64    %45 = iadd %44 (0x8), %41
                    @store_global (%28, %45) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %46 = load_const (0x000000000000000c = 12)
        64    %47 = iadd %46 (0xc), %41
                    @store_global (%14 (1.000000), %47) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %48 = load_const (0x00000004)
    32    %49 = iand %35, %48 (0x4)
    1     %50 = ine %49, %0 (0x0)
                // succs: b4 b5
    if %50 {
        block b4:   // preds: b3
        32    %51 = @load_idvs_output_buf_index_pan
        32    %52 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %53 = @lea_buf_pan (%52 (0x3d000000), %51)
        64    %54 = pack_64_2x32 %53
                    @store_global (%30, %54) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %55 = load_const (0x0000000000000004)
        64    %56 = iadd %55 (0x4), %54
                    @store_global (%32, %56) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %57 = load_const (0x0000000000000008)
        64    %58 = iadd %57 (0x8), %54
                    @store_global (%33, %58) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %59 = load_const (0x000000000000000c = 12)
        64    %60 = iadd %59 (0xc), %54
                    @store_global (%34, %60) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const SUM3_SYSVALS_IN: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32x4   %2 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32x4   %3 = @load_input (%0 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32x4   %4 = @load_input (%0 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = frcp %1.w
    32     %8 = load_const (0x47000000 = 32768.000000)
    32     %9 = load_const (0xc7000000 = -32768.000000)
    32    %10 = fmax %7, %9 (-32768.000000)
    32    %11 = fmin %10, %8 (32768.000000)
    32    %12 = fmul %1.x, %11
    32    %13 = fmul %1.y, %11
    32    %14 = fmul %1.z, %11
    32    %15 = fmul %12, %5.x
    32    %16 = fmul %13, %5.y
    32    %17 = fmul %14, %5.z
    32    %18 = fadd %15, %6.x
    32    %19 = fadd %16, %6.y
    32    %20 = fadd %17, %6.z
    32    %21 = frcp %11
    32    %22 = load_const (0x00000001)
    1     %23 = load_const (false)
    32    %24 = fmul %2.x, %21
    32    %25 = fmul %2.y, %21
    32    %26 = fmul %2.z, %21
    32    %27 = fmul %2.w, %21
    32    %28 = bcsel %23 (false), %24, %2.x
    32    %29 = bcsel %23 (false), %25, %2.y
    32    %30 = bcsel %23 (false), %26, %2.z
    32    %31 = bcsel %23 (false), %27, %2.w
    1     %32 = load_const (false)
    32    %33 = fmul %3.x, %21
    32    %34 = fmul %3.y, %21
    32    %35 = fmul %3.z, %21
    32    %36 = fmul %3.w, %21
    32    %37 = bcsel %32 (false), %33, %3.x
    32    %38 = bcsel %32 (false), %34, %3.y
    32    %39 = bcsel %32 (false), %35, %3.z
    32    %40 = bcsel %32 (false), %36, %3.w
    32    %41 = load_const (0x00000004)
    1     %42 = load_const (false)
    32    %43 = fmul %4.x, %21
    32    %44 = fmul %4.y, %21
    32    %45 = fmul %4.z, %21
    32    %46 = fmul %4.w, %21
    32    %47 = bcsel %42 (false), %43, %4.x
    32    %48 = bcsel %42 (false), %44, %4.y
    32    %49 = bcsel %42 (false), %45, %4.z
    32    %50 = bcsel %42 (false), %46, %4.w
    32    %51 = @load_shader_output_pan
    32    %52 = iand %51, %22 (0x1)
    1     %53 = ine %52, %0 (0x0)
                // succs: b1 b2
    if %53 {
        block b1:   // preds: b0
        32    %54 = @load_idvs_output_buf_index_pan
        32    %55 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %56 = @lea_buf_pan (%55 (0x3d000000), %54)
        64    %57 = pack_64_2x32 %56
                    @store_global (%18, %57) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %58 = load_const (0x0000000000000004)
        64    %59 = iadd %58 (0x4), %57
                    @store_global (%19, %59) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %60 = load_const (0x0000000000000008)
        64    %61 = iadd %60 (0x8), %57
                    @store_global (%20, %61) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %62 = load_const (0x000000000000000c = 12)
        64    %63 = iadd %62 (0xc), %57
                    @store_global (%11, %63) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %64 = iand %51, %41 (0x4)
    1     %65 = ine %64, %0 (0x0)
                // succs: b4 b5
    if %65 {
        block b4:   // preds: b3
        32    %66 = @load_idvs_output_buf_index_pan
        32    %67 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %68 = @lea_buf_pan (%67 (0x3d000000), %66)
        64    %69 = pack_64_2x32 %68
                    @store_global (%28, %69) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %70 = load_const (0x0000000000000004)
        64    %71 = iadd %70 (0x4), %69
                    @store_global (%29, %71) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %72 = load_const (0x0000000000000008)
        64    %73 = iadd %72 (0x8), %69
                    @store_global (%30, %73) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %74 = load_const (0x000000000000000c = 12)
        64    %75 = iadd %74 (0xc), %69
                    @store_global (%31, %75) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %76 = load_const (0x0000000000000010 = 16)
        64    %77 = iadd %69, %76 (0x10)
                    @store_global (%37, %77) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %78 = load_const (0x0000000000000014 = 20)
        64    %79 = iadd %78 (0x14), %69
                    @store_global (%38, %79) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %80 = load_const (0x0000000000000018 = 24)
        64    %81 = iadd %80 (0x18), %69
                    @store_global (%39, %81) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %82 = load_const (0x000000000000001c = 28)
        64    %83 = iadd %82 (0x1c), %69
                    @store_global (%40, %83) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %84 = load_const (0x0000000000000020 = 32)
        64    %85 = iadd %69, %84 (0x20)
                    @store_global (%47, %85) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %86 = load_const (0x0000000000000024 = 36)
        64    %87 = iadd %86 (0x24), %69
                    @store_global (%48, %87) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %88 = load_const (0x0000000000000028 = 40)
        64    %89 = iadd %88 (0x28), %69
                    @store_global (%49, %89) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %90 = load_const (0x000000000000002c = 44)
        64    %91 = iadd %90 (0x2c), %69
                    @store_global (%50, %91) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const SUM3_SYSVALS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32x4   %2 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32x4   %3 = @load_input (%0 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32x4   %4 = @load_input (%0 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32x3   %5 = @load_viewport_scale
    32     %6 = load_const (0x00000000)
    32     %7 = load_const (0x00000001 = 0.000000)
    32x3   %8 = @load_ubo (%7 (0x1), %6 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32x3   %9 = @load_viewport_offset
    32    %10 = load_const (0x00000010 = 16)
    32    %11 = load_const (0x00000001 = 0.000000)
    32x3  %12 = @load_ubo (%11 (0x1), %10 (0x10)) (access=none, align_mul=4, align_offset=0, range_base=0, range=4)
    32    %13 = frcp %1.w
    32    %14 = load_const (0x47000000 = 32768.000000)
    32    %15 = load_const (0xc7000000 = -32768.000000)
    32    %16 = fmax %13, %15 (-32768.000000)
    32    %17 = fmin %16, %14 (32768.000000)
    32    %18 = fmul %1.x, %17
    32    %19 = fmul %1.y, %17
    32    %20 = fmul %1.z, %17
    32    %21 = fmul %18, %8.x
    32    %22 = fmul %19, %8.y
    32    %23 = fmul %20, %8.z
    32    %24 = fadd %21, %12.x
    32    %25 = fadd %22, %12.y
    32    %26 = fadd %23, %12.z
    32    %27 = frcp %17
    32    %28 = load_const (0x00000001)
    1     %29 = load_const (false)
    32    %30 = fmul %2.x, %27
    32    %31 = fmul %2.y, %27
    32    %32 = fmul %2.z, %27
    32    %33 = fmul %2.w, %27
    32    %34 = bcsel %29 (false), %30, %2.x
    32    %35 = bcsel %29 (false), %31, %2.y
    32    %36 = bcsel %29 (false), %32, %2.z
    32    %37 = bcsel %29 (false), %33, %2.w
    1     %38 = load_const (false)
    32    %39 = fmul %3.x, %27
    32    %40 = fmul %3.y, %27
    32    %41 = fmul %3.z, %27
    32    %42 = fmul %3.w, %27
    32    %43 = bcsel %38 (false), %39, %3.x
    32    %44 = bcsel %38 (false), %40, %3.y
    32    %45 = bcsel %38 (false), %41, %3.z
    32    %46 = bcsel %38 (false), %42, %3.w
    32    %47 = load_const (0x00000004)
    1     %48 = load_const (false)
    32    %49 = fmul %4.x, %27
    32    %50 = fmul %4.y, %27
    32    %51 = fmul %4.z, %27
    32    %52 = fmul %4.w, %27
    32    %53 = bcsel %48 (false), %49, %4.x
    32    %54 = bcsel %48 (false), %50, %4.y
    32    %55 = bcsel %48 (false), %51, %4.z
    32    %56 = bcsel %48 (false), %52, %4.w
    32    %57 = @load_shader_output_pan
    32    %58 = iand %57, %28 (0x1)
    1     %59 = ine %58, %0 (0x0)
                // succs: b1 b2
    if %59 {
        block b1:   // preds: b0
        32    %60 = @load_idvs_output_buf_index_pan
        32    %61 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %62 = @lea_buf_pan (%61 (0x3d000000), %60)
        64    %63 = pack_64_2x32 %62
                    @store_global (%24, %63) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %64 = load_const (0x0000000000000004)
        64    %65 = iadd %64 (0x4), %63
                    @store_global (%25, %65) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %66 = load_const (0x0000000000000008)
        64    %67 = iadd %66 (0x8), %63
                    @store_global (%26, %67) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        64    %68 = load_const (0x000000000000000c = 12)
        64    %69 = iadd %68 (0xc), %63
                    @store_global (%17, %69) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %70 = iand %57, %47 (0x4)
    1     %71 = ine %70, %0 (0x0)
                // succs: b4 b5
    if %71 {
        block b4:   // preds: b3
        32    %72 = @load_idvs_output_buf_index_pan
        32    %73 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %74 = @lea_buf_pan (%73 (0x3d000000), %72)
        64    %75 = pack_64_2x32 %74
                    @store_global (%34, %75) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %76 = load_const (0x0000000000000004)
        64    %77 = iadd %76 (0x4), %75
                    @store_global (%35, %77) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %78 = load_const (0x0000000000000008)
        64    %79 = iadd %78 (0x8), %75
                    @store_global (%36, %79) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %80 = load_const (0x000000000000000c = 12)
        64    %81 = iadd %80 (0xc), %75
                    @store_global (%37, %81) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %82 = load_const (0x0000000000000010 = 16)
        64    %83 = iadd %75, %82 (0x10)
                    @store_global (%43, %83) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %84 = load_const (0x0000000000000014 = 20)
        64    %85 = iadd %84 (0x14), %75
                    @store_global (%44, %85) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %86 = load_const (0x0000000000000018 = 24)
        64    %87 = iadd %86 (0x18), %75
                    @store_global (%45, %87) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %88 = load_const (0x000000000000001c = 28)
        64    %89 = iadd %88 (0x1c), %75
                    @store_global (%46, %89) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %90 = load_const (0x0000000000000020 = 32)
        64    %91 = iadd %75, %90 (0x20)
                    @store_global (%53, %91) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %92 = load_const (0x0000000000000024 = 36)
        64    %93 = iadd %92 (0x24), %75
                    @store_global (%54, %93) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %94 = load_const (0x0000000000000028 = 40)
        64    %95 = iadd %94 (0x28), %75
                    @store_global (%55, %95) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        64    %96 = load_const (0x000000000000002c = 44)
        64    %97 = iadd %96 (0x2c), %75
                    @store_global (%56, %97) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const MAT4COL_NOPERSP: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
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
const PSIZ_NOPERSP: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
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
const PSIZ_VS_OUTPUTS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none float16_t vs_out_tmp#0
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#1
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
    32     %9 = load_const (0x00000000 = 0.000000)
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
    32    %26 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%26, %25) (wrmask=xyzw, access=none)
    32    %27 = deref_var &gl_PointSize (shader_out mediump float)
    32    %28 = load_const (0x00000000 = 0.000000)
    16    %29 = f2f16 %7
    16    %30 = load_const (0x3c00 = 1.000000)
    16    %31 = fmax %29, %30 (1.000000)
    32    %32 = deref_var &vs_out_tmp#0 (function_temp float16_t)
                @store_deref (%32, %31) (wrmask=x, access=none)
    32    %33 = deref_var &v (shader_out mediump vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = deref_var &vs_out_tmp#1 (function_temp vec4)
                @store_deref (%35, %5) (wrmask=xyzw, access=none)
    32    %36 = @load_shader_output_pan
    32    %37 = load_const (0x00000001)
    32    %38 = iand %36, %37 (0x1)
    32    %39 = load_const (0x00000000)
    1     %40 = ine %38, %39 (0x0)
                // succs: b1 b2
    if %40 {
        block b1:   // preds: b0
        32    %41 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %42 = @load_deref (%41) (access=none)
        32    %43 = @load_idvs_output_buf_index_pan
        32    %44 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %45 = @lea_buf_pan (%44 (0x3d000000), %43)
        64    %46 = pack_64_2x32 %45
        64    %47 = load_const (0x0000000000000000)
        64    %48 = iadd %46, %47 (0x0)
                    @store_global (%42, %48) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %49 = load_const (0x00000002)
    32    %50 = iand %36, %49 (0x2)
    32    %51 = load_const (0x00000000)
    1     %52 = ine %50, %51 (0x0)
                // succs: b4 b5
    if %52 {
        block b4:   // preds: b3
        32    %53 = deref_var &vs_out_tmp#0 (function_temp float16_t)
        16    %54 = @load_deref (%53) (access=none)
        32    %55 = @load_idvs_output_buf_index_pan
        32    %56 = load_const (0x00000004)
        32    %57 = iadd %55, %56 (0x4)
        32    %58 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %59 = @lea_buf_pan (%58 (0x3d000000), %57)
        64    %60 = pack_64_2x32 %59
        64    %61 = load_const (0x0000000000000000)
        64    %62 = iadd %60, %61 (0x0)
                    @store_global_psiz_pan (%54, %62) (wrmask=x, access=istream-pan)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %63 = load_const (0x00000004)
    32    %64 = iand %36, %63 (0x4)
    32    %65 = load_const (0x00000000)
    1     %66 = ine %64, %65 (0x0)
                // succs: b7 b8
    if %66 {
        block b7:   // preds: b6
        32    %67 = deref_var &vs_out_tmp#1 (function_temp vec4)
        32x4  %68 = @load_deref (%67) (access=none)
        32    %69 = @load_idvs_output_buf_index_pan
        32    %70 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %71 = @lea_buf_pan (%70 (0x3d000000), %69)
        64    %72 = pack_64_2x32 %71
        64    %73 = load_const (0x0000000000000000)
        64    %74 = iadd %72, %73 (0x0)
                    @store_global (%68, %74) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:  // preds: b7 b8, succs: b10
    block b10:
}
";
const FVG_NOPERSP: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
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
const FVG_VS_OUTPUTS: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none uvec4 vs_out_tmp#0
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
    32    %21 = load_const (0x00000000 = 0.000000)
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
    32    %39 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%39, %38) (wrmask=xyzw, access=none)
    32    %40 = fmul %2.x, %6 (2.000000)
    32    %41 = fadd %40, %12 (-1.000000)
    32    %42 = deref_var &ftcoord (shader_out highp vec4)
    32    %43 = load_const (0x00000000 = 0.000000)
    32x4  %44 = vec4 %41, %2.y, %5.x, %5.y
    32    %45 = deref_var &vs_out_tmp#0 (function_temp uvec4)
                @store_deref (%45, %44) (wrmask=xyzw, access=none)
    32    %46 = @load_shader_output_pan
    32    %47 = load_const (0x00000001)
    32    %48 = iand %46, %47 (0x1)
    32    %49 = load_const (0x00000000)
    1     %50 = ine %48, %49 (0x0)
                // succs: b1 b2
    if %50 {
        block b1:   // preds: b0
        32    %51 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %52 = @load_deref (%51) (access=none)
        32    %53 = @load_idvs_output_buf_index_pan
        32    %54 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %55 = @lea_buf_pan (%54 (0x3d000000), %53)
        64    %56 = pack_64_2x32 %55
        64    %57 = load_const (0x0000000000000000)
        64    %58 = iadd %56, %57 (0x0)
                    @store_global (%52, %58) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %59 = load_const (0x00000004)
    32    %60 = iand %46, %59 (0x4)
    32    %61 = load_const (0x00000000)
    1     %62 = ine %60, %61 (0x0)
                // succs: b4 b5
    if %62 {
        block b4:   // preds: b3
        32    %63 = deref_var &vs_out_tmp#0 (function_temp uvec4)
        32x4  %64 = @load_deref (%63) (access=none)
        32    %65 = @load_idvs_output_buf_index_pan
        32    %66 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %67 = @lea_buf_pan (%66 (0x3d000000), %65)
        64    %68 = pack_64_2x32 %67
        64    %69 = load_const (0x0000000000000000)
        64    %70 = iadd %68, %69 (0x0)
                    @store_global (%64, %70) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const SUM3_NOPERSP: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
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
const SUM3_VS_OUTPUTS: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#0
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#1
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp#2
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
    32    %13 = load_const (0x00000000 = 0.000000)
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
    32    %30 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%30, %29) (wrmask=xyzw, access=none)
    32    %31 = deref_var &v_c (shader_out mediump vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_var &vs_out_tmp#0 (function_temp vec4)
                @store_deref (%33, %5) (wrmask=xyzw, access=none)
    32    %34 = deref_var &v_d (shader_out mediump vec4)
    32    %35 = load_const (0x00000000 = 0.000000)
    32    %36 = deref_var &vs_out_tmp#1 (function_temp vec4)
                @store_deref (%36, %8) (wrmask=xyzw, access=none)
    32    %37 = deref_var &v_e (shader_out mediump vec4)
    32    %38 = load_const (0x00000000 = 0.000000)
    32    %39 = deref_var &vs_out_tmp#2 (function_temp vec4)
                @store_deref (%39, %11) (wrmask=xyzw, access=none)
    32    %40 = @load_shader_output_pan
    32    %41 = load_const (0x00000001)
    32    %42 = iand %40, %41 (0x1)
    32    %43 = load_const (0x00000000)
    1     %44 = ine %42, %43 (0x0)
                // succs: b1 b2
    if %44 {
        block b1:   // preds: b0
        32    %45 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %46 = @load_deref (%45) (access=none)
        32    %47 = @load_idvs_output_buf_index_pan
        32    %48 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %49 = @lea_buf_pan (%48 (0x3d000000), %47)
        64    %50 = pack_64_2x32 %49
        64    %51 = load_const (0x0000000000000000)
        64    %52 = iadd %50, %51 (0x0)
                    @store_global (%46, %52) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %53 = load_const (0x00000004)
    32    %54 = iand %40, %53 (0x4)
    32    %55 = load_const (0x00000000)
    1     %56 = ine %54, %55 (0x0)
                // succs: b4 b5
    if %56 {
        block b4:   // preds: b3
        32    %57 = deref_var &vs_out_tmp#0 (function_temp vec4)
        32x4  %58 = @load_deref (%57) (access=none)
        32    %59 = @load_idvs_output_buf_index_pan
        32    %60 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %61 = @lea_buf_pan (%60 (0x3d000000), %59)
        64    %62 = pack_64_2x32 %61
        64    %63 = load_const (0x0000000000000000)
        64    %64 = iadd %62, %63 (0x0)
                    @store_global (%58, %64) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
        32    %65 = deref_var &vs_out_tmp#1 (function_temp vec4)
        32x4  %66 = @load_deref (%65) (access=none)
        32    %67 = @load_idvs_output_buf_index_pan
        32    %68 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %69 = @lea_buf_pan (%68 (0x3d000000), %67)
        64    %70 = pack_64_2x32 %69
        64    %71 = load_const (0x0000000000000010 = 16)
        64    %72 = iadd %70, %71 (0x10)
                    @store_global (%66, %72) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
        32    %73 = deref_var &vs_out_tmp#2 (function_temp vec4)
        32x4  %74 = @load_deref (%73) (access=none)
        32    %75 = @load_idvs_output_buf_index_pan
        32    %76 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %77 = @lea_buf_pan (%76 (0x3d000000), %75)
        64    %78 = pack_64_2x32 %77
        64    %79 = load_const (0x0000000000000020 = 32)
        64    %80 = iadd %78, %79 (0x20)
                    @store_global (%74, %80) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const MAT4COL_MEM_IN: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000020 = 32)
    32x4   %4 = @load_ubo (%2 (0x0), %3 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %5 = fmul %4.x, %1.x
    32     %6 = fmul %4.y, %1.x
    32     %7 = fmul %4.z, %1.x
    32     %8 = fmul %4.w, %1.x
    32x4   %9 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %10 = fadd %5, %9.x
    32    %11 = fadd %6, %9.x
    32    %12 = fadd %7, %9.x
    32    %13 = fadd %8, %9.x
    32x4  %14 = vec4 %10, %11, %12, %13
    32x3  %15 = @load_viewport_scale
    32x3  %16 = @load_viewport_offset
    32    %17 = mov %14.w
    32    %18 = frcp %17
    32    %19 = load_const (0x47000000 = 32768.000000)
    32    %20 = load_const (0xc7000000 = -32768.000000)
    32    %21 = fmax %18, %20 (-32768.000000)
    32    %22 = fmin %21, %19 (32768.000000)
    32x3  %23 = mov %14.xyz
    32x3  %24 = fmul %23, %22.xxx
    32x3  %25 = fmul %24, %15
    32x3  %26 = fadd %25, %16
    32    %27 = mov %26.z
    32    %28 = mov %26.y
    32    %29 = mov %26.x
    32x4  %30 = vec4 %29, %28, %27, %22
    32    %31 = @load_shader_output_pan
    32    %32 = load_const (0x00000001)
    32    %33 = iand %31, %32 (0x1)
    32    %34 = load_const (0x00000000)
    1     %35 = ine %33, %34 (0x0)
                // succs: b1 b2
    if %35 {
        block b1:   // preds: b0
        32x4  %36 = mov %30
        32    %37 = @load_idvs_output_buf_index_pan
        32    %38 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %39 = @lea_buf_pan (%38 (0x3d000000), %37)
        64    %40 = pack_64_2x32 %39
        64    %41 = load_const (0x0000000000000000)
        64    %42 = iadd %40, %41 (0x0)
                    @store_global (%36, %42) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
const MAT4COL_MEM: &str = r"decl_var uniform INTERP_MODE_NONE none highp mat4 m (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[4] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32     %2 = load_const (0x00000000)
    32     %3 = load_const (0x00000020 = 32)
    32     %4 = @load_ubo (%2 (0x0), %3 (0x20)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %5 = load_const (0x00000004)
    32     %6 = iadd %3 (0x20), %5 (0x4)
    32     %7 = @load_ubo (%2 (0x0), %6) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32     %8 = load_const (0x00000008)
    32     %9 = iadd %3 (0x20), %8 (0x8)
    32    %10 = @load_ubo (%2 (0x0), %9) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %11 = load_const (0x0000000c = 12)
    32    %12 = iadd %3 (0x20), %11 (0xc)
    32    %13 = @load_ubo (%2 (0x0), %12) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32x4  %14 = vec4 %4, %7, %10, %13
    32    %15 = fmul %14.x, %1.x
    32    %16 = fmul %14.y, %1.x
    32    %17 = fmul %14.z, %1.x
    32    %18 = fmul %14.w, %1.x
    32    %19 = @load_ubo (%2 (0x0), %2 (0x0)) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %20 = load_const (0x00000004)
    32    %21 = iadd %2 (0x0), %20 (0x4)
    32    %22 = @load_ubo (%2 (0x0), %21) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %23 = load_const (0x00000008)
    32    %24 = iadd %2 (0x0), %23 (0x8)
    32    %25 = @load_ubo (%2 (0x0), %24) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32    %26 = load_const (0x0000000c = 12)
    32    %27 = iadd %2 (0x0), %26 (0xc)
    32    %28 = @load_ubo (%2 (0x0), %27) (access=none, align_mul=4, align_offset=0, range_base=0, range=64)
    32x4  %29 = vec4 %19, %22, %25, %28
    32    %30 = fadd %15, %29.x
    32    %31 = fadd %16, %29.x
    32    %32 = fadd %17, %29.x
    32    %33 = fadd %18, %29.x
    32x4  %34 = vec4 %30, %31, %32, %33
    32x3  %35 = @load_viewport_scale
    32x3  %36 = @load_viewport_offset
    32    %37 = mov %34.w
    32    %38 = frcp %37
    32    %39 = load_const (0x47000000 = 32768.000000)
    32    %40 = load_const (0xc7000000 = -32768.000000)
    32    %41 = fmax %38, %40 (-32768.000000)
    32    %42 = fmin %41, %39 (32768.000000)
    32x3  %43 = mov %34.xyz
    32x3  %44 = fmul %43, %42.xxx
    32x3  %45 = fmul %44, %35
    32x3  %46 = fadd %45, %36
    32    %47 = mov %46.z
    32    %48 = mov %46.y
    32    %49 = mov %46.x
    32x4  %50 = vec4 %49, %48, %47, %42
    32    %51 = @load_shader_output_pan
    32    %52 = load_const (0x00000001)
    32    %53 = iand %51, %52 (0x1)
    32    %54 = load_const (0x00000000)
    1     %55 = ine %53, %54 (0x0)
                // succs: b1 b2
    if %55 {
        block b1:   // preds: b0
        32x4  %56 = mov %50
        32    %57 = @load_idvs_output_buf_index_pan
        32    %58 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %59 = @lea_buf_pan (%58 (0x3d000000), %57)
        64    %60 = pack_64_2x32 %59
        64    %61 = load_const (0x0000000000000000)
        64    %62 = iadd %60, %61 (0x0)
        32    %63 = mov %56.x
        32    %64 = mov %63
                    @store_global (%64, %62) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %65 = mov %56.y
        32    %66 = mov %65
        64    %67 = load_const (0x0000000000000004)
        64    %68 = iadd %62, %67 (0x4)
                    @store_global (%66, %68) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %69 = mov %56.z
        32    %70 = mov %69
        64    %71 = load_const (0x0000000000000008)
        64    %72 = iadd %62, %71 (0x8)
                    @store_global (%70, %72) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %73 = mov %56.w
        32    %74 = mov %73
        64    %75 = load_const (0x000000000000000c = 12)
        64    %76 = iadd %62, %75 (0xc)
                    @store_global (%74, %76) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
const PSIZ_MEM_IN: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %4 = load_const (0x3f800000 = 1.000000)
    32     %5 = fadd %3.y, %4 (1.000000)
    32x3   %6 = @load_viewport_scale
    32x3   %7 = @load_viewport_offset
    32     %8 = mov %1.w
    32     %9 = frcp %8
    32    %10 = load_const (0x47000000 = 32768.000000)
    32    %11 = load_const (0xc7000000 = -32768.000000)
    32    %12 = fmax %9, %11 (-32768.000000)
    32    %13 = fmin %12, %10 (32768.000000)
    32x3  %14 = mov %1.xyz
    32x3  %15 = fmul %14, %13.xxx
    32x3  %16 = fmul %15, %6
    32x3  %17 = fadd %16, %7
    32    %18 = mov %17.z
    32    %19 = mov %17.y
    32    %20 = mov %17.x
    32x4  %21 = vec4 %20, %19, %18, %13
    16    %22 = f2f16 %5
    16    %23 = load_const (0x3c00 = 1.000000)
    16    %24 = fmax %22, %23 (1.000000)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32x4  %30 = mov %21
        32    %31 = @load_idvs_output_buf_index_pan
        32    %32 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %33 = @lea_buf_pan (%32 (0x3d000000), %31)
        64    %34 = pack_64_2x32 %33
        64    %35 = load_const (0x0000000000000000)
        64    %36 = iadd %34, %35 (0x0)
                    @store_global (%30, %36) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %37 = load_const (0x00000002)
    32    %38 = iand %25, %37 (0x2)
    32    %39 = load_const (0x00000000)
    1     %40 = ine %38, %39 (0x0)
                // succs: b4 b5
    if %40 {
        block b4:   // preds: b3
        16    %41 = mov %24
        32    %42 = @load_idvs_output_buf_index_pan
        32    %43 = load_const (0x00000004)
        32    %44 = iadd %42, %43 (0x4)
        32    %45 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %46 = @lea_buf_pan (%45 (0x3d000000), %44)
        64    %47 = pack_64_2x32 %46
        64    %48 = load_const (0x0000000000000000)
        64    %49 = iadd %47, %48 (0x0)
                    @store_global_psiz_pan (%41, %49) (wrmask=x, access=istream-pan)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %50 = load_const (0x00000004)
    32    %51 = iand %25, %50 (0x4)
    32    %52 = load_const (0x00000000)
    1     %53 = ine %51, %52 (0x0)
                // succs: b7 b8
    if %53 {
        block b7:   // preds: b6
        32x4  %54 = mov %3
        32    %55 = @load_idvs_output_buf_index_pan
        32    %56 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %57 = @lea_buf_pan (%56 (0x3d000000), %55)
        64    %58 = pack_64_2x32 %57
        64    %59 = load_const (0x0000000000000000)
        64    %60 = iadd %58, %59 (0x0)
                    @store_global (%54, %60) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:  // preds: b7 b8, succs: b10
    block b10:
}
";
const PSIZ_MEM: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 2, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // p
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // d
    32     %4 = load_const (0x3f800000 = 1.000000)
    32     %5 = fadd %3.y, %4 (1.000000)
    32x3   %6 = @load_viewport_scale
    32x3   %7 = @load_viewport_offset
    32     %8 = mov %1.w
    32     %9 = frcp %8
    32    %10 = load_const (0x47000000 = 32768.000000)
    32    %11 = load_const (0xc7000000 = -32768.000000)
    32    %12 = fmax %9, %11 (-32768.000000)
    32    %13 = fmin %12, %10 (32768.000000)
    32x3  %14 = mov %1.xyz
    32x3  %15 = fmul %14, %13.xxx
    32x3  %16 = fmul %15, %6
    32x3  %17 = fadd %16, %7
    32    %18 = mov %17.z
    32    %19 = mov %17.y
    32    %20 = mov %17.x
    32x4  %21 = vec4 %20, %19, %18, %13
    16    %22 = f2f16 %5
    16    %23 = load_const (0x3c00 = 1.000000)
    16    %24 = fmax %22, %23 (1.000000)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32x4  %30 = mov %21
        32    %31 = @load_idvs_output_buf_index_pan
        32    %32 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %33 = @lea_buf_pan (%32 (0x3d000000), %31)
        64    %34 = pack_64_2x32 %33
        64    %35 = load_const (0x0000000000000000)
        64    %36 = iadd %34, %35 (0x0)
        32    %37 = mov %30.x
        32    %38 = mov %37
                    @store_global (%38, %36) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %39 = mov %30.y
        32    %40 = mov %39
        64    %41 = load_const (0x0000000000000004)
        64    %42 = iadd %36, %41 (0x4)
                    @store_global (%40, %42) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %43 = mov %30.z
        32    %44 = mov %43
        64    %45 = load_const (0x0000000000000008)
        64    %46 = iadd %36, %45 (0x8)
                    @store_global (%44, %46) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %47 = mov %30.w
        32    %48 = mov %47
        64    %49 = load_const (0x000000000000000c = 12)
        64    %50 = iadd %36, %49 (0xc)
                    @store_global (%48, %50) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %51 = load_const (0x00000002)
    32    %52 = iand %25, %51 (0x2)
    32    %53 = load_const (0x00000000)
    1     %54 = ine %52, %53 (0x0)
                // succs: b4 b5
    if %54 {
        block b4:   // preds: b3
        16    %55 = mov %24
        32    %56 = @load_idvs_output_buf_index_pan
        32    %57 = load_const (0x00000004)
        32    %58 = iadd %56, %57 (0x4)
        32    %59 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %60 = @lea_buf_pan (%59 (0x3d000000), %58)
        64    %61 = pack_64_2x32 %60
        64    %62 = load_const (0x0000000000000000)
        64    %63 = iadd %61, %62 (0x0)
                    @store_global_psiz_pan (%55, %63) (wrmask=x, access=istream-pan)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:   // preds: b4 b5
    32    %64 = load_const (0x00000004)
    32    %65 = iand %25, %64 (0x4)
    32    %66 = load_const (0x00000000)
    1     %67 = ine %65, %66 (0x0)
                // succs: b7 b8
    if %67 {
        block b7:   // preds: b6
        32x4  %68 = mov %3
        32    %69 = @load_idvs_output_buf_index_pan
        32    %70 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %71 = @lea_buf_pan (%70 (0x3d000000), %69)
        64    %72 = pack_64_2x32 %71
        64    %73 = load_const (0x0000000000000000)
        64    %74 = iadd %72, %73 (0x0)
        32    %75 = mov %68.x
        32    %76 = mov %75
                    @store_global (%76, %74) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %77 = mov %68.y
        32    %78 = mov %77
        64    %79 = load_const (0x0000000000000004)
        64    %80 = iadd %74, %79 (0x4)
                    @store_global (%78, %80) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %81 = mov %68.z
        32    %82 = mov %81
        64    %83 = load_const (0x0000000000000008)
        64    %84 = iadd %74, %83 (0x8)
                    @store_global (%82, %84) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %85 = mov %68.w
        32    %86 = mov %85
        64    %87 = load_const (0x000000000000000c = 12)
        64    %88 = iadd %74, %87 (0xc)
                    @store_global (%86, %88) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b9
    } else {
        block b8:  // preds: b6, succs: b9
    }
    block b9:  // preds: b7 b8, succs: b10
    block b10:
}
";
const FVG_MEM_IN: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %4 = load_const (0x40000000 = 2.000000)
    32     %5 = fmul %4 (2.000000), %3.x
    32     %6 = load_const (0x00000000 = 0.000000)
    32x2   %7 = @load_ubo (%6 (0x0), %6 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32     %8 = frcp %7.x
    32     %9 = fmul %5, %8
    32    %10 = load_const (0xbf800000 = -1.000000)
    32    %11 = fadd %9, %10 (-1.000000)
    32    %12 = fmul %4 (2.000000), %3.y
    32    %13 = frcp %7.y
    32    %14 = fmul %12, %13
    32    %15 = fneg %14
    32    %16 = load_const (0x3f800000 = 1.000000)
    32    %17 = fadd %16 (1.000000), %15
    32x4  %18 = vec4 %11, %17, %6 (0x0), %16 (0x3f800000)
    32x3  %19 = @load_viewport_scale
    32x3  %20 = @load_viewport_offset
    32    %21 = mov %18.w
    32    %22 = frcp %21
    32    %23 = load_const (0x47000000 = 32768.000000)
    32    %24 = load_const (0xc7000000 = -32768.000000)
    32    %25 = fmax %22, %24 (-32768.000000)
    32    %26 = fmin %25, %23 (32768.000000)
    32x3  %27 = mov %18.xyz
    32x3  %28 = fmul %27, %26.xxx
    32x3  %29 = fmul %28, %19
    32x3  %30 = fadd %29, %20
    32    %31 = mov %30.z
    32    %32 = mov %30.y
    32    %33 = mov %30.x
    32x4  %34 = vec4 %33, %32, %31, %26
    32    %35 = fmul %1.x, %4 (2.000000)
    32    %36 = fadd %35, %10 (-1.000000)
    32x4  %37 = vec4 %36, %1.y, %3.x, %3.y
    32    %38 = @load_shader_output_pan
    32    %39 = load_const (0x00000001)
    32    %40 = iand %38, %39 (0x1)
    32    %41 = load_const (0x00000000)
    1     %42 = ine %40, %41 (0x0)
                // succs: b1 b2
    if %42 {
        block b1:   // preds: b0
        32x4  %43 = mov %34
        32    %44 = @load_idvs_output_buf_index_pan
        32    %45 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %46 = @lea_buf_pan (%45 (0x3d000000), %44)
        64    %47 = pack_64_2x32 %46
        64    %48 = load_const (0x0000000000000000)
        64    %49 = iadd %47, %48 (0x0)
                    @store_global (%43, %49) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %50 = load_const (0x00000004)
    32    %51 = iand %38, %50 (0x4)
    32    %52 = load_const (0x00000000)
    1     %53 = ine %51, %52 (0x0)
                // succs: b4 b5
    if %53 {
        block b4:   // preds: b3
        32x4  %54 = mov %37
        32    %55 = @load_idvs_output_buf_index_pan
        32    %56 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %57 = @lea_buf_pan (%56 (0x3d000000), %55)
        64    %58 = pack_64_2x32 %57
        64    %59 = load_const (0x0000000000000000)
        64    %60 = iadd %58, %59 (0x0)
                    @store_global (%54, %60) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const FVG_MEM: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 vertex (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 tcoord (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 ftcoord (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // tcoord
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // vertex
    32     %4 = load_const (0x40000000 = 2.000000)
    32     %5 = fmul %4 (2.000000), %3.x
    32     %6 = load_const (0x00000000 = 0.000000)
    32x2   %7 = @load_ubo (%6 (0x0), %6 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=8)
    32     %8 = frcp %7.x
    32     %9 = fmul %5, %8
    32    %10 = load_const (0xbf800000 = -1.000000)
    32    %11 = fadd %9, %10 (-1.000000)
    32    %12 = fmul %4 (2.000000), %3.y
    32    %13 = frcp %7.y
    32    %14 = fmul %12, %13
    32    %15 = fneg %14
    32    %16 = load_const (0x3f800000 = 1.000000)
    32    %17 = fadd %16 (1.000000), %15
    32x4  %18 = vec4 %11, %17, %6 (0x0), %16 (0x3f800000)
    32x3  %19 = @load_viewport_scale
    32x3  %20 = @load_viewport_offset
    32    %21 = mov %18.w
    32    %22 = frcp %21
    32    %23 = load_const (0x47000000 = 32768.000000)
    32    %24 = load_const (0xc7000000 = -32768.000000)
    32    %25 = fmax %22, %24 (-32768.000000)
    32    %26 = fmin %25, %23 (32768.000000)
    32x3  %27 = mov %18.xyz
    32x3  %28 = fmul %27, %26.xxx
    32x3  %29 = fmul %28, %19
    32x3  %30 = fadd %29, %20
    32    %31 = mov %30.z
    32    %32 = mov %30.y
    32    %33 = mov %30.x
    32x4  %34 = vec4 %33, %32, %31, %26
    32    %35 = fmul %1.x, %4 (2.000000)
    32    %36 = fadd %35, %10 (-1.000000)
    32x4  %37 = vec4 %36, %1.y, %3.x, %3.y
    32    %38 = @load_shader_output_pan
    32    %39 = load_const (0x00000001)
    32    %40 = iand %38, %39 (0x1)
    32    %41 = load_const (0x00000000)
    1     %42 = ine %40, %41 (0x0)
                // succs: b1 b2
    if %42 {
        block b1:   // preds: b0
        32x4  %43 = mov %34
        32    %44 = @load_idvs_output_buf_index_pan
        32    %45 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %46 = @lea_buf_pan (%45 (0x3d000000), %44)
        64    %47 = pack_64_2x32 %46
        64    %48 = load_const (0x0000000000000000)
        64    %49 = iadd %47, %48 (0x0)
        32    %50 = mov %43.x
        32    %51 = mov %50
                    @store_global (%51, %49) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %52 = mov %43.y
        32    %53 = mov %52
        64    %54 = load_const (0x0000000000000004)
        64    %55 = iadd %49, %54 (0x4)
                    @store_global (%53, %55) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %56 = mov %43.z
        32    %57 = mov %56
        64    %58 = load_const (0x0000000000000008)
        64    %59 = iadd %49, %58 (0x8)
                    @store_global (%57, %59) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %60 = mov %43.w
        32    %61 = mov %60
        64    %62 = load_const (0x000000000000000c = 12)
        64    %63 = iadd %49, %62 (0xc)
                    @store_global (%61, %63) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %64 = load_const (0x00000004)
    32    %65 = iand %38, %64 (0x4)
    32    %66 = load_const (0x00000000)
    1     %67 = ine %65, %66 (0x0)
                // succs: b4 b5
    if %67 {
        block b4:   // preds: b3
        32x4  %68 = mov %37
        32    %69 = @load_idvs_output_buf_index_pan
        32    %70 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %71 = @lea_buf_pan (%70 (0x3d000000), %69)
        64    %72 = pack_64_2x32 %71
        64    %73 = load_const (0x0000000000000000)
        64    %74 = iadd %72, %73 (0x0)
        32    %75 = mov %68.x
        32    %76 = mov %75
                    @store_global (%76, %74) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %77 = mov %68.y
        32    %78 = mov %77
        64    %79 = load_const (0x0000000000000004)
        64    %80 = iadd %74, %79 (0x4)
                    @store_global (%78, %80) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %81 = mov %68.z
        32    %82 = mov %81
        64    %83 = load_const (0x0000000000000008)
        64    %84 = iadd %74, %83 (0x8)
                    @store_global (%82, %84) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %85 = mov %68.w
        32    %86 = mov %85
        64    %87 = load_const (0x000000000000000c = 12)
        64    %88 = iadd %74, %87 (0xc)
                    @store_global (%86, %88) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const SUM3_MEM_IN: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000)
    32x4   %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32     %4 = load_const (0x00000000)
    32x4   %5 = @load_input (%4 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32     %6 = load_const (0x00000000)
    32x4   %7 = @load_input (%6 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32x3   %8 = @load_viewport_scale
    32x3   %9 = @load_viewport_offset
    32    %10 = mov %1.w
    32    %11 = frcp %10
    32    %12 = load_const (0x47000000 = 32768.000000)
    32    %13 = load_const (0xc7000000 = -32768.000000)
    32    %14 = fmax %11, %13 (-32768.000000)
    32    %15 = fmin %14, %12 (32768.000000)
    32x3  %16 = mov %1.xyz
    32x3  %17 = fmul %16, %15.xxx
    32x3  %18 = fmul %17, %8
    32x3  %19 = fadd %18, %9
    32    %20 = mov %19.z
    32    %21 = mov %19.y
    32    %22 = mov %19.x
    32x4  %23 = vec4 %22, %21, %20, %15
    32    %24 = @load_shader_output_pan
    32    %25 = load_const (0x00000001)
    32    %26 = iand %24, %25 (0x1)
    32    %27 = load_const (0x00000000)
    1     %28 = ine %26, %27 (0x0)
                // succs: b1 b2
    if %28 {
        block b1:   // preds: b0
        32x4  %29 = mov %23
        32    %30 = @load_idvs_output_buf_index_pan
        32    %31 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %32 = @lea_buf_pan (%31 (0x3d000000), %30)
        64    %33 = pack_64_2x32 %32
        64    %34 = load_const (0x0000000000000000)
        64    %35 = iadd %33, %34 (0x0)
                    @store_global (%29, %35) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:   // preds: b1 b2
    32    %36 = load_const (0x00000004)
    32    %37 = iand %24, %36 (0x4)
    32    %38 = load_const (0x00000000)
    1     %39 = ine %37, %38 (0x0)
                // succs: b4 b5
    if %39 {
        block b4:   // preds: b3
        32x4  %40 = mov %3
        32    %41 = @load_idvs_output_buf_index_pan
        32    %42 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %43 = @lea_buf_pan (%42 (0x3d000000), %41)
        64    %44 = pack_64_2x32 %43
        64    %45 = load_const (0x0000000000000000)
        64    %46 = iadd %44, %45 (0x0)
                    @store_global (%40, %46) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
        32x4  %47 = mov %5
        32    %48 = @load_idvs_output_buf_index_pan
        32    %49 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %50 = @lea_buf_pan (%49 (0x3d000000), %48)
        64    %51 = pack_64_2x32 %50
        64    %52 = load_const (0x0000000000000010 = 16)
        64    %53 = iadd %51, %52 (0x10)
                    @store_global (%47, %53) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
        32x4  %54 = mov %7
        32    %55 = @load_idvs_output_buf_index_pan
        32    %56 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %57 = @lea_buf_pan (%56 (0x3d000000), %55)
        64    %58 = pack_64_2x32 %57
        64    %59 = load_const (0x0000000000000020 = 32)
        64    %60 = iadd %58, %59 (0x20)
                    @store_global (%54, %60) (wrmask=xyzw, access=estream-pan, align_mul=4, align_offset=0)
                    // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const SUM3_MEM: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 2, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 3, 0)
impl main {
    block b0:    // preds:
    32      %0 = load_const (0x00000000)
    32x4    %1 = @load_input (%0 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32      %2 = load_const (0x00000000)
    32x4    %3 = @load_input (%2 (0x0)) (base=16777217, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_c
    32      %4 = load_const (0x00000000)
    32x4    %5 = @load_input (%4 (0x0)) (base=16777218, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC2 slots=1)  // a_d
    32      %6 = load_const (0x00000000)
    32x4    %7 = @load_input (%6 (0x0)) (base=16777219, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC3 slots=1)  // a_e
    32x3    %8 = @load_viewport_scale
    32x3    %9 = @load_viewport_offset
    32     %10 = mov %1.w
    32     %11 = frcp %10
    32     %12 = load_const (0x47000000 = 32768.000000)
    32     %13 = load_const (0xc7000000 = -32768.000000)
    32     %14 = fmax %11, %13 (-32768.000000)
    32     %15 = fmin %14, %12 (32768.000000)
    32x3   %16 = mov %1.xyz
    32x3   %17 = fmul %16, %15.xxx
    32x3   %18 = fmul %17, %8
    32x3   %19 = fadd %18, %9
    32     %20 = mov %19.z
    32     %21 = mov %19.y
    32     %22 = mov %19.x
    32x4   %23 = vec4 %22, %21, %20, %15
    32     %24 = @load_shader_output_pan
    32     %25 = load_const (0x00000001)
    32     %26 = iand %24, %25 (0x1)
    32     %27 = load_const (0x00000000)
    1      %28 = ine %26, %27 (0x0)
                 // succs: b1 b2
    if %28 {
        block b1:    // preds: b0
        32x4   %29 = mov %23
        32     %30 = @load_idvs_output_buf_index_pan
        32     %31 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %32 = @lea_buf_pan (%31 (0x3d000000), %30)
        64     %33 = pack_64_2x32 %32
        64     %34 = load_const (0x0000000000000000)
        64     %35 = iadd %33, %34 (0x0)
        32     %36 = mov %29.x
        32     %37 = mov %36
                     @store_global (%37, %35) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32     %38 = mov %29.y
        32     %39 = mov %38
        64     %40 = load_const (0x0000000000000004)
        64     %41 = iadd %35, %40 (0x4)
                     @store_global (%39, %41) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32     %42 = mov %29.z
        32     %43 = mov %42
        64     %44 = load_const (0x0000000000000008)
        64     %45 = iadd %35, %44 (0x8)
                     @store_global (%43, %45) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32     %46 = mov %29.w
        32     %47 = mov %46
        64     %48 = load_const (0x000000000000000c = 12)
        64     %49 = iadd %35, %48 (0xc)
                     @store_global (%47, %49) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                     // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:    // preds: b1 b2
    32     %50 = load_const (0x00000004)
    32     %51 = iand %24, %50 (0x4)
    32     %52 = load_const (0x00000000)
    1      %53 = ine %51, %52 (0x0)
                 // succs: b4 b5
    if %53 {
        block b4:    // preds: b3
        32x4   %54 = mov %3
        32     %55 = @load_idvs_output_buf_index_pan
        32     %56 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %57 = @lea_buf_pan (%56 (0x3d000000), %55)
        64     %58 = pack_64_2x32 %57
        64     %59 = load_const (0x0000000000000000)
        64     %60 = iadd %58, %59 (0x0)
        32     %61 = mov %54.x
        32     %62 = mov %61
                     @store_global (%62, %60) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %63 = mov %54.y
        32     %64 = mov %63
        64     %65 = load_const (0x0000000000000004)
        64     %66 = iadd %60, %65 (0x4)
                     @store_global (%64, %66) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %67 = mov %54.z
        32     %68 = mov %67
        64     %69 = load_const (0x0000000000000008)
        64     %70 = iadd %60, %69 (0x8)
                     @store_global (%68, %70) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %71 = mov %54.w
        32     %72 = mov %71
        64     %73 = load_const (0x000000000000000c = 12)
        64     %74 = iadd %60, %73 (0xc)
                     @store_global (%72, %74) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32x4   %75 = mov %5
        32     %76 = @load_idvs_output_buf_index_pan
        32     %77 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %78 = @lea_buf_pan (%77 (0x3d000000), %76)
        64     %79 = pack_64_2x32 %78
        64     %80 = load_const (0x0000000000000010 = 16)
        64     %81 = iadd %79, %80 (0x10)
        32     %82 = mov %75.x
        32     %83 = mov %82
                     @store_global (%83, %81) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %84 = mov %75.y
        32     %85 = mov %84
        64     %86 = load_const (0x0000000000000004)
        64     %87 = iadd %81, %86 (0x4)
                     @store_global (%85, %87) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %88 = mov %75.z
        32     %89 = mov %88
        64     %90 = load_const (0x0000000000000008)
        64     %91 = iadd %81, %90 (0x8)
                     @store_global (%89, %91) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32     %92 = mov %75.w
        32     %93 = mov %92
        64     %94 = load_const (0x000000000000000c = 12)
        64     %95 = iadd %81, %94 (0xc)
                     @store_global (%93, %95) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32x4   %96 = mov %7
        32     %97 = @load_idvs_output_buf_index_pan
        32     %98 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2   %99 = @lea_buf_pan (%98 (0x3d000000), %97)
        64    %100 = pack_64_2x32 %99
        64    %101 = load_const (0x0000000000000020 = 32)
        64    %102 = iadd %100, %101 (0x20)
        32    %103 = mov %96.x
        32    %104 = mov %103
                     @store_global (%104, %102) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %105 = mov %96.y
        32    %106 = mov %105
        64    %107 = load_const (0x0000000000000004)
        64    %108 = iadd %102, %107 (0x4)
                     @store_global (%106, %108) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %109 = mov %96.z
        32    %110 = mov %109
        64    %111 = load_const (0x0000000000000008)
        64    %112 = iadd %102, %111 (0x8)
                     @store_global (%110, %112) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
        32    %113 = mov %96.w
        32    %114 = mov %113
        64    %115 = load_const (0x000000000000000c = 12)
        64    %116 = iadd %102, %115 (0xc)
                     @store_global (%114, %116) (wrmask=x, access=estream-pan, align_mul=4, align_offset=0)
                     // succs: b6
    } else {
        block b5:  // preds: b3, succs: b6
    }
    block b6:  // preds: b4 b5, succs: b7
    block b7:
}
";
const MAT4COL_GLSL: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp mat4 m (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000002 = 0.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &m (uniform highp mat4)
    32     %4 = deref_array &(*%3)[2] (uniform highp vec4)  // &m[2]
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &a_position (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fmul %5, %7.xxxx
    32     %9 = deref_array &(*%3)[0] (uniform highp vec4)  // &m[0]
    32x4  %10 = @load_deref (%9) (access=none)
    32x4  %11 = fadd %8, %10.xxxx
                @store_deref (%2, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
const MAT4COL_TEMPS: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp mat4 m (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000002 = 0.000000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32     %2 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32     %3 = deref_var &m (uniform highp mat4)
    32     %4 = deref_array &(*%3)[2] (uniform highp vec4)  // &m[2]
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &a_position (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32x4   %8 = fmul %5, %7.xxxx
    32     %9 = deref_array &(*%3)[0] (uniform highp vec4)  // &m[0]
    32x4  %10 = @load_deref (%9) (access=none)
    32x4  %11 = fadd %8, %10.xxxx
                @store_deref (%2, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %14 = @load_deref (%12) (access=none)
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
const PSIZ_GLSL: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = load_const (0x3f800000 = 1.000000)
    32    %1 = deref_var &gl_Position (shader_out highp vec4)
    32    %2 = deref_var &p (shader_in highp vec4)
    32x4  %3 = @load_deref (%2) (access=none)
               @store_deref (%1, %3) (wrmask=xyzw, access=none)
    32    %4 = deref_var &v (shader_out mediump vec4)
    32    %5 = deref_var &d (shader_in highp vec4)
    32x4  %6 = @load_deref (%5) (access=none)
               @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32    %7 = deref_var &gl_PointSize (shader_out mediump float)
    32    %8 = fadd %6.y, %0 (1.000000)
               @store_deref (%7, %8) (wrmask=x, access=none)
               // succs: b1
    block b1:
}
";
const PSIZ_TEMPS: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 p (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 d (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump float gl_PointSize (VARYING_SLOT_PSIZ.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none mediump float out@gl_PointSize-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@v-temp
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f800000 = 1.000000)
    32     %1 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32     %2 = deref_var &p (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
                @store_deref (%1, %3) (wrmask=xyzw, access=none)
    32     %4 = deref_var &out@v-temp (shader_temp mediump vec4)
    32     %5 = deref_var &d (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &out@gl_PointSize-temp (shader_temp mediump float)
    32     %8 = fadd %6.y, %0 (1.000000)
                @store_deref (%7, %8) (wrmask=x, access=none)
    32     %9 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %11 = @load_deref (%9) (access=none)
                @store_deref (%10, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &out@gl_PointSize-temp (shader_temp mediump float)
    32    %13 = deref_var &gl_PointSize (shader_out mediump float)
    32    %14 = @load_deref (%12) (access=none)
                @store_deref (%13, %14) (wrmask=x, access=none)
    32    %15 = deref_var &out@v-temp (shader_temp mediump vec4)
    32    %16 = deref_var &v (shader_out mediump vec4)
    32x4  %17 = @load_deref (%15) (access=none)
                @store_deref (%16, %17) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
const FVG_GLSL: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 vertex (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 tcoord (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 ftcoord (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 fpos (VARYING_SLOT_VAR1.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = deref_var &ftcoord (shader_out highp vec2)
    32     %4 = deref_var &tcoord (shader_in highp vec2)
    32x2   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xy, access=none)
    32     %6 = deref_var &fpos (shader_out highp vec2)
    32     %7 = deref_var &vertex (shader_in highp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xy, access=none)
    32     %9 = fmul %1 (2.000000), %8.x
    32    %10 = deref_var &viewSize (uniform highp vec2)
    32x2  %11 = @load_deref (%10) (access=none)
    32    %12 = frcp %11.x
    32    %13 = fmul %9, %12
    32    %14 = load_const (0xbf800000 = -1.000000)
    32    %15 = fadd %13, %14 (-1.000000)
    32    %16 = fmul %1 (2.000000), %8.y
    32    %17 = frcp %11.y
    32    %18 = fmul %16, %17
    32    %19 = fneg %18
    32    %20 = fadd %2 (1.000000), %19
    32    %21 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %22 = vec4 %15, %20, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
                @store_deref (%21, %22) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
const FVG_TEMPS: &str = r"decl_var uniform INTERP_MODE_NONE none highp vec2 viewSize (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 vertex (VERT_ATTRIB_GENERIC0.xy, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec2 tcoord (VERT_ATTRIB_GENERIC1.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 ftcoord (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec2 fpos (VARYING_SLOT_VAR0.zw, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none highp vec2 out@ftcoord-temp
decl_var  INTERP_MODE_NONE none highp vec2 out@fpos-temp
impl main {
    block b0:   // preds:
    32x2   %0 = load_const (0x00000000, 0x3f800000) = (0.000000, 1.000000)
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = deref_var &out@ftcoord-temp (shader_temp highp vec2)
    32     %4 = deref_var &tcoord (shader_in highp vec2)
    32x2   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xy, access=none)
    32     %6 = deref_var &out@fpos-temp (shader_temp highp vec2)
    32     %7 = deref_var &vertex (shader_in highp vec2)
    32x2   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xy, access=none)
    32     %9 = fmul %1 (2.000000), %8.x
    32    %10 = deref_var &viewSize (uniform highp vec2)
    32x2  %11 = @load_deref (%10) (access=none)
    32    %12 = frcp %11.x
    32    %13 = fmul %9, %12
    32    %14 = load_const (0xbf800000 = -1.000000)
    32    %15 = fadd %13, %14 (-1.000000)
    32    %16 = fmul %1 (2.000000), %8.y
    32    %17 = frcp %11.y
    32    %18 = fmul %16, %17
    32    %19 = fneg %18
    32    %20 = fadd %2 (1.000000), %19
    32    %21 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32x4  %22 = vec4 %15, %20, %0 (0x0, 0x3f800000).x, %0 (0x0, 0x3f800000).y
                @store_deref (%21, %22) (wrmask=xyzw, access=none)
    32    %23 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %24 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %25 = @load_deref (%23) (access=none)
                @store_deref (%24, %25) (wrmask=xyzw, access=none)
    32    %26 = deref_var &out@ftcoord-temp (shader_temp highp vec2)
    32    %27 = deref_var &ftcoord (shader_out highp vec2)
    32x2  %28 = @load_deref (%26) (access=none)
                @store_deref (%27, %28) (wrmask=xy, access=none)
    32    %29 = deref_var &out@fpos-temp (shader_temp highp vec2)
    32    %30 = deref_var &fpos (shader_out highp vec2)
    32x2  %31 = @load_deref (%29) (access=none)
                @store_deref (%30, %31) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";
const SUM3_GLSL: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &v_c (shader_out mediump vec4)
    32     %4 = deref_var &a_c (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &v_d (shader_out mediump vec4)
    32     %7 = deref_var &a_d (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &v_e (shader_out mediump vec4)
    32    %10 = deref_var &a_e (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
const SUM3_TEMPS: &str = r"decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4[8] gl_TextureMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixInverseTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ProjectionMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewMatrixTranspose (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mat4 gl_ModelViewProjectionMatrix (~0, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_c (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_d (VERT_ATTRIB_GENERIC2.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_e (VERT_ATTRIB_GENERIC3.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_c (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_d (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_e (VARYING_SLOT_VAR2.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none highp vec4 out@gl_Position-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@v_c-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@v_d-temp
decl_var  INTERP_MODE_NONE none mediump vec4 out@v_e-temp
impl main {
    block b0:   // preds:
    32     %0 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32     %1 = deref_var &a_pos (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
                @store_deref (%0, %2) (wrmask=xyzw, access=none)
    32     %3 = deref_var &out@v_c-temp (shader_temp mediump vec4)
    32     %4 = deref_var &a_c (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
                @store_deref (%3, %5) (wrmask=xyzw, access=none)
    32     %6 = deref_var &out@v_d-temp (shader_temp mediump vec4)
    32     %7 = deref_var &a_d (shader_in highp vec4)
    32x4   %8 = @load_deref (%7) (access=none)
                @store_deref (%6, %8) (wrmask=xyzw, access=none)
    32     %9 = deref_var &out@v_e-temp (shader_temp mediump vec4)
    32    %10 = deref_var &a_e (shader_in highp vec4)
    32x4  %11 = @load_deref (%10) (access=none)
                @store_deref (%9, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &out@gl_Position-temp (shader_temp highp vec4)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
    32x4  %14 = @load_deref (%12) (access=none)
                @store_deref (%13, %14) (wrmask=xyzw, access=none)
    32    %15 = deref_var &out@v_c-temp (shader_temp mediump vec4)
    32    %16 = deref_var &v_c (shader_out mediump vec4)
    32x4  %17 = @load_deref (%15) (access=none)
                @store_deref (%16, %17) (wrmask=xyzw, access=none)
    32    %18 = deref_var &out@v_d-temp (shader_temp mediump vec4)
    32    %19 = deref_var &v_d (shader_out mediump vec4)
    32x4  %20 = @load_deref (%18) (access=none)
                @store_deref (%19, %20) (wrmask=xyzw, access=none)
    32    %21 = deref_var &out@v_e-temp (shader_temp mediump vec4)
    32    %22 = deref_var &v_e (shader_out mediump vec4)
    32x4  %23 = @load_deref (%21) (access=none)
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

/// An array output (deqp_audit_o_fragdata_valid_dynamic_index, fragment
/// shader: `gl_FragData[int(v_index)] = v_color`): its temporary is an
/// array, the element store goes to it, and the copy at the end is split
/// per element by `nir_split_var_copies` and `nir_lower_var_copies`.
/// Before: Mesa's print before `nir_lower_io_vars_to_temporaries` with
/// the input declarations of the next print (the reader needs them) and
/// the uniform declarations left out; after: the print after
/// `nir_lower_var_copies`, its uniform declarations left out.
#[test]
fn an_array_output_is_copied_per_element() {
    const BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float v_index (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4[8] gl_FragData (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    block b0:  // preds:
    32    %0 = deref_var &v_index (shader_in mediump float)
    32    %1 = @load_deref (%0) (access=none)
    32    %2 = f2i32 %1
    32    %3 = deref_var &gl_FragData (shader_out mediump vec4[8])
    32    %4 = deref_array &(*%3)[%2] (shader_out mediump vec4)  // &gl_FragData[%2]
    32    %5 = deref_var &v_color (shader_in mediump vec4)
    32x4  %6 = @load_deref (%5) (access=none)
               @store_deref (%4, %6) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
";
    const AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 v_color (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float v_index (VARYING_SLOT_VAR1.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4[8] gl_FragData (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var  INTERP_MODE_NONE none mediump vec4[8] out@gl_FragData-temp
decl_function main () (entrypoint)

impl main {
    block b0:   // preds:
    32     %0 = deref_var &v_index (shader_in mediump float)
    32     %1 = @load_deref (%0) (access=none)
    32     %2 = f2i32 %1
    32     %3 = deref_var &out@gl_FragData-temp (shader_temp mediump vec4[8])
    32     %4 = deref_array &(*%3)[%2] (shader_temp mediump vec4)  // &out@gl_FragData-temp[%2]
    32     %5 = deref_var &v_color (shader_in mediump vec4)
    32x4   %6 = @load_deref (%5) (access=none)
                @store_deref (%4, %6) (wrmask=xyzw, access=none)
    32     %7 = deref_var &out@gl_FragData-temp (shader_temp mediump vec4[8])
    32     %8 = deref_var &gl_FragData (shader_out mediump vec4[8])
    32     %9 = load_const (0x00000000 = 0.000000)
    32    %10 = deref_array &(*%7)[0] (shader_temp mediump vec4)  // &out@gl_FragData-temp[0]
    32    %11 = load_const (0x00000000 = 0.000000)
    32    %12 = deref_array &(*%8)[0] (shader_out mediump vec4)  // &gl_FragData[0]
    32x4  %13 = @load_deref (%10) (access=none)
                @store_deref (%12, %13) (wrmask=xyzw, access=none)
    32    %14 = load_const (0x00000001 = 0.000000)
    32    %15 = deref_array &(*%7)[1] (shader_temp mediump vec4)  // &out@gl_FragData-temp[1]
    32    %16 = load_const (0x00000001 = 0.000000)
    32    %17 = deref_array &(*%8)[1] (shader_out mediump vec4)  // &gl_FragData[1]
    32x4  %18 = @load_deref (%15) (access=none)
                @store_deref (%17, %18) (wrmask=xyzw, access=none)
    32    %19 = load_const (0x00000002 = 0.000000)
    32    %20 = deref_array &(*%7)[2] (shader_temp mediump vec4)  // &out@gl_FragData-temp[2]
    32    %21 = load_const (0x00000002 = 0.000000)
    32    %22 = deref_array &(*%8)[2] (shader_out mediump vec4)  // &gl_FragData[2]
    32x4  %23 = @load_deref (%20) (access=none)
                @store_deref (%22, %23) (wrmask=xyzw, access=none)
    32    %24 = load_const (0x00000003 = 0.000000)
    32    %25 = deref_array &(*%7)[3] (shader_temp mediump vec4)  // &out@gl_FragData-temp[3]
    32    %26 = load_const (0x00000003 = 0.000000)
    32    %27 = deref_array &(*%8)[3] (shader_out mediump vec4)  // &gl_FragData[3]
    32x4  %28 = @load_deref (%25) (access=none)
                @store_deref (%27, %28) (wrmask=xyzw, access=none)
    32    %29 = load_const (0x00000004 = 0.000000)
    32    %30 = deref_array &(*%7)[4] (shader_temp mediump vec4)  // &out@gl_FragData-temp[4]
    32    %31 = load_const (0x00000004 = 0.000000)
    32    %32 = deref_array &(*%8)[4] (shader_out mediump vec4)  // &gl_FragData[4]
    32x4  %33 = @load_deref (%30) (access=none)
                @store_deref (%32, %33) (wrmask=xyzw, access=none)
    32    %34 = load_const (0x00000005 = 0.000000)
    32    %35 = deref_array &(*%7)[5] (shader_temp mediump vec4)  // &out@gl_FragData-temp[5]
    32    %36 = load_const (0x00000005 = 0.000000)
    32    %37 = deref_array &(*%8)[5] (shader_out mediump vec4)  // &gl_FragData[5]
    32x4  %38 = @load_deref (%35) (access=none)
                @store_deref (%37, %38) (wrmask=xyzw, access=none)
    32    %39 = load_const (0x00000006 = 0.000000)
    32    %40 = deref_array &(*%7)[6] (shader_temp mediump vec4)  // &out@gl_FragData-temp[6]
    32    %41 = load_const (0x00000006 = 0.000000)
    32    %42 = deref_array &(*%8)[6] (shader_out mediump vec4)  // &gl_FragData[6]
    32x4  %43 = @load_deref (%40) (access=none)
                @store_deref (%42, %43) (wrmask=xyzw, access=none)
    32    %44 = load_const (0x00000007 = 0.000000)
    32    %45 = deref_array &(*%7)[7] (shader_temp mediump vec4)  // &out@gl_FragData-temp[7]
    32    %46 = load_const (0x00000007 = 0.000000)
    32    %47 = deref_array &(*%8)[7] (shader_out mediump vec4)  // &gl_FragData[7]
    32x4  %48 = @load_deref (%45) (access=none)
                @store_deref (%47, %48) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    parse::check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_outputs_to_temporaries);
}
