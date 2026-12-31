// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `bi_emit_alu` (bifrost_compile.c:2621-3300): one NIR ALU operation, by
//! its op and bit size, to the BIR Mesa selects for it. The selection is
//! plain: an fneg is `FABSNEG` and an FADD with a constant an FADD, and the
//! passes after it fold them (opt.rs), as in Mesa.
//!
//! Each row is one `case` of `bi_emit_alu`. The populations of tests.rs
//! draw every row of [`ROWS`] (`the_selection_rows_are_the_references`);
//! committed shim references selected through the shader NIR draw every
//! row of [`NIR_ROWS`], the rows only that selection makes
//! (snir/select_alu_tests.rs).

use super::bir::{clamp, Cmpf, Dest, Idx, Ins, Op, Prog, ResultType, Round, Src, Swz};
use super::select::alu as ins;
use super::MaliError;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alu {
    Fadd,
    Fmul,
    Ffma,
    Frcp,
    Fmax,
    Fmin,
    /// `f2f16`: the fp16 value in the low half.
    F2f16,
    /// `fneg` (`fmul(a, -1.0)`, nir_opt_algebraic.py:296): a source
    /// modifier of its ALU users, an `FADD.f32 a.neg, -0.0` for a store's.
    Fneg,
    Fabs,
    /// `vec2` of two 16-bit halves (`MKVEC.v2i16`).
    Vec2,
    /// `fsat` (`fmin(fmax(a, 0.0), 1.0)`, nir_opt_algebraic.py:1088),
    /// `fclamp_pos` (`fmax(a, 0.0)`) and `fsat_signed`
    /// (bifrost_nir_algebraic.py:34-36): `FCLAMP` with the clamp
    /// ([`super::bir::clamp`]).
    Fclamp(u8),
    /// `frsq`: half of `fsqrt` (`lower_fsqrt`: `frcp(frsq(a))`).
    Frsq,
    /// `ffloor` (`FROUND.rtn`); `ffract` is `fadd(a, fneg(ffloor(a)))`
    /// (`lower_ffract`, nir_opt_algebraic.py:546).
    Ffloor,
    /// `fceil` (`FROUND.rtp`).
    Fceil,
    /// `ftrunc` (`FROUND.rtz`): `i2f32(f2i32(a))` (nir_opt_algebraic.py:1250).
    Ftrunc,
    /// `flt_pan`, `fge_pan`, `feq_pan` (`pan_nir_lower_bool_to_bitsize`):
    /// a 32-bit 0 / ~0 mask (`FCMP.f32 .m1`). GLSL's `<=` is `fge` with
    /// its sources swapped (glsl_to_nir.cpp:2488).
    Fcmp(Cmpf),
    /// `ilt_pan` and the other integer compares, the same mask.
    Icmp(Cmpf),
    /// `b2f32`: `bcsel_pan(c, 1.0, 0.0)` (bifrost_nir_algebraic.py:127),
    /// `MUX.i32.int_zero 0.0, 1.0, c`, which folds into the compare's
    /// result type (`.f1`) when it is the compare's one use.
    B2f,
    /// `bcsel_pan(c, then, else)`: `MUX.i32.int_zero else, then, c`.
    Bcsel,
    /// `f2i32`: `F32_TO_S32.rtz`.
    F2i,
    /// `i2f32`: `S32_TO_F32`.
    I2f,
    /// `iadd` of two 32-bit integers.
    Iadd,
    /// `u2f32` of a 16-bit source (`U16_TO_F32`, bifrost_compile.c:3167-3176):
    /// a lane of the pixel position ([`super::nir::Kind::PixelCoord`]).
    U2f32,
    /// `u2u32` of a 16-bit source (`U16_TO_U32`, bifrost_compile.c:3216-3226):
    /// a vertex look-up's 8.8 level ([`super::nir::Kind::VsTex`]).
    U2u32,
    /// `f2f32` of a 16-bit source (`F16_TO_F32`, bifrost_compile.c's
    /// `nir_op_f2f32`): a mediump fragment shader's computed texture
    /// coordinate, which the look-up reads at fp32 (nir_fs.rs
    /// `TexCoord::Computed`, case121.expect.json).
    F2f32,
    /// `ishl` of a 32-bit integer by a constant (`LSHIFT_OR.i32 a, #0,
    /// shift`): the byte offset of a uniform array element read at a
    /// run-time index, `index << log2(element bytes)` (nir_lower_io's
    /// `index * stride`, `nir_lower_uniforms_to_ubo`'s `* 4`, folded by
    /// nir_opt_algebraic into one shift; [`super::nir::Kind::UniformIdx`]).
    Ishl,
    /// `cubeface_pan(x, y, z)`'s first lane, the largest absolute
    /// coordinate (`CUBEFACE1`; a cube look-up's `build_cube_coord2_face`,
    /// pan_nir_lower_tex.c:68-100, the intrinsic nir_intrinsics.py:1767).
    Cubeface1,
    /// `cubeface_pan(x, y, z)`'s second lane, the face index preshifted
    /// into bits 29-31 (`CUBEFACE2_V9`). An integer.
    Cubeface2,
    /// `cube_ssel_pan(z, x, face)`: the face's S coordinate (`CUBE_SSEL`).
    CubeSsel,
    /// `cube_tsel_pan(y, z, face)`: the face's T coordinate (`CUBE_TSEL`).
    CubeTsel,
    /// `bitfield_select(mask, b, c)`: `b`'s bits under the mask, `c`'s
    /// above it (`MUX.i32.bit`; `build_cube_desc`'s S word,
    /// pan_nir_lower_tex.c:103-128: `s` below bit 29, the face above). An
    /// integer.
    BitfieldSelect,
    /// `iand` of two 32-bit integers (`LSHIFT_AND.i32 a, b, #0`;
    /// `nir_copysign`'s two masks, atan's sign).
    Iand,
    /// `ior` of two 32-bit integers (`LSHIFT_OR.i32 a, b, #0`).
    Ior,
    /// `imax` and `imin` of two 32-bit signed integers (`CSEL.s32.gt a, b,
    /// a, b` and `.lt`, bifrost_compile.c:3061-3071): `isign`'s lowering,
    /// `imin(imax(a, -1), 1)` (nir_opt_algebraic.py:2812, `lower_isign`).
    Imax,
    Imin,
    /// `umax` and `umin` of two 32-bit unsigned integers (`CSEL.u32.gt a,
    /// b, a, b` and `.lt`, bifrost_compile.c:3061-3071). The vertex walk
    /// makes `umax` of Mesa's `iand(ieq(a, 0), ieq(b, 0))` ->
    /// `ieq(umax(a, b), 0)` (deqp_vs16ref_uapi_ivec3).
    Umax,
    Umin,
    /// `uadd_sat` of two 32-bit unsigned integers (`IADD.u32.saturate`,
    /// bifrost_compile.c:3323-3325).
    UaddSat,
    /// `iabs` of a 32-bit signed integer (`IABS.s32`).
    Iabs,
    /// `ushr` of a 32-bit integer by a constant (`RSHIFT_OR.i32 a, #0,
    /// shift`, the shift byte 0 of its source).
    Ushr,
    /// `imul` of two 32-bit integers (`IMUL.i32`).
    Imul,
    /// `i2i32` of a 16-bit boolean (`S16_TO_S32`, bifrost_compile.c:
    /// 3205-3211): the mask a 32-bit `bcsel_pan` reads when its condition
    /// is a 16-bit compare's (`pan_nir_lower_bool_to_bitsize`'s
    /// `resize_bool_alu_source`).
    I2i32,
    /// `f2i32` of a 16-bit source (`F16_TO_S32.rtz`, bifrost_compile.c:
    /// 3100): a mediump value's integer (case 72's `int(u_in.x)`, the
    /// half `u2.w0.h0`).
    F2i32,
    /// `inot` of a 32-bit boolean: GLSL's `!` on a run-time value. The
    /// walk folds it into its users (`inot(inot(a))`, `iand(a, a)`,
    /// `bcsel(inot(a), b, c)` as `bcsel(a, c, b)`, nir_opt_algebraic.py);
    /// one left for selection has no reference.
    Inot,
    /// `ishr` of a 32-bit integer (`ARSHIFT_OR.i32 a, #0, b.b0`,
    /// bifrost_compile.c:3053-3055): intuni_ishr's `v.x >> v.y`.
    Ishr,
    /// `u2f32(extract_u8(a, k))`, byte `k` of a word to fp32 (`U8_TO_F32
    /// a.bk`): what nir_opt_algebraic makes of `i2f32(iand(a, 0xff))` (`k`
    /// 0) and `i2f32(iand(ishr(a, 8k), 0xff))` (intuni_ishr's `float(s &
    /// 255)` and `float((s >> 8) & 255)`).
    U8f32(u8),
    /// `ixor` of two 32-bit integers (`LSHIFT_XOR.i32 a, b, #0`,
    /// bifrost_compile.c:3383-3385): `nir_lower_idiv`'s sign of a quotient.
    Ixor,
    /// `isub` (`ISUB.s32 a, b`, bifrost_compile.c:3355-3357).
    Isub,
    /// `ineg` (`ISUB.s32 0, a`, bifrost_compile.c:3351-3353).
    Ineg,
    /// `u2f32` of a 32-bit integer (`U32_TO_F32`, bifrost_compile.c:
    /// 3171-3172), where [`Alu::U2f32`] is of a 16-bit one.
    U2f,
    /// `f2u32` of an fp32 value (`F32_TO_U32.rtz`, bifrost_compile.c:
    /// 3137-3150).
    F2u,
    /// `extract_u8(a, k)`: byte `k` of a word, zero-extended (`U8_TO_U32
    /// a.bk`, bifrost_compile.c:2972-2980), which the passes after
    /// selection make one `U8_TO_F32` with a `u2f32` of it
    /// (`bi_fuse_small_int_to_f32`, opt.rs).
    Extract8(u8),
    /// `insert_u16(a, k)`: `a`'s low half put into half `k` of a zero word
    /// (bifrost_compile.c:3027-3037): `MKVEC.v2i16 #0.h0, a.h0` for half 1
    /// (half 0 is `U16_TO_U32 a.h0`, which no reference draws).
    Insert16(u8),
    /// `extract_u16(a, k)`: half `k` of a word, zero-extended (`U16_TO_U32
    /// a.hk`, bifrost_compile.c:3013-3025): `nir_lower_idiv`'s 32 x 32
    /// high product from 16-bit halves.
    Extract16(u8),
    /// `b2i32` of a 32-bit boolean (`MUX.i32.int_zero 0, 1, c`,
    /// bifrost_compile.c:3246-3251), which `bi_optimizer_result_type`
    /// folds into a compare it alone reads (`.i1`).
    B2i,
    /// An unsigned ordering of two 32-bit integers (`uge_pan`, `ult_pan`:
    /// `ICMP.u32` with `BI_RESULT_TYPE_M1`, bifrost_compile.c:3261-3265, the
    /// `_OR` form after `va_lower_isel`).
    Ucmp(Cmpf),
    /// `mov` of one 16-bit lane of a vector (a texel): the copy
    /// `nir_lower_phis_to_scalar` puts at the end of a side for a phi whose
    /// source is a lane of a vector (a phi source takes no swizzle), which
    /// copy propagation cannot fold. `bi_make_vec_to` of one 16-bit
    /// component is `MKVEC.v2i16 a.hN, #0` (bifrost_compile.c:836-848),
    /// which `bi_lower_mkvec_swz` makes `U16_TO_U32 a.hN` (opt.rs;
    /// cflow_148_texbranch.expect.json's `U16_TO_U32 r1, r1^.h0` after each
    /// look-up under an `if`).
    Mov,
    /// `fsin`, `fcos`, `flog2` of a mediump fragment shader's 16-bit lane,
    /// as `bi_lower_bit_size` leaves them (bifrost_nir.c:42-49):
    /// `f2f16(op(f2f32(a)))`, one 16-bit node that `bi_emit_alu`'s 32-bit
    /// expansion stands for at selection (nir_fs.rs `transc_rows`;
    /// docs/notes/mali-transcendentals.md). At 32 bits, the shader NIR's
    /// fp32 operation itself ([`NIR_ROWS`]).
    Fsin,
    Fcos,
    Flog2,
    /// `fexp2`: of a 16-bit lane as the three above (gm2_fsmisc_6's
    /// `F16_TO_F32`, `bi_fexp_32`, `FADD.f32 .h0`); of a varying's lane at
    /// fp32, its `f2fmp` gone at the link (`f2f32(f2fmp(a))` is `a`),
    /// paired by its narrowing (gm2_fsmisc_5; nir_fs.rs `exp2_rows`,
    /// docs/notes/mali-fs-arith.md). At 32 bits, as the three above.
    Fexp2,
    /// `fpow(a, #b)` of a mediump fragment lane and a constant exponent, as
    /// `bi_lower_bit_size` leaves it (`bi_fpow_32`: `bi_flog2_32` of `a`,
    /// then `bi_fexp_32` of `b` scaled by that log; gm2_fsarith_1).
    Fpow,
    /// `ldexp(a, e)` of an fp32 value and an integer (`LDEXP.f32`,
    /// bifrost_compile.c:2957-2960).
    Ldexp,
    /// `ddx` / `ddy` of one 16-bit lane of a mediump fragment shader (the
    /// fine form; `bi_emit_derivative`): `CLPER.i32.subgroup4.xor` of the
    /// lane's neighbour (lane ^ 1, lane ^ 2), `FADD.v2f16 n, a.neg`, then the
    /// sign fix `LSHIFT_XOR.v2i16` by the lane id's axis bit (X: `lane_id <<
    /// 15`; Y: `(lane_id & 2) << 14`). `ddy`'s operand is scaled by the
    /// y-flip `T.x` first (`nir_lower_wpos_ytransform`'s `lower_fddy`;
    /// nir_fs.rs `walk_nodes`). Case 138 deriv, fsarith_138_deriv.expect.json;
    /// docs/notes/mali-derivatives.md.
    Fddx,
    Fddy,
}

