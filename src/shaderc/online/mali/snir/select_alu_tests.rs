// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ALU rows of the fragment selection from the shader NIR against
//! Mesa's words (step S11e): each row is drawn by a committed shim
//! reference (`<name>.stderr`, tools/mali/drm_shim_ref.sh run
//! --uniform-values, as S11c's and S11d's) whose draw's words equal its
//! expect.json in every region and whose fragment print is Mesa's select
//! print; the reference selects to Mesa's words and its record names the
//! row. Every row of [`emit::NIR_ROWS`], which the walks never draw, is
//! drawn here. A row whose reference has no shim stderr is drawn by its
//! whole program instead (`rows_compile_as_mesa`): the pair through the
//! path (`product::compile_program`), its fragment words, work registers
//! and preload Mesa's, its record naming the row.

extern crate std;
use std::boxed::Box;
use std::string::ToString;

use super::super::bir::{clamp, Cmpf};
use super::super::emit::{self, Alu, Row};
use super::select_tests::{fragment_dump, fs_program, fs_reference, Verdict};
use crate::shaderc::online::store;
use crate::shaderc::SHC_STAGE_FRAGMENT;

/// Each reference selects to Mesa's words and draws its row.
fn rows_select_as_mesa(refs: &[(&str, Row)]) {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    for &(name, row) in refs {
        let read = |ext: &str| std::fs::read_to_string(dir.join(std::format!("{name}.{ext}"))).expect("the reference");
        let (frag, stderr) = (read("frag"), read("stderr"));
        assert_eq!(fs_reference(&frag, &stderr, &read("expect.json")), Verdict::Equal, "{name}: {row:?}");
        let dump: &'static str =
            Box::leak(fragment_dump(&stderr).expect("a fragment print").to_string().into_boxed_str());
        let _k = store::test_keep();
        let rows = store::with_scratch(|scratch| {
            let l = super::super::lower_source(SHC_STAGE_FRAGMENT, frag.as_bytes(), &[], scratch).unwrap();
            fs_program(&l.module, dump, scratch).unwrap().rec.rows
        })
        .unwrap();
        let bit = emit::bit(row);
        assert!(bit != 0 && rows & bit != 0, "{name} does not draw {row:?}");
    }
}

/// Each reference's pair compiles through the path to Mesa's fragment
/// words (`fs.fragment`: the words, the work registers, the preload) and
/// its fragment record draws its row: a reference drawn by
/// tools/mali/deqp_ref.sh, which keeps no shim stderr to select from.
/// The product's program is the feature's (`mali-shader-nir`), so the
/// lists it checks are checked in that build.
#[cfg(feature = "mali-shader-nir")]
fn rows_compile_as_mesa(refs: &[(&str, Row)]) {
    let dir = std::path::Path::new(repo_root!()).join("tools/mali/testdata");
    for &(name, row) in refs {
        let read = |ext: &str| std::fs::read_to_string(dir.join(std::format!("{name}.{ext}"))).expect("the reference");
        let (vert, frag) = (read("vert"), read("frag"));
        let r = super::super::tests::region(&read("expect.json"), "fs.fragment").expect("an fs.fragment region");
        let _k = store::test_keep();
        let mut buf = std::vec![0u8; 64 << 20];
        let a = crate::shaderc::online::arena::Arena::new(&mut buf);
        let src = super::product::Sources { vs: vert.as_bytes(), fs: frag.as_bytes(), map: None };
        let p = match super::product::compile_program(src, &a) {
            Ok(p) => p,
            Err(e) => panic!("{name}: the path refuses: {e:?}"),
        };
        let mut words = p.fs.code.to_vec();
        while words.last() == Some(&0) {
            words.pop();
        }
        assert_eq!(words, r.words, "{name}: the fragment words");
        assert_eq!(p.fs.info.work_reg_count, r.work_reg_count, "{name}: work_reg_count");
        assert_eq!(p.fs.info.preload, r.preload, "{name}: preload");
        let bit = emit::bit(row);
        assert!(bit != 0 && p.fs.rows & bit != 0, "{name} does not draw {row:?}");
    }
}

const fn row(op: Alu, bits: u8, width: u8) -> Row {
    Row { op, bits, width }
}

