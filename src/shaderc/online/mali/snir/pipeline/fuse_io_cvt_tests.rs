// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pan_nir_fuse_io_cvt` (fuse_io_cvt.rs).

extern crate std;
use super::super::{parse, Builder, Ix, NirIntrinsic, NirOp, Stage};
use super::fuse_io_cvt::fuse_io_cvt;
use super::guards_tests::with_shader;
use super::vs_tests::refused;

/// A 16-bit look-up whose every use is an `f2f32` becomes a 32-bit
/// one (`fuse_tex_instr`); the conversions stay for
/// nir_opt_algebraic. gm2_fclane_2 (fragment), Mesa's print before and
/// after `pan_nir_fuse_io_cvt`.
#[test]
fn a_look_up_takes_the_size_its_uses_convert_to() {
    parse::check(Stage::Fragment, FUSE_BEFORE, Some(FUSE_AFTER), &mut fuse_io_cvt);
}

const FUSE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D s1 (1, 1, 1)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR2 (VARYING_SLOT_VAR2.xy, 2, 0)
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
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000020 = 0.000000 = 32)
    32x2   %4 = @load_var_buf_pan (%3 (0x20), %0) (src_type=float32, io location=34 slots=1)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x4   %6 = @load_var_buf_pan (%5 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32x2   %7 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x2   %8 = vec2 %6.x, %6.y
    16x4   %9 = (float16)tex %7 (0x20001800, 0x0) (texture_handle), %8 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    32    %10 = f2f32 %9.x
    32    %11 = f2f32 %9.y
    32    %12 = f2f32 %9.z
    32    %13 = f2f32 %9.w
    32    %14 = fadd %2.w, %2.x
    32    %15 = fadd %4.x, %2.y
    32    %16 = fadd %4.y, %2.z
    32x2  %17 = load_const (0x20011801, 0x00000000) = (536942593, 0)
    32x2  %18 = vec2 %6.z, %6.w
    16x4  %19 = (float16)tex %17 (0x20011801, 0x0) (texture_handle), %18 (backend1), 67108865 (texture), 50331649 (sampler), backend_flags=0x20, 2D
    32    %20 = f2f32 %19.x
    32    %21 = f2f32 %19.y
    32    %22 = f2f32 %19.z
    32    %23 = fadd %14, %20
    32    %24 = fadd %15, %21
    32    %25 = fadd %16, %22
    32    %26 = fmul %23, %10
    32    %27 = fmul %24, %11
    32    %28 = fmul %25, %12
    32    %29 = fmul %2.x, %2.x
    32    %30 = load_const (0xbe99999a = -0.300000)
    32    %31 = fadd %13, %30 (-0.300000)
    32    %32 = fadd %31, %29
    16    %33 = f2fmp %26
    16    %34 = f2fmp %27
    16    %35 = f2fmp %28
    16    %36 = f2fmp %32
    32    %37 = @load_cumulative_coverage_pan
    32    %38 = @atest_pan (%37, %36)
    16x4  %39 = vec4 %33, %34, %35, %36
    64    %40 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%38, %40, %39) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