impl Alu {
    pub const fn arity(self) -> usize {
        match self {
            Alu::Frcp
            | Alu::F2f16
            | Alu::Fneg
            | Alu::Fabs
            | Alu::Fclamp(_)
            | Alu::Frsq
            | Alu::Ffloor
            | Alu::Fceil
            | Alu::Ftrunc
            | Alu::B2f
            | Alu::F2i
            | Alu::I2f
            | Alu::U2f32
            | Alu::U2u32
            | Alu::F2f32
            | Alu::Iabs
            | Alu::I2i32
            | Alu::F2i32
            | Alu::Inot
            | Alu::U8f32(_)
            | Alu::Ineg
            | Alu::U2f
            | Alu::F2u
            | Alu::Extract8(_)
            | Alu::Extract16(_)
            | Alu::Insert16(_)
            | Alu::Mov
            | Alu::B2i
            | Alu::Fsin
            | Alu::Fcos
            | Alu::Flog2
            | Alu::Fexp2
            | Alu::Fddx
            | Alu::Fddy => 1,
            Alu::Ffma
            | Alu::Bcsel
            | Alu::Cubeface1
            | Alu::Cubeface2
            | Alu::CubeSsel
            | Alu::CubeTsel
            | Alu::BitfieldSelect => 3,
            _ => 2,
        }
    }
    /// A texture intrinsic (`cubeface_pan`, `cube_ssel_pan`,
    /// `cube_tsel_pan`): not an ALU operation in NIR, so no constant fold
    /// and no algebraic rule touches it.
    pub(super) const fn is_intrinsic(self) -> bool {
        matches!(self, Alu::Cubeface1 | Alu::Cubeface2 | Alu::CubeSsel | Alu::CubeTsel)
    }
    /// The first two sources commute (`nir_op_info::algebraic_properties`).
    pub(super) const fn commutes(self) -> bool {
        match self {
            Alu::Fadd
            | Alu::Fmul
            | Alu::Ffma
            | Alu::Fmax
            | Alu::Fmin
            | Alu::Iadd
            | Alu::Iand
            | Alu::Ior
            | Alu::Imax
            | Alu::Imin
            | Alu::Umax
            | Alu::Umin
            | Alu::UaddSat
            | Alu::Imul
            | Alu::Ixor => true,
            Alu::Fcmp(c) | Alu::Icmp(c) => matches!(c, Cmpf::Eq | Cmpf::Ne),
            _ => false,
        }
    }
    /// The value is a 32-bit integer (a mask, a converted float, a sum):
    /// no float rule applies to it.
    pub const fn is_int(self) -> bool {
        matches!(
            self,
            Alu::Fcmp(_)
                | Alu::Icmp(_)
                | Alu::F2i
                | Alu::Iadd
                | Alu::U2u32
                | Alu::Ishl
                | Alu::Cubeface2
                | Alu::BitfieldSelect
                | Alu::Iand
                | Alu::Ior
                | Alu::Imax
                | Alu::Imin
                | Alu::Umax
                | Alu::Umin
                | Alu::UaddSat
                | Alu::Iabs
                | Alu::Ushr
                | Alu::Imul
                | Alu::I2i32
                | Alu::F2i32
                | Alu::Inot
                | Alu::Ishr
                | Alu::Ixor
                | Alu::Isub
                | Alu::Ineg
                | Alu::F2u
                | Alu::Extract8(_)
                | Alu::Extract16(_)
                | Alu::Insert16(_)
                | Alu::B2i
                | Alu::Ucmp(_)
        )
    }
}

/// `bi_negzero()`: the zero with `.neg`, the addend of `fmul`'s FMA.
const NEG_ZERO: Src = Src { neg: true, ..Src::of(Idx::Const(0)) };
/// `bi_zero()`: the `_OR` compares' third source.
const ZERO: Src = Src::of(Idx::Const(0));
/// `bi_imm_f32(1.0)`.
const ONE: Src = Src::of(Idx::Const(0x3f80_0000));
/// `bi_imm_f16(1.0)`: `bi_half(bi_imm_u32(0x3c00), false)`, the 16-bit
/// constant read as its low half.
const ONE_F16: Src = Src { swz: Swz::H00, ..Src::of(Idx::Const(0x3c00)) };

/// A NIR op at a bit size and width, as [`emit`] takes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Row {
    pub op: Alu,
    pub bits: u8,
    pub width: u8,
}

const fn row(op: Alu, bits: u8, width: u8) -> Row {
    Row { op, bits, width }
}