/// A mediump `&&`, `||` and `^^` of one lane: `LSHIFT_AND.v2i16`,
/// `LSHIFT_OR.v2i16`, `LSHIFT_XOR.v2i16` with the second source's swizzle
/// left to `bi_lower_swizzle` (bifrost_compile.c:3375-3385).
const LOGIC_16: [(&str, Row); 3] = [
    ("intbool_76_boolany", row(Alu::Iand, 16, 1)),
    ("intbool_76_boolany", row(Alu::Ior, 16, 1)),
    ("deqp_intval_opfs_logical_xor", row(Alu::Ixor, 16, 1)),
];

#[test]
fn the_16bit_logic_rows_select_as_mesa() {
    rows_select_as_mesa(&LOGIC_16);
}

/// `inot` of one mediump lane, `bi_lshift_or_to(b, 16, dst, bi_zero(),
/// bi_not(s0), bi_imm_u8(0))` (bifrost_compile.c:3387-3388) with the
/// source's swizzle left to `bi_lower_swizzle`: deqp_sncf2_af_fragment_71's
/// `LSHIFT_OR.v2i16 r0, 0x0, 0x0.b00, r0^.not` of a mediump `bool`'s `!`.
const INOT_16: [(&str, Row); 1] = [("deqp_sncf2_af_fragment_71", row(Alu::Inot, 16, 1))];

#[test]
#[cfg(feature = "mali-shader-nir")]
fn the_16bit_inot_of_one_lane_compiles_as_mesa() {
    rows_compile_as_mesa(&INOT_16);
}

/// `iand` and `ior` of a mediump pair, `nir_copysign` of a vector `atan`'s
/// result (`nir_atan`): `LSHIFT_AND.v2i16` and `LSHIFT_OR.v2i16` of whole
/// words (bifrost_compile.c:3375-3385; deqp_fsarx_at_atan_vec2's
/// `LSHIFT_AND.v2i16 r2, r2^, 0x0.b00, u5.w1` and `LSHIFT_OR.v2i16 r0, r2^,
/// 0x0.b00, r0^`).
const LOGIC_16_PAIR: [(&str, Row); 2] =
    [("deqp_fsarx_at_atan_vec2", row(Alu::Iand, 16, 2)), ("deqp_fsarx_at_atan_vec2", row(Alu::Ior, 16, 2))];

#[test]
fn the_16bit_logic_rows_of_a_pair_select_as_mesa() {
    rows_select_as_mesa(&LOGIC_16_PAIR);
}

/// A mediump `==` and `!=` of floats, one lane and two: `FCMP_OR.v2f16`
/// `.eq` / `.ne` (`bi_fcmp_to(b, 16, ..)`, bifrost_compile.c:3267-3272).
const FCMP_16: [(&str, Row); 4] = [
    ("deqp_arith_op_angle_atan2_fs_mediump", row(Alu::Fcmp(Cmpf::Eq), 16, 1)),
    ("deqp_ctrlflow_fs_vec_cond", row(Alu::Fcmp(Cmpf::Eq), 16, 2)),
    ("deqp_arith_other_storeoutput_fs_mediump", row(Alu::Fcmp(Cmpf::Ne), 16, 1)),
    ("deqp_arith_other_storeoutput_fs_mediump", row(Alu::Fcmp(Cmpf::Ne), 16, 2)),
];

#[test]
fn the_16bit_float_compare_rows_select_as_mesa() {
    rows_select_as_mesa(&FCMP_16);
}

/// A mediump `==` and `!=` of booleans, one lane and two: `bi_icmp_to(b,
/// nir_type_int, 16, ..)` (bifrost_compile.c:3253-3259), `ICMP.v2i16`,
/// which va_lower_isel makes `ICMP_OR.v2u16`.
const ICMP_16: [(&str, Row); 4] = [
    ("deqp_intval4_bvec3_cmp_fs", row(Alu::Icmp(Cmpf::Eq), 16, 1)),
    ("deqp_intval4_bvec3_cmp_fs", row(Alu::Icmp(Cmpf::Ne), 16, 1)),
    ("deqp_intval4_bvec4_cmp_fs", row(Alu::Icmp(Cmpf::Eq), 16, 2)),
    ("deqp_intval4_bvec4_cmp_fs", row(Alu::Icmp(Cmpf::Ne), 16, 2)),
];

#[test]
fn the_16bit_integer_compare_rows_select_as_mesa() {
    rows_select_as_mesa(&ICMP_16);
}