const FUSE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000020 = 0.000000 = 32)
    32x2   %4 = @load_var_buf_pan (%3 (0x20), %0) (src_type=float32, io location=34 slots=1)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x4   %6 = @load_var_buf_pan (%5 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32x2   %7 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x2   %8 = vec2 %6.x, %6.y
    32x4   %9 = (float32)tex %7 (0x20001800, 0x0) (texture_handle), %8 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    32    %10 = f2f32 %9.x
    32    %11 = f2f32 %9.y
    32    %12 = f2f32 %9.z
    32    %13 = f2f32 %9.w
    32    %14 = fadd %2.w, %2.x
    32    %15 = fadd %4.x, %2.y
    32    %16 = fadd %4.y, %2.z
    32x2  %17 = load_const (0x20011801, 0x00000000) = (536942593, 0)
    32x2  %18 = vec2 %6.z, %6.w
    32x4  %19 = (float32)tex %17 (0x20011801, 0x0) (texture_handle), %18 (backend1), 67108865 (texture), 50331649 (sampler), backend_flags=0x20, 2D
    32    %20 = f2f32 %19.x
    32    %21 = f2f32 %19.y
    32    %22 = f2f32 %19.z
    32    %23 = fadd %14, %20
    32    %24 = fadd %15, %21
    32    %25 = fadd %16, %22
    32    %26 = fmul %23, %10
    32    %27 = fmul %24, %11
    32    %28 = fmul %25, %12
    32    %29 = fmul %2.x, %2.x
    32    %30 = load_const (0xbe99999a = -0.300000)
    32    %31 = fadd %13, %30 (-0.300000)
    32    %32 = fadd %31, %29
    16    %33 = f2fmp %26
    16    %34 = f2fmp %27
    16    %35 = f2fmp %28
    16    %36 = f2fmp %32
    32    %37 = @load_cumulative_coverage_pan
    32    %38 = @atest_pan (%37, %36)
    16x4  %39 = vec4 %33, %34, %35, %36
    64    %40 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%38, %40, %39) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";

#[test]
fn a_mediump_varying_load_is_refused_by_the_fusion_when_every_use_converts_it() {
    let load = |b: &mut Builder| {
        let off = b.imm(32, 0).unwrap();
        let bary = b.intrinsic(NirIntrinsic::LoadBarycentricPixel, 0, 32, &[], &[]).unwrap();
        let io = super::super::IoSemantics { location: 32, num_slots: 1, medium_precision: true, ..Default::default() };
        b.intrinsic(NirIntrinsic::LoadVarBufPan, 4, 32, &[off, bary], &[Ix::Io(io)]).unwrap()
    };
    /* a use other than a conversion: uses_are_all_cvt is false
     * (pan_nir_fuse_io_cvt.c:30-39) */
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let v = load(&mut b);
        b.alu(NirOp::Fadd, &[v.into(), v.into()]).unwrap();
        assert_eq!(fuse_io_cvt(sh), Ok(false));
    });
    /* its only use an f2f16: Mesa loads at 16 bits */
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let v = load(&mut b);
        b.alu(NirOp::F2f16, &[v.into()]).unwrap();
        assert_eq!(
            fuse_io_cvt(sh).map(|_| ()),
            refused("pan_nir_fuse_io_cvt", "a mediump varying load whose every use converts it")
        );
    });
}

/// Arch 7's `LD_VAR`: a mediump `load_var_pan` whose every use is an
/// `f2f16` loads at 16 bits, its `dest_type` a 16-bit float
/// (`fuse_io_instr`, pan_nir_fuse_io_cvt.c:81-123); with another use it
/// stays.
#[test]
fn a_mediump_ld_var_load_takes_the_size_its_uses_convert_to() {
    let load = |b: &mut Builder| {
        let idx = b.imm(32, 0).unwrap();
        let bary = b.intrinsic(NirIntrinsic::LoadBarycentricPixel, 0, 32, &[], &[]).unwrap();
        let io = super::super::IoSemantics { location: 32, num_slots: 1, medium_precision: true, ..Default::default() };
        let f32 = super::super::AluType::FLOAT32.0 as i32;
        b.intrinsic(
            NirIntrinsic::LoadVarPan,
            4,
            32,
            &[idx, bary],
            &[Ix::Set(super::super::NirIndex::DestType, f32), Ix::Io(io)],
        )
        .unwrap()
    };
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let v = load(&mut b);
        b.alu(NirOp::Fadd, &[v.into(), v.into()]).unwrap();
        assert_eq!(fuse_io_cvt(sh), Ok(false));
    });
    with_shader(&mut |sh| {
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let v = load(&mut b);
        b.alu(NirOp::F2f16, &[v.into()]).unwrap();
        assert_eq!(fuse_io_cvt(sh), Ok(true));
        assert_eq!(sh.def(v).bits, 16);
        let i = sh.def_instr(v);
        assert_eq!(sh.index(i, super::super::NirIndex::DestType), Some(super::super::AluType::FLOAT16.0 as i32));
    });
}