/// The rows [`emit`] selects, each with the `bi_emit_alu` case it is.
pub const ROWS: [(Row, &str); 105] = [
    (row(Alu::Fadd, 32, 1), "nir_op_fadd: FADD.f32"),
    (row(Alu::Fmul, 32, 1), "nir_op_fmul: FMA.f32 a, b, -0.0"),
    (row(Alu::Ffma, 32, 1), "nir_op_ffma: FMA.f32"),
    (row(Alu::Frcp, 32, 1), "nir_op_frcp: FRCP.f32"),
    (row(Alu::Fmax, 32, 1), "nir_op_fmax: FMAX.f32"),
    (row(Alu::Fmin, 32, 1), "nir_op_fmin: FMIN.f32"),
    (row(Alu::Fneg, 32, 1), "nir_op_fneg: FABSNEG.f32 a.neg"),
    (row(Alu::F2f16, 16, 1), "nir_op_f2f16 of a scalar: FADD.f32 a, -0.0 into the low half"),
    (row(Alu::Fmax, 16, 1), "nir_op_fmax: FMAX.v2f16"),
    (row(Alu::F2f16, 16, 2), "nir_op_f2f16 of two lanes: V2F32_TO_V2F16"),
    (row(Alu::Fadd, 16, 2), "nir_op_fadd: FADD.v2f16"),
    (row(Alu::Fmul, 16, 2), "nir_op_fmul: FMA.v2f16 a, b, -0.0"),
    (row(Alu::Ffma, 16, 2), "nir_op_ffma: FMA.v2f16"),
    (row(Alu::Fneg, 16, 2), "nir_op_fneg: FABSNEG.v2f16 a.neg"),
    (row(Alu::Fabs, 16, 2), "nir_op_fabs: FABSNEG.v2f16 a.abs"),
    (row(Alu::Vec2, 16, 2), "nir_op_vec2 of two 16-bit halves: MKVEC.v2i16"),
    /* the S4 rows (#31), one shim reference each (tools/mali/testdata/s4_*) */
    (row(Alu::Fabs, 32, 1), "nir_op_fabs: FABSNEG.f32 a.abs"),
    (row(Alu::Fclamp(clamp::ZERO_ONE), 32, 1), "nir_op_fsat: FCLAMP.f32 .clamp_0_1"),
    (row(Alu::Frsq, 32, 1), "nir_op_frsq: FRSQ.f32"),
    (row(Alu::Ffloor, 32, 1), "nir_op_ffloor: FROUND.f32.rtn"),
    (row(Alu::Fceil, 32, 1), "nir_op_fceil: FROUND.f32.rtp"),
    (row(Alu::Fcmp(Cmpf::Lt), 32, 1), "nir_op_flt_pan: FCMP.f32.lt.m1"),
    (row(Alu::Fcmp(Cmpf::Ge), 32, 1), "nir_op_fge_pan: FCMP.f32.ge.m1"),
    (row(Alu::Fcmp(Cmpf::Eq), 32, 1), "nir_op_feq_pan: FCMP.f32.eq.m1"),
    (row(Alu::Icmp(Cmpf::Lt), 32, 1), "nir_op_ilt_pan: ICMP.s32.lt.m1"),
    (row(Alu::B2f, 32, 1), "nir_op_b2f32 as bcsel_pan(c, 1.0, 0.0): MUX.i32.int_zero 0.0, 1.0, c"),
    (row(Alu::B2f, 16, 1), "nir_op_b2f16 as bcsel_pan(i2i16(c), 1.0, 0.0): MUX.v2i16.int_zero 0, 1.0, c.h00"),
    /* a bvec2's two lanes as floats (tools/mali/testdata/deqp_irindex_b2f16_pair:
     * the `MUX.v2i16` opt.rs folds into its compare, `FCMP_OR.v2f16.ne.f1`) */
    (row(Alu::B2f, 16, 2), "nir_op_b2f16 of two lanes as bcsel_pan(c, 1.0, 0.0): MUX.v2i16.int_zero 0, 1.0, c"),
    (row(Alu::Bcsel, 32, 1), "nir_op_bcsel_pan: MUX.i32.int_zero else, then, c"),
    (row(Alu::F2i, 32, 1), "nir_op_f2i32: F32_TO_S32.rtz"),
    (row(Alu::I2f, 32, 1), "nir_op_i2f32: S32_TO_F32"),
    (row(Alu::Iadd, 32, 1), "nir_op_iadd: IADD.s32"),
    /* gl_FragCoord's x and y (#31 S4, tools/mali/testdata/fvg_fill_gradient_*) */
    (row(Alu::U2f32, 32, 1), "nir_op_u2f32 of a 16-bit source: U16_TO_F32"),
    /* femtovg's scissor `max(d, 0.0)` (#31 S5, fvg_fill_color_nodiscard) */
    (row(Alu::Fclamp(clamp::ZERO_INF), 32, 1), "nir_op_fclamp_pos: FCLAMP.f32 .clamp_0_inf"),
    /* a vertex look-up's 8.8 level (#32, tools/mali/testdata/tex_vs_lod) */
    (row(Alu::Fclamp(clamp::M1_1), 32, 1), "nir_op_fsat_signed: FCLAMP.f32 .clamp_m1_1"),
    (row(Alu::F2i, 16, 1), "nir_op_f2i16 of a 32-bit source: F32_TO_S32.rtz"),
    (row(Alu::U2u32, 32, 1), "nir_op_u2u32 of a 16-bit source: U16_TO_U32"),
    /* femtovg's `texType == 1`, `glyphTextureType == 1` (#31 S5,
     * fvg_texture_copy_unclipped, fvg_fill_color_glyph_nodiscard) */
    (row(Alu::Icmp(Cmpf::Eq), 32, 1), "nir_op_ieq_pan: ICMP.i32.eq.m1, ICMP_OR.u32 after va_lower_isel"),
    /* a uniform array element read at a run-time index (#32 (b),
     * tools/mali/testdata/uniidx_d, uniidx_i): the byte offset */
    (row(Alu::Ishl, 32, 1), "nir_op_ishl: LSHIFT_OR.i32 a, #0, b.b0"),
    /* a vertex cube-map look-up's coordinate (#32 (c), tools/mali/testdata/
     * cube_vs: `build_cube_coord2_face` and `build_cube_desc`,
     * pan_nir_lower_tex.c:68-128, the intrinsics bifrost_compile.c:2109-2138) */
    (row(Alu::Cubeface1, 32, 1), "nir_intrinsic_cubeface_pan, lane 0: CUBEFACE1 x, y, z"),
    (row(Alu::Cubeface2, 32, 1), "nir_intrinsic_cubeface_pan, lane 1: CUBEFACE2_V9 x, y, z"),
    (row(Alu::CubeSsel, 32, 1), "nir_intrinsic_cube_ssel_pan: CUBE_SSEL z, x, face"),
    (row(Alu::CubeTsel, 32, 1), "nir_intrinsic_cube_tsel_pan: CUBE_TSEL y, z, face"),
    (row(Alu::BitfieldSelect, 32, 1), "nir_op_bitfield_select: MUX.i32.bit b, c, mask"),
    /* atan's sign, `nir_copysign` (#31 S4, fvg_fill_gradient_conic*) */
    (row(Alu::Iand, 32, 1), "nir_op_iand: LSHIFT_AND.i32 a, b, #0"),
    (row(Alu::Ior, 32, 1), "nir_op_ior: LSHIFT_OR.i32 a, b, #0"),
    /* a run-time index's store tree (case 80, other_80_matdyn word 8) */
    (row(Alu::Inot, 32, 1), "nir_op_inot: LSHIFT_OR.i32 #0, a.not, #0"),
    /* the sum of a mediump float array's elements, one lane each (case 108
     * A, tools/mali/testdata/case108_uniidx: `FADD.v2f16 r1, r1^.h00,
     * r2^.h00`) */
    (row(Alu::Fadd, 16, 1), "nir_op_fadd of one 16-bit lane: FADD.v2f16 a.h00, b.h00"),
    /* a mediump computed texture coordinate (case 121, tools/mali/testdata/
     * case121: `FMA.v2f16 r2, r1.h11, 0x38000000.h11, 0x0.neg`, then
     * `F16_TO_F32 r2, r2^.h0`) */
    (row(Alu::Fmul, 16, 1), "nir_op_fmul of one 16-bit lane: FMA.v2f16 a.hN, b.hN, -0.0"),
    (row(Alu::F2f32, 32, 1), "nir_op_f2f32 of a 16-bit source: F16_TO_F32"),
    /* a mediump discard's compare (tools/mali/testdata/alu_branchlane,
     * alu_branchquad: `DISCARD.f32.lt 0x38000000.h1, u2.w0.h1` once fused) */
    (row(Alu::Fcmp(Cmpf::Lt), 16, 1), "nir_op_flt_pan of one 16-bit lane: FCMP.v2f16.lt.m1 a.hN, b.hN"),
    /* a signed divide by a constant power of two, `imul(isign(a), ushr(iabs(a),
     * log2 b))` with `isign` lowered (gl_test's isamp, tools/mali/testdata/
     * fbload_isamp: `ivec2(gl_FragCoord.xy) / 32`) */
    (row(Alu::Imax, 32, 1), "nir_op_imax: CSEL.s32.gt a, b, a, b"),
    (row(Alu::Umax, 32, 1), "nir_op_umax: CSEL.u32.gt a, b, a, b"),
    (row(Alu::Imin, 32, 1), "nir_op_imin: CSEL.s32.lt a, b, a, b"),
    (row(Alu::Iabs, 32, 1), "nir_op_iabs: IABS.s32"),
    (row(Alu::Ushr, 32, 1), "nir_op_ushr: RSHIFT_OR.i32 a, #0, b.b0"),
    (row(Alu::Imul, 32, 1), "nir_op_imul: IMUL.i32"),
    /* a highp ES 1.00 shader's mediump arithmetic on gl_FragCoord
     * (tools/mali/testdata/fbload_predif_fs_coord, prec_82) */
    (row(Alu::I2i32, 32, 1), "nir_op_i2i32 of a 16-bit mask: S16_TO_S32"),
    (row(Alu::Bcsel, 16, 1), "nir_op_bcsel_pan of one 16-bit lane: MUX.v2i16.int_zero else, then, c.h00"),
    /* a flattened `if`'s select of two uniform lanes (tools/mali/testdata/
     * cflow_68_armselect: `MUX.v2i16 r1, u2.w0, u2.w1, r0.h00`) */
    (row(Alu::Bcsel, 16, 2), "nir_op_bcsel_pan of two 16-bit lanes: MUX.v2i16.int_zero else, then, c.h00"),
    (row(Alu::Ffloor, 16, 2), "nir_op_ffloor of two 16-bit lanes: FROUND.v2f16.rtn"),
    /* two lanes of a vector `ceil` that `nir_opt_vectorize` paired
     * (tools/mali/testdata/deqp_fclres_ceil_vec4_mp: `FROUND.v2f16.rtp r0,
     * r0^.h10`) */
    (row(Alu::Fceil, 16, 2), "nir_op_fceil of two 16-bit lanes: FROUND.v2f16.rtp"),
    /* a colour lane paired with a constant (tools/mali/testdata/texmore_2:
     * `FMA.v2f16 r1, r3^.h00, 0x38000000.h11, r1^.h00`) */
    (row(Alu::Ffma, 16, 1), "nir_op_ffma of one 16-bit lane: FMA.v2f16 a.hN, b.hN, c.hN"),
    /* a uniform's component negated beside a constant (case 75, tools/mali/
     * testdata/varyconst_75_immneg: `FADD.v2f16 r1, 0x3C000000.h11,
     * u2.w1.neg.h00`, the fneg a modifier of its reader) */
    (row(Alu::Fneg, 16, 1), "nir_op_fneg of one 16-bit lane: FABSNEG.v2f16 a.hN.neg"),
    /* a mediump value's integer (case 72, tools/mali/testdata/intbig_case72:
     * `F16_TO_S32.rtz r0, u2.w0.h0`) */
    (row(Alu::F2i32, 32, 1), "nir_op_f2i32 of a 16-bit source: F16_TO_S32.rtz"),
    /* an int uniform's shift, byte and sign (tools/mali/testdata/intuni_ishr:
     * `ARSHIFT_OR.i32 r0, u2.w0, r0^.b00, 0x0`, `U8_TO_F32 r1, r0.b0`,
     * `U8_TO_F32 r0, r0^.b1`) */
    (row(Alu::Ishr, 32, 1), "nir_op_ishr: ARSHIFT_OR.i32 a, #0, b.b0"),
    (row(Alu::U8f32(0), 32, 1), "nir_op_u2f32 of extract_u8(a, 0): U8_TO_F32 a.b0"),
    (row(Alu::U8f32(1), 32, 1), "nir_op_u2f32 of extract_u8(a, 1): U8_TO_F32 a.b1"),
    /* a mediump `<=` of integers (tools/mali/testdata/intloop_int_compare:
     * `ICMP_OR.s32.ge.m1 r3, r0, r1, 0x0`) */
    (row(Alu::Icmp(Cmpf::Ge), 32, 1), "nir_op_ige_pan: ICMP.s32.ge.m1"),
    /* integer division, `nir_lower_idiv` (case 79, tools/mali/testdata/
     * intbig_case79: `U32_TO_F32`, `FRCP.f32`, `F32_TO_U32.rtz`, the 16-bit
     * halves' products, `ICMP_OR.u32.ge`, `LSHIFT_XOR.i32`), and the
     * absolute value of one fp16 lane (`FADD.v2f16 r2, r4^.abs.h00`) */
    (row(Alu::Ixor, 32, 1), "nir_op_ixor: LSHIFT_XOR.i32 a, b, #0"),
    (row(Alu::Isub, 32, 1), "nir_op_isub: ISUB.s32"),
    (row(Alu::Ineg, 32, 1), "nir_op_ineg: ISUB.s32 0, a"),
    (row(Alu::U2f, 32, 1), "nir_op_u2f32 of a 32-bit source: U32_TO_F32"),
    (row(Alu::F2u, 32, 1), "nir_op_f2u32: F32_TO_U32.rtz"),
    (row(Alu::Extract16(0), 32, 1), "nir_op_extract_u16(a, 0): U16_TO_U32 a.h0"),
    (row(Alu::Extract16(1), 32, 1), "nir_op_extract_u16(a, 1): U16_TO_U32 a.h1"),
    (row(Alu::B2i, 32, 1), "nir_op_b2i32: MUX.i32.int_zero 0, 1, c"),
    (row(Alu::Ucmp(Cmpf::Ge), 32, 1), "nir_op_uge_pan: ICMP.u32.ge.m1"),
    (row(Alu::Fabs, 16, 1), "nir_op_fabs of one 16-bit lane: FABSNEG.v2f16 a.hN.abs"),
    /* `textureSize`'s null test of the descriptor's first half (case 42,
     * tools/mali/testdata/intbig_case42: `ICMP_OR.v2u16.eq.m1 r1, r2^.h00,
     * 0x0, 0x0`) */
    (row(Alu::Icmp(Cmpf::Eq), 16, 1), "nir_op_ieq_pan of one 16-bit lane: ICMP_OR.v2u16.eq.m1 a.h00, b"),
    /* the same test kept as a branch (`inot(ieq)` is `ine`; texmore_46's
     * array, texmore_48: `ICMP_OR.v2u16.ne.m1 r0, r0^.h00, 0x0, 0x0` then
     * `BRANCHZ.eq`) */
    (row(Alu::Icmp(Cmpf::Ne), 16, 1), "nir_op_ine_pan of one 16-bit lane: ICMP_OR.v2u16.ne.m1 a.h00, b"),
    /* a kept loop's `float(n)` of `int n = int(x)` (intloop_loop_exit) */
    (row(Alu::Ftrunc, 32, 1), "nir_op_ftrunc: FROUND.f32.rtz"),
    /* a mediump unrolled loop's ladder (tools/mali/testdata/cflow_71_deadloop:
     * `FROUND.v2f16.rtp r1, r0.h00`, `FMIN.v2f16 r1, r1^.h00, 0x48000000.h11`,
     * `FCMP_OR.v2f16.ge.m1 r3, u3.w0, r1.h00, 0x0` of one pass, `.lt` of two) */
    (row(Alu::Fceil, 16, 1), "nir_op_fceil of one 16-bit lane: FROUND.v2f16.rtp a.hN"),
    (row(Alu::Fmin, 16, 1), "nir_op_fmin of one 16-bit lane: FMIN.v2f16 a.hN, b.hN"),
    (row(Alu::Fcmp(Cmpf::Ge), 16, 1), "nir_op_fge_pan of one 16-bit lane: FCMP.v2f16.ge.m1 a.hN, b.hN"),
    (row(Alu::Fcmp(Cmpf::Lt), 16, 2), "nir_op_flt_pan of two 16-bit lanes: FCMP.v2f16.lt.m1"),
    /* a mediump `clamp(x, 0.0, 1.0)` (tools/mali/testdata/cflow_142_unibranch:
     * `FADD.v2f16.clamp_0_1 r2, r2^, r7^` of a pair, `r4^.h00, r6^.h11` of a
     * lane, the FCLAMP folded into its producer) */
    (row(Alu::Fclamp(clamp::ZERO_ONE), 16, 1), "nir_op_fsat of one 16-bit lane: FCLAMP.v2f16 .clamp_0_1"),
    (row(Alu::Fclamp(clamp::ZERO_ONE), 16, 2), "nir_op_fsat of two 16-bit lanes: FCLAMP.v2f16 .clamp_0_1"),
    /* a texel's copy for the phi at the join of an `if` Mesa keeps
     * (tools/mali/testdata/cflow_148_texbranch: `U16_TO_U32 r1, r1^.h0`
     * after each look-up under an `if`, the MKVEC lowered by opt.rs) */
    (row(Alu::Mov, 16, 1), "nir_op_mov of one 16-bit lane: MKVEC.v2i16 a.hN, #0 (bi_make_vec_to)"),
    /* `any` / `all` of mediump compares (tools/mali/testdata/intbool_76_boolany:
     * `LSHIFT_OR.v2i16 r3, r2.h11, 0x0.b00, r2`, `LSHIFT_AND.v2i16 r2,
     * r2^.h00, 0x0.b00, r4^` with `IADD.v2u16 r4, r1.h11, 0x0`) */
    (row(Alu::Ior, 16, 1), "nir_op_ior of one 16-bit lane: LSHIFT_OR.v2i16 a.hN, b, #0"),
    (row(Alu::Iand, 16, 1), "nir_op_iand of one 16-bit lane: LSHIFT_AND.v2i16 a.hN, b, #0"),
    /* `^^` of two mediump compares (tools/mali/testdata/deqp_intval_opfs_logical_xor:
     * `LSHIFT_XOR.v2i16 r0, r0^.h00, 0x0.b00, r1^`) */
    (row(Alu::Ixor, 16, 1), "nir_op_ixor of one 16-bit lane: LSHIFT_XOR.v2i16 a.hN, b, #0"),
    /* a mediump `dFdx` / `dFdy` of one lane (case 138 deriv, tools/mali/
     * testdata/fsarith_138_deriv: `CLPER.i32.subgroup4.xor r4, r0,
     * 0x1000000.b33`, `FADD.v2f16 r0, r4^, r0^.neg`, `LSHIFT_XOR.v2i16 r0,
     * lane_id.w0.h00, 0xF0E0D0C.b33, r0^`; Y with `0x3020100.b22`, the mask
     * `LSHIFT_AND.i32 r4, lane_id.w0, 0x0.b00, r4^` of the pushed 2 and
     * `0xF0E0D0C.b22`; docs/notes/mali-derivatives.md 1) */
    (row(Alu::Fddx, 16, 1), "ddx_fine of one 16-bit lane: CLPER.i32.xor a, #1; FADD.v2f16 n, a.neg; LSHIFT_XOR.v2i16 lane_id.h00, #15, d"),
    (row(Alu::Fddy, 16, 1), "ddy_fine of one 16-bit lane: CLPER.i32.xor a, #2; FADD.v2f16 n, a.neg; LSHIFT_XOR.v2i16 (lane_id & 2).h00, #14, d"),
    /* a mediump `normalize` and `length` (tools/mali/testdata/
     * fsvec_normalize_mediump, fsvec_length_mediump: `FRSQ.f16 r2,
     * r2^.h00`; `FRSQ.f16 r0, r0^.h00` then `FRCP.f16 r0, r0^.h00`) */
    (row(Alu::Frsq, 16, 1), "nir_op_frsq of one 16-bit lane: FRSQ.f16 a.hN"),
    (row(Alu::Frcp, 16, 1), "nir_op_frcp of one 16-bit lane: FRCP.f16 a.hN"),
    /* a mediump `fract` (tools/mali/testdata/fsvec_fract_mediump:
     * `FROUND.v2f16.rtn r1, r0.h00`) */
    (row(Alu::Ffloor, 16, 1), "nir_op_ffloor of one 16-bit lane: FROUND.v2f16.rtn a.hN"),
    /* a mediump `clamp(x, lo, hi)` of a pair (tools/mali/testdata/
     * gm2_fsmisc_3: `FMAX.v2f16 r0, r0^, 0x34000000.h11`, `FMIN.v2f16 r0,
     * r0^, u2.w0`) */
    (row(Alu::Fmax, 16, 2), "nir_op_fmax of two 16-bit lanes: FMAX.v2f16"),
    (row(Alu::Fmin, 16, 2), "nir_op_fmin of two 16-bit lanes: FMIN.v2f16"),
    /* a mediump `max(dot(N, L), 0.0)` (tools/mali/testdata/gm2_fsarith_1:
     * `FMA.v2f16.clamp_0_inf r1, r2.h00, r3^.h00, r1^.h00`, the FCLAMP
     * folded into its producer) */
    (row(Alu::Fclamp(clamp::ZERO_INF), 16, 1), "nir_op_fclamp_pos of one 16-bit lane: FCLAMP.v2f16 .clamp_0_inf"),
    /* a highp `pow(x, 100.0)` (tools/mali/testdata/gm2_fsarith_2:
     * `FREXPE.f32.log` .. `FMA_RSCALE.f32 r0, u11.w1, r0^, 0x0.neg, r2^`,
     * `F32_TO_S32`, `FEXP.f32`) */
    (row(Alu::Fpow, 32, 1), "nir_op_fpow: bi_flog2_32 of the base, bi_fexp_32 of the exponent by it"),
    /* a mediump `step(0.5, x)` of a pair (tools/mali/testdata/gm2_fsmisc_8:
     * `FCMP_OR.v2f16.ge.m1 r0, r0^, 0x38000000.h11, 0x0`) */
    (row(Alu::Fcmp(Cmpf::Ge), 16, 2), "nir_op_fge_pan of two 16-bit lanes: FCMP.v2f16.ge.m1"),
    /* a highp `!=` (tools/mali/testdata/deqp_misc_cmp_fne_hp:
     * `FCMP_OR.f32.ne.m1`; deqp_misc_cmp_ine0_hp: `ICMP_OR.u32.ne.m1`) */
    (row(Alu::Fcmp(Cmpf::Ne), 32, 1), "nir_op_fneu_pan: FCMP.f32.ne.m1"),
    (row(Alu::Icmp(Cmpf::Ne), 32, 1), "nir_op_ine_pan: ICMP.i32.ne.m1, ICMP_OR.u32 after va_lower_isel"),
    /* `!bvec4(v)` of mediump lanes (tools/mali/testdata/
     * deqp_fsint3_fn_arr_local_bool: `FCMP_OR.v2f16.ne.m1 r1, r1^, 0x0,
     * 0x0`, `LSHIFT_OR.v2i16 r1, 0x0, 0x0.b00, r1^.not`; the pair the other
     * way round moved first, `IADD.v2u16 r0, r0^.h10, 0x0`) */
    (row(Alu::Inot, 16, 2), "nir_op_inot of two 16-bit lanes: LSHIFT_OR.v2i16 #0, a.not, #0"),
];