/// `b2i32` of a 16-bit mask, the bvec's lane `bi_alu_src_index` names
/// (`MUX.i32.int_zero 0, 1, c.hN`, bifrost_compile.c:3246-3251): the row
/// of a 32-bit mask with another source.
#[test]
fn b2i32_of_a_16bit_mask_selects_as_mesa() {
    rows_select_as_mesa(&[("deqp_audit_d1_conv_bool_bool_to_ivec2_fs", row(Alu::B2i, 32, 1))]);
    let r = super::rows::row(super::NirOp::B2i32, 32, 1, 16);
    assert_eq!(r, Ok(row(Alu::B2i, 32, 1)));
}

/// The fp32 transcendentals: `bi_lower_fsincos_32`, `bi_fexp_32` by 1.0
/// and `bi_flog2_32` (bifrost_compile.c:2907-2933), of a highp operand
/// and of a mediump lane `bi_lower_bit_size` widened (alu_transc: `sin`,
/// `cos`, `log2`, `exp2` of an fp16 uniform's lanes). fsarith_fmods reads
/// `exp2(-x)` and `log2(abs(x))`, the negation and the absolute value
/// folded into the scale and the add.
const TRANSC_32: [(&str, Row); 9] = [
    ("alu_transc", row(Alu::Fsin, 32, 1)),
    ("alu_transc", row(Alu::Fcos, 32, 1)),
    ("alu_transc", row(Alu::Fexp2, 32, 1)),
    ("alu_transc", row(Alu::Flog2, 32, 1)),
    ("deqp_arith_op_angle_sin_fs_highp", row(Alu::Fsin, 32, 1)),
    ("deqp_arith_op_angle_cos_fs_highp", row(Alu::Fcos, 32, 1)),
    ("deqp_arith_op_exponential_exp2_fs_highp", row(Alu::Fexp2, 32, 1)),
    ("deqp_arith_op_exponential_log2_fs_highp", row(Alu::Flog2, 32, 1)),
    ("fsarith_fmods", row(Alu::Fexp2, 32, 1)),
];

#[test]
fn the_fp32_transcendental_rows_select_as_mesa() {
    rows_select_as_mesa(&TRANSC_32);
}

/// `fclamp_pos` of a mediump pair (`bi_fclamp_to(b, 16, ..)` with
/// `BI_CLAMP_CLAMP_0_INF`, bifrost_compile.c:2893-2897), folded into the
/// pair's producer (gm2_nonfin_3's `max(v, 0.0)`).
const FCLAMP_16: [(&str, Row); 1] = [("gm2_nonfin_3", row(Alu::Fclamp(clamp::ZERO_INF), 16, 2))];

#[test]
fn the_16bit_fclamp_pos_of_a_pair_selects_as_mesa() {
    rows_select_as_mesa(&FCLAMP_16);
}

/// `u2u32` of a 16-bit lane, `U16_TO_U32` of the half `bi_alu_src_index`
/// names (bifrost_compile.c:3216-3226): intuni_intrt's `uint` of
/// `gl_FragCoord.x`'s pixel coordinate.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn u2u32_of_a_16bit_lane_selects_as_mesa() {
    rows_select_as_mesa(&[("intuni_intrt", row(Alu::U2u32, 32, 1))]);
}

/// `umax` of two 32-bit integers, `bi_csel_to(b, nir_type_uint, 32, dst,
/// s0, s1, s0, s1, BI_CMPF_GT)` (bifrost_compile.c:3066-3071): `CSEL.u32.gt`
/// (deqp_fclane_bcast_compare_float's bvec2 `==` of two bool uniforms).
const UMAX: [(&str, Row); 1] = [("deqp_fclane_bcast_compare_float", row(Alu::Umax, 32, 1))];

#[test]
fn umax_selects_as_mesa() {
    rows_select_as_mesa(&UMAX);
}

/// `uadd_sat` of two 32-bit integers, `bi_iadd_to(b, nir_type_uint, 32,
/// dst, s0, s1, true)` (bifrost_compile.c:3323-3325): `IADD.u32.saturate`,
/// kept with a constant source (fsarith_int_div_es300's `nir_lower_idiv`
/// rounding, `IADD.u32.saturate r4, r4^, 0x1000000.b3`).
const UADD_SAT: [(&str, Row); 1] = [("fsarith_int_div_es300", row(Alu::UaddSat, 32, 1))];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn uadd_sat_selects_as_mesa() {
    rows_select_as_mesa(&UADD_SAT);
}