/// The rows only the shader NIR selection makes (snir/select.rs): the
/// walks never draw them, so `the_selection_rows_are_the_references` does
/// not either. Each is checked against Mesa's words by a committed shim
/// reference that selects equal through the shader NIR and draws it
/// (snir/select_alu_tests.rs). Their bits in a set of rows follow
/// [`ROWS`]' ([`bit`]).
pub const NIR_ROWS: [(Row, &str); 23] = [
    /* mediump `==` and `!=` of floats, `bi_fcmp_to(b, 16, ..)` made
     * `FCMP_OR.v2f16` by va_lower_isel (tools/mali/testdata/
     * deqp_arith_op_angle_atan2_fs_mediump, deqp_ctrlflow_fs_vec_cond,
     * deqp_arith_other_storeoutput_fs_mediump) */
    (row(Alu::Fcmp(Cmpf::Eq), 16, 1), "nir_op_feq_pan of one 16-bit lane: FCMP.v2f16.eq.m1 a.hN, b.hN"),
    (row(Alu::Fcmp(Cmpf::Eq), 16, 2), "nir_op_feq_pan of two 16-bit lanes: FCMP.v2f16.eq.m1"),
    (row(Alu::Fcmp(Cmpf::Ne), 16, 1), "nir_op_fneu_pan of one 16-bit lane: FCMP.v2f16.ne.m1 a.hN, b.hN"),
    (row(Alu::Fcmp(Cmpf::Ne), 16, 2), "nir_op_fneu_pan of two 16-bit lanes: FCMP.v2f16.ne.m1"),
    /* mediump `==` and `!=` of a bvec4 (tools/mali/testdata/
     * deqp_intval4_bvec4_cmp_fs) */
    (row(Alu::Icmp(Cmpf::Eq), 16, 2), "nir_op_ieq_pan of two 16-bit lanes: ICMP_OR.v2u16.eq.m1"),
    (row(Alu::Icmp(Cmpf::Ne), 16, 2), "nir_op_ine_pan of two 16-bit lanes: ICMP_OR.v2u16.ne.m1"),
    /* the fp32 transcendentals, a highp shader's or a mediump lane's
     * widened by `bi_lower_bit_size` (tools/mali/testdata/alu_transc,
     * deqp_arith_op_angle_sin_fs_highp, deqp_arith_op_angle_cos_fs_highp,
     * deqp_arith_op_exponential_exp2_fs_highp,
     * deqp_arith_op_exponential_log2_fs_highp) */
    (row(Alu::Fsin, 32, 1), "nir_op_fsin: bi_lower_fsincos_32 (FSIN_TABLE.u6, FCOS_TABLE.u6, Taylor terms)"),
    (row(Alu::Fcos, 32, 1), "nir_op_fcos: bi_lower_fsincos_32 (FSIN_TABLE.u6, FCOS_TABLE.u6, Taylor terms)"),
    (row(Alu::Fexp2, 32, 1), "nir_op_fexp2: bi_fexp_32 of the operand by 1.0"),
    (row(Alu::Flog2, 32, 1), "nir_op_flog2: bi_flog2_32"),
    /* a saturating unsigned add (tools/mali/testdata/fsarith_int_div_es300) */
    (row(Alu::UaddSat, 32, 1), "nir_op_uadd_sat: IADD.u32.saturate"),
    /* an unsigned `<` (tools/mali/testdata/intuni_ifelse_uint) */
    (row(Alu::Ucmp(Cmpf::Lt), 32, 1), "nir_op_ult_pan: ICMP.u32.lt.m1"),
    /* a byte of a word, read as a float (tools/mali/testdata/intuni_gcops,
     * intuni_uops: `U8_TO_F32 r0, r0^.b0` once fused) */
    (row(Alu::Extract8(0), 32, 1), "nir_op_extract_u8(a, 0): U8_TO_U32 a.b0"),
    (row(Alu::Extract8(1), 32, 1), "nir_op_extract_u8(a, 1): U8_TO_U32 a.b1"),
    /* an unsigned `min` and a half moved up (tools/mali/testdata/intuni_uops:
     * `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`) */
    (row(Alu::Umin, 32, 1), "nir_op_umin: CSEL.u32.lt a, b, a, b"),
    (row(Alu::Insert16(1), 32, 1), "nir_op_insert_u16(a, 1): MKVEC.v2i16 #0.h0, a.h0"),
    /* `ldexp` of a constant by an int uniform (tools/mali/testdata/
     * deqp_intval3_rsg_exp76_fs: `LDEXP.f32 r2, 0x3F800000, u2.w0`) */
    (row(Alu::Ldexp, 32, 1), "nir_op_ldexp: LDEXP.f32"),
    /* a mediump `max(v, 0.0)` of a pair (tools/mali/testdata/gm2_nonfin_3) */
    (row(Alu::Fclamp(clamp::ZERO_INF), 16, 2), "nir_op_fclamp_pos of two 16-bit lanes: FCLAMP.v2f16 .clamp_0_inf"),
    /* a mediump `atan` of a vector: `nir_atan`'s `copysign` of a 16-bit
     * pair, the sign bits and the magnitude's ANDed out and ORed
     * (tools/mali/testdata/deqp_fsarx_at_atan_vec2: `LSHIFT_AND.v2i16 r2,
     * r2^, 0x0.b00, u5.w1`, `LSHIFT_OR.v2i16 r0, r2^, 0x0.b00, r0^`) */
    (row(Alu::Iand, 16, 2), "nir_op_iand of two 16-bit lanes: LSHIFT_AND.v2i16 a, b, #0"),
    (row(Alu::Ior, 16, 2), "nir_op_ior of two 16-bit lanes: LSHIFT_OR.v2i16 a, b, #0"),
    /* `!c` of one mediump compare read as an int (tools/mali/testdata/
     * deqp_snir_selmisc_inot16: `LSHIFT_OR.v2i16 r0, 0x0, 0x0.b00,
     * r0^.not`) */
    (row(Alu::Inot, 16, 1), "nir_op_inot of one 16-bit lane: LSHIFT_OR.v2i16 #0, a.not, #0"),
    /* a mediump `clamp(v, -1.0, 1.0)` (tools/mali/testdata/snir_clamp/one_m:
     * `FADD.v2f16.clamp_m1_1 r0, r0^.h00, u2.w0.h00`, and neg_m of a pair:
     * `V2F32_TO_V2F16.clamp_m1_1`; tests/mali_snir_clamp.rs) */
    (row(Alu::Fclamp(clamp::M1_1), 16, 1), "nir_op_fsat_signed of one 16-bit lane: FCLAMP.v2f16 .clamp_m1_1"),
    (row(Alu::Fclamp(clamp::M1_1), 16, 2), "nir_op_fsat_signed of two 16-bit lanes: FCLAMP.v2f16 .clamp_m1_1"),
];

/* a set of rows is one `u128` ([`bit`]) */
const _: () = assert!(ROWS.len() + NIR_ROWS.len() <= 128);

/// A source of a one-lane 16-bit operation: its lane's half in both
/// (`bi_alu_src_index` replicates the lane read): the high half kept where
/// the caller selects it (a uniform's odd component, `u2.w0.h11`), else
/// the low half.
fn lone(s: Src) -> Src {
    s.swz(if s.swz == Swz::H11 { Swz::H11 } else { Swz::H00 })
}

/// `bi_byte(s1, 0)`, the count of a 32-bit shift (bifrost_compile.c:
/// 3047-3055: `ishl`, `ushr` and `ishr` alike). A uniform's word takes no
/// byte lane: the count is moved to a register first (intuni_ishr.expect.json:
/// `MOV.i32 r0, u2.w1`, then `ARSHIFT_OR.i32 r0, u2.w0, r0^.b00, 0x0`). A
/// constant is left whole: its byte lane is va_lower_constants' (fau.rs: the
/// table's byte, moved to a register when the instruction's two FAU words are
/// taken; intbool_199_vsc: `ARSHIFT_OR.i32 r2, r2, 0x1000000.b33, 0x0`).
fn shift_count(p: &mut Prog<'_>, s: Src) -> Result<Src, MaliError> {
    Ok(match s.idx {
        Idx::Const(_) => s,
        Idx::Ubo { .. } => Src::ssa(ins(p, Op::MovI32, &[s])?).swz(Swz::B0),
        _ => s.swz(Swz::B0),
    })
}

/// `bi_flog2_32(dst, x)` (bifrost_compile.c:2499-2505) of the fp32 value
/// `x`: `FREXPE.f32.log`, `S32_TO_F32`, `FADD_LSCALE.f32 -1.0, x`,
/// `FLOGD.f32`, then `FMA.f32 flogd, add, exponent`, in the call order
/// (fsarith_77_transc words 23-27).
pub fn flog2(p: &mut Prog<'_>, x: Src) -> Result<u16, MaliError> {
    let e = Src::ssa(ins(p, Op::FrexpeF32 { log: true }, &[x])?);
    let ef = Src::ssa(ins(p, Op::S32ToF32, &[e])?);
    let add = Src::ssa(ins(p, Op::FaddLscaleF32, &[Src { neg: true, ..ONE }, x])?);
    let d = Src::ssa(ins(p, Op::FlogdF32, &[x])?);
    ins(p, Op::FmaF32, &[d, add, ef])
}