/// `ult_pan` of two 32-bit integers, `bi_icmp_to(b, nir_type_uint, 32, ..,
/// BI_CMPF_LT, BI_RESULT_TYPE_M1)` (bifrost_compile.c:3261-3265):
/// `ICMP_OR.u32.lt.m1` after va_lower_isel (intuni_ifelse_uint, which also
/// reads a `uadd_sat`).
const ULT: [(&str, Row); 2] =
    [("intuni_ifelse_uint", row(Alu::Ucmp(Cmpf::Lt), 32, 1)), ("intuni_ifelse_uint", row(Alu::UaddSat, 32, 1))];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn ult_pan_selects_as_mesa() {
    rows_select_as_mesa(&ULT);
}

/// `extract_u8` of bytes 0 and 1, `bi_u8_to_u32_to(b, dst, bi_byte(s0, k))`
/// (bifrost_compile.c:2972-2980), each read by a `u2f32` the passes after
/// selection fuse into `U8_TO_F32 a.bk` (`bi_fuse_small_int_to_f32`):
/// intuni_ishr's `float(s & 255)` and `float((s >> 8) & 255)`,
/// intuni_gcops' byte of an `^`.
const EXTRACT_U8: [(&str, Row); 3] = [
    ("intuni_ishr", row(Alu::Extract8(0), 32, 1)),
    ("intuni_ishr", row(Alu::Extract8(1), 32, 1)),
    ("intuni_gcops", row(Alu::Extract8(0), 32, 1)),
];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn extract_u8_selects_as_mesa() {
    rows_select_as_mesa(&EXTRACT_U8);
}

/// `umin` (`CSEL.u32.lt a, b, a, b`, bifrost_compile.c:3061-3065) and
/// `insert_u16` of half 1 (`MKVEC.v2i16 #0.h0, a.h0`, :3027-3037), both in
/// intuni_uops, which also reads `umax` and `extract_u8`.
const UOPS: [(&str, Row); 4] = [
    ("intuni_uops", row(Alu::Umin, 32, 1)),
    ("intuni_uops", row(Alu::Insert16(1), 32, 1)),
    ("intuni_uops", row(Alu::Umax, 32, 1)),
    ("intuni_uops", row(Alu::Extract8(1), 32, 1)),
];

#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
fn umin_and_insert_u16_select_as_mesa() {
    rows_select_as_mesa(&UOPS);
}

/// `ldexp` of an fp32 value by an integer, `bi_ldexp_to(b, 32, dst, s0,
/// s1)` (bifrost_compile.c:2957-2960): deqp_intval3_rsg_exp76_fs's
/// `LDEXP.f32 r2, 0x3F800000, u2.w0`.
const LDEXP: [(&str, Row); 1] = [("deqp_intval3_rsg_exp76_fs", row(Alu::Ldexp, 32, 1))];

#[test]
fn ldexp_selects_as_mesa() {
    rows_select_as_mesa(&LDEXP);
}

/// The walks' entry refuses the rows only the shader NIR selection has a
/// case for ([`emit::NIR_ONLY`], each a row of [`emit::NIR_ROWS`]), with
/// the error a row without a case gives; the shader NIR's entry selects
/// them.
#[test]
fn the_walks_refuse_the_shader_nir_only_rows() {
    use super::super::bir::{Idx, Src};
    use super::super::{Defect, MaliError};
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = crate::shaderc::online::arena::Arena::new(&mut buf);
    for r in emit::NIR_ONLY {
        assert!(emit::NIR_ROWS.iter().any(|x| x.0 == r), "{r:?} is not a row of NIR_ROWS");
        assert!(!emit::ROWS.iter().any(|x| x.0 == r), "{r:?} is a walk row");
        let s = [Src::of(Idx::Const(0)); 3];
        let mut p = super::super::prog(&arena).expect("a program");
        assert_eq!(emit::emit(&mut p, r, &s), Err(MaliError::Defect(Defect::IrIndex)), "{r:?}");
        assert!(emit::emit_row(&mut p, r, &s).is_ok(), "{r:?}");
    }
}

/// Every row of [`emit::NIR_ROWS`] is one of the lists above.
#[test]
fn every_nir_row_is_drawn_by_an_equal_reference() {
    let lists: [&[(&str, Row)]; 13] = [
        &LOGIC_16,
        &INOT_16,
        &LOGIC_16_PAIR,
        &FCMP_16,
        &ICMP_16,
        &TRANSC_32,
        &FCLAMP_16,
        &UMAX,
        &UADD_SAT,
        &ULT,
        &EXTRACT_U8,
        &UOPS,
        &LDEXP,
    ];
    for (r, what) in emit::NIR_ROWS {
        assert!(lists.iter().any(|l| l.iter().any(|x| x.1 == r)), "no reference draws {what}");
    }
}