/// `bi_fexp_32(dst, x, log2_base)` (bifrost_compile.c:2450-2460) of the
/// fp32 value `x`, `log2_base` 1.0 for `exp2` and `log2(a)` for `pow(a,
/// x)`: the scale `FMA_RSCALE.f32 x, log2_base, -0.0, 24` (times 2^24),
/// its fixed point `F32_TO_S32` (no `.rtz`, `BI_ROUND_NONE`), then `FEXP.f32
/// fixed, scale` (gm2_fsmisc_5, gm2_fsmisc_6, gm2_fsarith_1; the 24 a FAU
/// word moved to a register, fau.rs).
pub fn fexp2(p: &mut Prog<'_>, x: Src, log2_base: Src) -> Result<u16, MaliError> {
    let scale = Src::ssa(ins(p, Op::FmaRscaleF32, &[x, log2_base, NEG_ZERO, Src::of(Idx::Const(EXP2_FIXED_BITS))])?);
    let fixed = Src::ssa(ins(p, Op::F32ToS32Rte, &[scale])?);
    ins(p, Op::FexpF32, &[fixed, scale])
}

/// `bi_lower_fsincos_32(dst, x, cos)` (bifrost_compile.c:2552) of the fp32
/// value `x`: the argument's sixty-fourths of a quarter turn (`FMA.f32 x,
/// 2/pi, bias`), the residue (`FADD.f32 -bias`, `FMA.f32 t, -pi/2, x`), the
/// two table reads, `e * e / 2` (`FMA_RSCALE.f32`, scale -1), then the
/// result's three instructions (deqp_arith_op_angle_sin_vs_highp words
/// 2-10). `sin` and `cos` of one `x` (`tan`'s quotient) share everything
/// before those three: `nir_opt_cse` of the lowered expansions, here a
/// look-up of the instructions already made in the block
/// (deqp_arith_op_angle_tan_vs_highp: one `FSIN_TABLE.u6`, one
/// `FCOS_TABLE.u6`).
pub fn fsincos(p: &mut Prog<'_>, x: Src, cos: bool) -> Result<u16, MaliError> {
    const TWO_OVER_PI: u32 = 0x3f22_f98c;
    const MPI_OVER_TWO: u32 = 0xbfc9_0fd0;
    const SINCOS_BIAS: u32 = 0x4940_0000;
    let c = |bits: u32| Src::of(Idx::Const(bits));
    let neg = |s: Src| Src { neg: !s.neg, ..s };
    let shared = |p: &mut Prog<'_>, op: Op, s: &[Src]| -> Result<Src, MaliError> {
        let made = p.as_slice().iter().find(|i| {
            i.op == op
                && i.block == p.cur
                && i.nd == 1
                && i.clamp == 0
                && i.ns as usize == s.len()
                && i.src[..s.len()] == *s
        });
        match made.map(|i| i.dest[0].idx) {
            Some(Idx::Ssa(v, 0)) => Ok(Src::ssa(v)),
            _ => Ok(Src::ssa(ins(p, op, s)?)),
        }
    };
    let x_u6 = shared(p, Op::FmaF32, &[x, c(TWO_OVER_PI), c(SINCOS_BIAS)])?;
    /* `FADD_IMM` once fused (opt.rs `fuse_add_imm`) */
    let t = shared(p, Op::FaddF32, &[x_u6, neg(c(SINCOS_BIAS))])?;
    let e = shared(p, Op::FmaF32, &[t, c(MPI_OVER_TWO), x])?;
    let sinx = shared(p, Op::FsinTableU6, &[x_u6])?;
    let cosx = shared(p, Op::FcosTableU6, &[x_u6])?;
    /* e * e * 2^-1, the scale an integer source */
    let e2h = shared(p, Op::FmaRscaleF32, &[e, e, NEG_ZERO, c(0xffff_ffff)])?;
    let quad = Src::ssa(ins(p, Op::FmaF32, &[neg(e2h), if cos { cosx } else { sinx }, NEG_ZERO])?);
    let t = p.temp()?;
    let mut i = Ins::new(Op::FmaF32, &[Dest::ssa(t)], &[e, if cos { neg(sinx) } else { cosx }, quad]);
    i.clamp = clamp::M1_1;
    p.push(i)?;
    ins(p, Op::FaddF32, &[Src::ssa(t), if cos { cosx } else { sinx }])
}

/// The fraction bits of `bi_fexp_32`'s fixed point (`bi_imm_u32(24)`).
const EXP2_FIXED_BITS: u32 = 24;

/// `row`'s bit in a set of [`ROWS`] and then [`NIR_ROWS`] (a program's
/// rows drawn).
pub fn bit(row: Row) -> u128 {
    match ROWS.iter().position(|r| r.0 == row) {
        Some(i) => 1 << i,
        None => NIR_ROWS.iter().position(|r| r.0 == row).map_or(0, |i| 1 << (ROWS.len() + i)),
    }
}

/// [`emit_row`] as the shader NIR selection takes it: where the walks lower a
/// row's source swizzles themselves (they run no `bi_lower_swizzle`), the
/// instruction Mesa's `bi_emit_alu` makes, its swizzles left for
/// `opt::lower_swizzle` as Mesa leaves them for `bi_lower_swizzle`.
pub fn emit_nir(p: &mut Prog<'_>, row: Row, s: &[Src]) -> Result<u16, MaliError> {
    Ok(match (row.op, row.bits, row.width) {
        /* `bi_lshift_and_to` / `bi_lshift_or_to` / `bi_lshift_xor_to(b,
         * sz, dst, s0, s1, bi_imm_u8(0))` (bifrost_compile.c:3375-3385), of
         * one 16-bit lane or of a pair's whole words */
        (op @ (Alu::Ior | Alu::Iand | Alu::Ixor), 16, 1) | (op @ (Alu::Ior | Alu::Iand), 16, 2) => {
            let o = match op {
                Alu::Ior => Op::LshiftOrV2i16,
                Alu::Iand => Op::LshiftAndV2i16,
                _ => Op::LshiftXorV2i16,
            };
            ins(p, o, &[s[0], s[1], ZERO])?
        }
        /* `bi_u16_to_u32_to(b, dst, s0)` (bifrost_compile.c:3216-3226): the
         * half `bi_alu_src_index` names, where the walks' row reads the
         * low half */
        (Alu::U2u32, 32, 1) => ins(p, Op::U16ToU32, &s[..1])?,
        /* `bi_lshift_or_to(b, 16, dst, bi_zero(), bi_not(s0), bi_imm_u8(0))`
         * (bifrost_compile.c:3387-3388) of one lane, then `bi_lower_swizzle`:
         * the `.not` source takes no swizzle, so the low half is read whole
         * (the result is a scalar: its high half is not read) and the high
         * half is moved to both first (`IADD.v2u16 x.h11, 0`), as
         * [`emit_row`] reads the second source of a one-lane `ior` */
        (Alu::Inot, 16, 1) => {
            let a = match lone(s[0]) {
                x if x.swz == Swz::H11 => Src::ssa(ins(p, Op::IaddV2u16, &[x, ZERO])?),
                x => x.swz(Swz::H01),
            };
            ins(p, Op::LshiftOrV2i16, &[ZERO, Src { neg: true, ..a }, ZERO])?
        }
        _ => emit_row(p, row, s)?,
    })
}

/// The rows of [`NIR_ROWS`] that only the shader NIR selection has a case
/// for. The walks never draw them; a walk that reaches one has met a shape
/// it does not model, and before the shader NIR added the case it was
/// refused at [`emit_row`]'s last arm. [`emit`] keeps that refusal, so the
/// walks' words do not move: the 16-bit `ieq_pan` of two lanes, for one,
/// would select deqp_intval4_bvec4_cmp_fs with other words than Mesa's.
/// The other rows of [`NIR_ROWS`] (the 16-bit float compares, the fp32
/// transcendentals, `ult_pan`) have cases the walks use too.
pub const NIR_ONLY: [Row; 10] = [
    row(Alu::Icmp(Cmpf::Eq), 16, 2),
    row(Alu::Icmp(Cmpf::Ne), 16, 2),
    row(Alu::UaddSat, 32, 1),
    row(Alu::Extract8(0), 32, 1),
    row(Alu::Extract8(1), 32, 1),
    row(Alu::Umin, 32, 1),
    row(Alu::Insert16(1), 32, 1),
    row(Alu::Ldexp, 32, 1),
    row(Alu::Fclamp(clamp::M1_1), 16, 1),
    row(Alu::Fclamp(clamp::M1_1), 16, 2),
];

/// The value of `row` over sources `s` (its arity read), appended to `p`,
/// as the walks select it: a row of [`NIR_ONLY`] is refused.
pub fn emit(p: &mut Prog<'_>, row: Row, s: &[Src]) -> Result<u16, MaliError> {
    if NIR_ONLY.contains(&row) {
        return Err(MaliError::Defect(super::Defect::IrIndex));
    }
    emit_row(p, row, s)
}

/// The value of `row` over sources `s` (its arity read), appended to `p`:
/// every row, the shader NIR selection's entry.
pub fn emit_row(p: &mut Prog<'_>, row: Row, s: &[Src]) -> Result<u16, MaliError> {
    Ok(match (row.op, row.bits, row.width) {
        (Alu::Fadd, 32, 1) => ins(p, Op::FaddF32, &s[..2])?,
        (Alu::Fmul, 32, 1) => ins(p, Op::FmaF32, &[s[0], s[1], NEG_ZERO])?,
        (Alu::Ffma, 32, 1) => ins(p, Op::FmaF32, &s[..3])?,
        (Alu::Frcp, 32, 1) => ins(p, Op::FrcpF32, &s[..1])?,
        (Alu::Fmax, 32, 1) => ins(p, Op::FmaxF32, &s[..2])?,
        (Alu::Fmin, 32, 1) => ins(p, Op::FminF32, &s[..2])?,
        (Alu::Fneg, 32, 1) => ins(p, Op::FabsnegF32, &[Src { neg: !s[0].neg, ..s[0] }])?,
        (Alu::F2f16, 16, 1) => {
            let t = p.temp()?;
            let d = Dest { idx: Idx::Ssa(t, 0), swz: Swz::H00 };
            p.push(super::bir::Ins::new(Op::FaddF32, &[d], &[s[0], NEG_ZERO]))?;
            t
        }
        /* a pair's high lane kept (deqp_mixprec_cmpv2's `FMAX.v2f16 r0,
         * r0^.abs.h00, r0^.abs.h11` of the paired differences) */
        (Alu::Fmax, 16, 1) => ins(p, Op::FmaxV2f16, &[lone(s[0]), lone(s[1])])?,
        (Alu::Fadd, 16, 1) => ins(p, Op::FaddV2f16, &[lone(s[0]), lone(s[1])])?,
        (Alu::F2f16, 16, 2) => ins(p, Op::V2f32ToV2f16, &s[..2])?,
        (Alu::Fadd, 16, 2) => ins(p, Op::FaddV2f16, &s[..2])?,
        (Alu::Fmul, 16, 2) => ins(p, Op::FmaV2f16, &[s[0], s[1], NEG_ZERO])?,
        (Alu::Ffma, 16, 2) => ins(p, Op::FmaV2f16, &s[..3])?,
        (Alu::Fneg, 16, 2) => ins(p, Op::FabsnegV2f16, &[Src { neg: !s[0].neg, ..s[0] }])?,
        (Alu::Fneg, 16, 1) => ins(p, Op::FabsnegV2f16, &[Src { neg: !s[0].neg, ..lone(s[0]) }])?,
        (Alu::Fabs, 16, 2) => ins(p, Op::FabsnegV2f16, &[Src { abs: true, ..s[0] }])?,
        (Alu::Vec2, 16, 2) => ins(p, Op::MkvecV2i16, &s[..2])?,
        (Alu::Fabs, 32, 1) => ins(p, Op::FabsnegF32, &[Src { abs: true, ..s[0] }])?,
        (Alu::Fclamp(c), 32, 1) => {
            /* `bi_fclamp_to` then `I->clamp = ...` (bifrost_compile.c:2881-2897) */
            let t = p.temp()?;
            let mut i = Ins::new(Op::FclampF32, &[Dest::ssa(t)], &s[..1]);
            i.clamp = c;
            p.push(i)?;
            t
        }
        (Alu::Fclamp(c), 16, 1 | 2) => {
            let t = p.temp()?;
            let mut i = Ins::new(Op::FclampV2f16, &[Dest::ssa(t)], &s[..1]);
            i.clamp = c;
            p.push(i)?;
            t
        }
        (Alu::Frsq, 32, 1) => ins(p, Op::FrsqF32, &s[..1])?,
        (Alu::Ffloor, 32, 1) => ins(p, Op::FroundF32 { round: Round::Rtn }, &s[..1])?,
        (Alu::Fceil, 32, 1) => ins(p, Op::FroundF32 { round: Round::Rtp }, &s[..1])?,
        (Alu::Ftrunc, 32, 1) => ins(p, Op::FroundF32 { round: Round::Rtz }, &s[..1])?,
        /* `bi_fcmp_to(.., BI_RESULT_TYPE_M1)` (:3267-3272), already in the
         * `_OR` form va_lower_isel gives it, the third source zero */
        (Alu::Fcmp(cmpf), 32, 1) => ins(p, Op::FcmpOrF32 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?,
        /* `bi_icmp_to(nir_type_int, ..)`: an equality is `ICMP.i32`, hence
         * `ICMP_OR.u32` (bir.rs); an ordering is `ICMP.s32` */
        /* one lane: each source's half in both (the caller's swizzle) */
        (Alu::Fcmp(cmpf), 16, 1 | 2) => ins(p, Op::FcmpOrV2f16 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?,
        (Alu::Fceil, 16, 1) => ins(p, Op::FroundV2f16 { round: Round::Rtp }, &[lone(s[0])])?,
        (Alu::Ffloor, 16, 1) => ins(p, Op::FroundV2f16 { round: Round::Rtn }, &[lone(s[0])])?,
        (Alu::Fmin, 16, 1) => ins(p, Op::FminV2f16, &[lone(s[0]), lone(s[1])])?,
        (Alu::Fmax, 16, 2) => ins(p, Op::FmaxV2f16, &s[..2])?,
        (Alu::Fpow, 32, 1) => {
            let l = Src::ssa(flog2(p, s[0])?);
            fexp2(p, s[1], l)?
        }
        /* `bi_lower_fsincos_32`, `bi_fexp_32(b, dst, s0, bi_imm_f32(1.0f))`
         * and `bi_flog2_32` (bifrost_compile.c:2907-2933; arch 10 has no
         * BIFROST_NO_FP32_TRANSCENDENTALS quirk, bi_quirks.h:28-42) */
        (Alu::Fsin, 32, 1) => fsincos(p, s[0], false)?,
        (Alu::Fcos, 32, 1) => fsincos(p, s[0], true)?,
        (Alu::Fexp2, 32, 1) => fexp2(p, s[0], ONE)?,
        (Alu::Flog2, 32, 1) => flog2(p, s[0])?,
        /* `bi_ldexp_to(b, 32, dst, s0, s1)` (:2957-2960) */
        (Alu::Ldexp, 32, 1) => ins(p, Op::LdexpF32, &s[..2])?,
        (Alu::Fmin, 16, 2) => ins(p, Op::FminV2f16, &s[..2])?,
        (Alu::Frsq, 16, 1) => ins(p, Op::FrsqF16, &[lone(s[0])])?,
        (Alu::Frcp, 16, 1) => ins(p, Op::FrcpF16, &[lone(s[0])])?,
        (Alu::Icmp(cmpf @ (Cmpf::Eq | Cmpf::Ne)), 32, 1) => {
            ins(p, Op::IcmpOrU32 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?
        }
        (Alu::Icmp(cmpf), 32, 1) => ins(p, Op::IcmpOrS32 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?,
        /* `bi_mux_to(dst, s2, s1, s0, BI_MUX_INT_ZERO)` (:2967-2970): the
         * else value, the then value, the condition */
        (Alu::B2f, 32, 1) => ins(p, Op::MuxI32, &[ZERO, ONE, s[0]])?,
        (Alu::B2f, 16, 1) => ins(p, Op::MuxV2i16, &[ZERO, ONE_F16, s[0].swz(Swz::H00)])?,
        /* of two lanes (`vec2(bvec2(v))`): the mask whole, 1.0 in both
         * halves; opt.rs folds it into its compare's `.f1` (deqp_irindex
         * _b2f16_pair: `FCMP_OR.v2f16.ne.f1 r0, r0^, 0x0, 0x0`) */
        (Alu::B2f, 16, 2) => ins(p, Op::MuxV2i16, &[ZERO, ONE_F16, s[0]])?,
        (Alu::Bcsel, 32, 1) => ins(p, Op::MuxI32, &[s[2], s[1], s[0]])?,
        /* f2i16 of a 32-bit source is the same instruction, its low half
         * the value (:3127-3135) */
        (Alu::F2i, 32 | 16, 1) => ins(p, Op::F32ToS32, &s[..1])?,
        (Alu::I2f, 32, 1) => ins(p, Op::S32ToF32, &s[..1])?,
        (Alu::Iadd, 32, 1) => ins(p, Op::IaddS32, &s[..2])?,
        (Alu::U2f32, 32, 1) => ins(p, Op::U16ToF32, &s[..1])?,
        /* one lane: each source's own half in both (`bi_alu_src_index`
         * replicates the lane read; the caller's swizzle) */
        (Alu::Fmul, 16, 1) => ins(p, Op::FmaV2f16, &[s[0], s[1], NEG_ZERO])?,
        (Alu::Ffma, 16, 1) => ins(p, Op::FmaV2f16, &s[..3])?,
        (Alu::F2f32, 32, 1) => ins(p, Op::F16ToF32, &s[..1])?,
        (Alu::U2u32, 32, 1) => ins(p, Op::U16ToU32, &[s[0].swz(Swz::H00)])?,
        /* `bi_lshift_or_to(b, sz, dst, s0, bi_zero(), bi_byte(s1, 0))` (:3047-3048),
         * the count as [`shift_count`] gives it */
        (Alu::Ishl, 32, 1) => {
            let count = shift_count(p, s[1])?;
            ins(p, Op::LshiftOrI32, &[s[0], ZERO, count])?
        }
        /* `bi_cubeface1_to` / `bi_cubeface2_v9_to(.., x, y, z)`
         * (bifrost_compile.c:2118-2124), `bi_cube_ssel_to` and
         * `bi_cube_tsel_to` with the intrinsic's three sources in order
         * (:2128-2137) */
        (Alu::Cubeface1, 32, 1) => ins(p, Op::Cubeface1, &s[..3])?,
        (Alu::Cubeface2, 32, 1) => ins(p, Op::Cubeface2, &s[..3])?,
        (Alu::CubeSsel, 32, 1) => ins(p, Op::CubeSsel, &s[..3])?,
        (Alu::CubeTsel, 32, 1) => ins(p, Op::CubeTsel, &s[..3])?,
        /* `bi_mux_to(sz, dst, s1, s2, s0, BI_MUX_BIT)` (:3419-3426): the
         * `bitfield_select(mask, b, c)` as `MUX b, c, mask` */
        (Alu::BitfieldSelect, 32, 1) => ins(p, Op::MuxBitI32, &[s[1], s[2], s[0]])?,
        /* `bi_lshift_and_to` / `bi_lshift_or_to(b, sz, dst, s0, s1,
         * bi_imm_u8(0))` (bifrost_compile.c:3375-3381) */
        (Alu::Iand, 32, 1) => ins(p, Op::LshiftAndI32, &[s[0], s[1], ZERO])?,
        (Alu::Ior, 32, 1) => ins(p, Op::LshiftOrI32, &[s[0], s[1], ZERO])?,
        /* `bi_lshift_or_to(b, sz, dst, bi_zero(), bi_not(s0),
         * bi_imm_u8(0))` (bifrost_compile.c:3387-3388): the `.not` is
         * Valhall's `not2`, BIR's second source with `neg` set */
        (Alu::Inot, 32, 1) => ins(p, Op::LshiftOrI32, &[ZERO, Src { neg: true, ..s[0] }, ZERO])?,
        /* `bi_csel_to(.., s0, s1, s0, s1, BI_CMPF_GT / _LT)`
         * (bifrost_compile.c:3061-3071) */
        (Alu::Imax, 32, 1) => ins(p, Op::CselS32 { cmpf: Cmpf::Gt }, &[s[0], s[1], s[0], s[1]])?,
        (Alu::Imin, 32, 1) => ins(p, Op::CselS32 { cmpf: Cmpf::Lt }, &[s[0], s[1], s[0], s[1]])?,
        (Alu::Umax, 32, 1) => ins(p, Op::CselU32 { cmpf: Cmpf::Gt }, &[s[0], s[1], s[0], s[1]])?,
        (Alu::Umin, 32, 1) => ins(p, Op::CselU32 { cmpf: Cmpf::Lt }, &[s[0], s[1], s[0], s[1]])?,
        (Alu::UaddSat, 32, 1) => ins(p, Op::IaddU32Sat, &s[..2])?,
        (Alu::Iabs, 32, 1) => ins(p, Op::IabsS32, &s[..1])?,
        /* `bi_rshift_or_to(b, sz, dst, s0, bi_zero(), bi_byte(s1, 0), false)`
         * (:3050-3052), the count as [`shift_count`] gives it */
        (Alu::Ushr, 32, 1) => {
            let count = shift_count(p, s[1])?;
            ins(p, Op::RshiftOrI32, &[s[0], ZERO, count])?
        }
        (Alu::Imul, 32, 1) => ins(p, Op::ImulI32, &s[..2])?,
        /* `bi_s16_to_s32_to(b, dst, s0)` (:3205-3211), the mask's half the
         * caller's swizzle */
        (Alu::I2i32, 32, 1) => ins(p, Op::S16ToS32, &s[..1])?,
        /* `bi_mux_to(.., s2, s1, s0, BI_MUX_INT_ZERO)` as the 32-bit row,
         * each source's half in both (the caller's swizzle) */
        (Alu::Bcsel, 16, 2) => ins(p, Op::MuxV2i16, &[s[2], s[1], s[0]])?,
        /* one lane: the mask's low half in both where the caller selects
         * none, a 32-bit compare's mask read by a 16-bit select (the
         * `continue` of a kept vertex loop, deqp_vsloop2_for_dyn_conditional_continue:
         * `MUX.v2i16 r5, r2.h00, r1.h11, r4.h00` of `ICMP_OR.u32.eq.m1 r4`) */
        (Alu::Bcsel, 16, 1) => ins(p, Op::MuxV2i16, &[s[2], s[1], lone(s[0])])?,
        (Alu::Ffloor, 16, 2) => ins(p, Op::FroundV2f16 { round: Round::Rtn }, &s[..1])?,
        (Alu::Fceil, 16, 2) => ins(p, Op::FroundV2f16 { round: Round::Rtp }, &s[..1])?,
        (Alu::F2i32, 32, 1) => ins(p, Op::F16ToS32, &s[..1])?,
        /* `bi_arshift_or_to(b, sz, dst, s0, bi_zero(), bi_byte(s1, 0))`
         * (:3053-3055), the count as [`shift_count`] gives it */
        (Alu::Ishr, 32, 1) => {
            let count = shift_count(p, s[1])?;
            ins(p, Op::ArshiftOrI32, &[s[0], ZERO, count])?
        }
        (Alu::U8f32(k), 32, 1) => {
            let b = [Swz::B0, Swz::B1, Swz::B2, Swz::B3][k as usize & 3];
            ins(p, Op::U8ToF32, &[s[0].swz(b)])?
        }
        /* `bi_lshift_xor_to(b, sz, dst, s0, s1, bi_imm_u8(0))` */
        (Alu::Ixor, 32, 1) => ins(p, Op::LshiftXorI32, &[s[0], s[1], ZERO])?,
        /* `bi_isub_to(.., s0, s1, false)`; `ineg` with `bi_zero()` first */
        (Alu::Isub, 32, 1) => ins(p, Op::IsubS32, &s[..2])?,
        (Alu::Ineg, 32, 1) => ins(p, Op::IsubS32, &[ZERO, s[0]])?,
        (Alu::U2f, 32, 1) => ins(p, Op::U32ToF32, &s[..1])?,
        (Alu::F2u, 32, 1) => ins(p, Op::F32ToU32, &s[..1])?,
        /* `bi_u8_to_u32_to(b, dst, bi_byte(s0, byte))` (:2972-2980) */
        (Alu::Extract8(k), 32, 1) => {
            ins(p, Op::U8ToU32, &[s[0].swz([Swz::B0, Swz::B1, Swz::B2, Swz::B3][k as usize & 3])])?
        }
        /* `bi_mkvec_v2i16_to(b, dst, bi_imm_u16(0), bi_half(s0, 0))`, half 1
         * (:3027-3037; half 0, `U16_TO_U32 a.h0`, has no row) */
        (Alu::Insert16(1), 32, 1) => ins(p, Op::MkvecV2i16, &[ZERO.swz(Swz::H00), s[0].swz(Swz::H00)])?,
        /* `bi_u16_to_u32_to(b, dst, bi_half(s0, half))` */
        (Alu::Extract16(k), 32, 1) => ins(p, Op::U16ToU32, &[s[0].swz(if k == 0 { Swz::H00 } else { Swz::H11 })])?,
        /* `bi_mux_to(b, sz, dst, bi_imm_u8(0), bi_imm_uintN(1, sz), s0,
         * BI_MUX_INT_ZERO)` (:3246-3251); a 16-bit mask is read as the
         * caller's swizzle names its half (the shader NIR selection's
         * `b2i32` of a 16-bit compare) */
        (Alu::B2i, 32, 1) => ins(p, Op::MuxI32, &[ZERO, Src::of(Idx::Const(1)), s[0]])?,
        (Alu::Ucmp(cmpf), 32, 1) => ins(p, Op::IcmpOrU32 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?,
        (Alu::Fabs, 16, 1) => ins(p, Op::FabsnegV2f16, &[Src { abs: true, ..lone(s[0]) }])?,
        /* `bi_icmp_to(nir_type_uint16, ..)`, an equality's `ICMP.v2u16`
         * made `ICMP_OR` by va_lower_isel (bir.rs) */
        /* the first source's lane in both halves (a pair's high lane as
         * `.h11`: deqp_intval_reslib_bvec_fs's `ICMP_OR.v2u16.eq.m1 r2,
         * r0.h11, u2.w1.h00, 0x0` of `bvec3(v_in0).y == ref.y`) */
        (Alu::Icmp(cmpf @ (Cmpf::Eq | Cmpf::Ne)), 16, 1) => {
            ins(p, Op::IcmpOrV2u16 { cmpf, result: ResultType::M1 }, &[lone(s[0]), s[1], ZERO])?
        }
        /* two lanes: each source's halves as the caller's swizzle names them */
        (Alu::Icmp(cmpf @ (Cmpf::Eq | Cmpf::Ne)), 16, 2) => {
            ins(p, Op::IcmpOrV2u16 { cmpf, result: ResultType::M1 }, &[s[0], s[1], ZERO])?
        }
        /* `bi_make_vec_to` of one 16-bit component (bifrost_compile.c:
         * 836-848): the lane's half (the caller's swizzle) and `bi_imm_u16(0)`,
         * the zero's low half */
        (Alu::Mov, 16, 1) => ins(p, Op::MkvecV2i16, &[s[0], ZERO.swz(Swz::H00)])?,
        /* `bi_lshift_or_to(b, 16, dst, bi_zero(), bi_not(s0), bi_imm_u8(0))`
         * (bifrost_compile.c:3387-3388), then `bi_lower_swizzle`: the `.not`
         * source takes no swizzle, so a pair read the other way round is
         * moved first (`IADD.v2u16 x.h10, 0`) */
        (Alu::Inot, 16, 2) => {
            let a = match s[0].swz {
                Swz::H01 => s[0],
                _ => Src::ssa(ins(p, Op::IaddV2u16, &[s[0], ZERO])?),
            };
            ins(p, Op::LshiftOrV2i16, &[ZERO, Src { neg: true, ..a }, ZERO])?
        }
        /* `bi_lshift_or_to` / `bi_lshift_and_to(b, 16, dst, s0, s1,
         * bi_imm_u8(0))` of one lane, then `bi_lower_swizzle`
         * (bi_lower_swizzle.c `lower_swizzle`): the second source takes no
         * swizzle, so its low half is read whole (the result is a scalar:
         * its high half is not read) and its high half is moved to both
         * first (`IADD.v2u16 x.h11, 0`, CSE'd) */
        (op @ (Alu::Ior | Alu::Iand | Alu::Ixor), 16, 1) => {
            let b = match lone(s[1]) {
                x if x.swz == Swz::H11 => Src::ssa(ins(p, Op::IaddV2u16, &[x, ZERO])?),
                x => x.swz(Swz::H01),
            };
            let o = match op {
                Alu::Ior => Op::LshiftOrV2i16,
                Alu::Iand => Op::LshiftAndV2i16,
                _ => Op::LshiftXorV2i16,
            };
            ins(p, o, &[lone(s[0]), b, ZERO])?
        }
        /* `bi_emit_derivative` of a 16-bit lane, the fine form: the operand
         * `a` one whole register word (the caller widens a half of a pair,
         * `MKVEC.v2i16 a.h0, #0` as `U16_TO_U32`; a lane in its own register
         * is read as it is), the neighbour `CLPER.i32.subgroup4.xor a, axis`
         * (axis 1 for X, 2 for Y; the 8-bit lane source is the table's
         * byte, fau.rs `lut8`), `FADD.v2f16 n, a.neg` (the same in both
         * halves), then the sign fix: lane `L` computed `a(L ^ axis) -
         * a(L)`, so the lanes with the axis bit set are XORed with the sign
         * bit, `LSHIFT_XOR.v2i16 m, #(16 - ffs(axis)), d` with `m` the lane
         * id (X: every bit but bit 0 shifts out) or `lane_id & 2` (Y, one
         * `LSHIFT_AND.i32` for every Y derivative, CSE'd; the 2 a pushed FAU
         * word moved to a register beside the special, fau.rs `repair_fau`).
         * The fix is always emitted: the form Mesa makes when every use
         * ignores the sign bit (`nir_def_all_uses_ignore_sign_bit`) has no
         * reference, so an `abs` of a derivative is refused at the walk
         * (nir_fs.rs `Fs::abs`) */
        (op @ (Alu::Fddx | Alu::Fddy), 16, 1) => {
            let lane_id = Src::of(Idx::Special(super::bir::Special::LaneId, false));
            let a = s[0].swz(Swz::H01);
            let axis = if op == Alu::Fddx { 1 } else { 2 };
            let n = ins(p, Op::Clper, &[a, Src::of(Idx::Const(axis))])?;
            let d = ins(p, Op::FaddV2f16, &[Src::ssa(n), Src { neg: !a.neg, ..a }])?;
            let (m, shift) = if op == Alu::Fddx {
                (lane_id, 15)
            } else {
                (Src::ssa(ins(p, Op::LshiftAndI32, &[lane_id, Src::of(Idx::Const(2)), ZERO])?), 14)
            };
            ins(p, Op::LshiftXorV2i16, &[m.swz(Swz::H00), Src::ssa(d), Src::of(Idx::Const(shift))])?
        }
        _ => return Err(MaliError::Defect(super::Defect::IrIndex)),
    })
}
