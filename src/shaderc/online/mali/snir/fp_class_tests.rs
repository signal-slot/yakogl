// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fp class analysis (fp_class.rs) on hand-built values. Each
//! expected class is worked out from nir_range_analysis.c's code for that
//! case (the line is named); the algebraic cases of search_tests.rs check
//! the analysis through Mesa's own dumps.

extern crate std;

use super::fp_class::fc::*;
use super::fp_class::FpState;
use super::*;
use crate::shaderc::online::arena::Arena;

fn f32c(b: &mut Builder, v: f32) -> DefId {
    b.imm_f32(v).unwrap()
}

/// `analyze_fp_constant` (:117-172): one class a component, the denormal
/// also a zero, a fraction non-integral.
#[test]
fn constants_take_the_class_of_each_component() {
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = sh.after_impl();
    let mut b = Builder::at(&mut sh, c);
    let half = f32c(&mut b, 0.5);
    let nz = f32c(&mut b, -0.0);
    let den = f32c(&mut b, 1e-40);
    let nan = f32c(&mut b, f32::NAN);
    let ninf = f32c(&mut b, f32::NEG_INFINITY);
    let two = f32c(&mut b, 2.0);
    let vec = b.load_const(32, &[(-1.0f32).to_bits() as u64, 3.5f32.to_bits() as u64]).unwrap();
    let h16 = b.load_const(16, &[0x3800]).unwrap();
    let mut fp = FpState::new();
    let mut class = |d| fp.analyze(&sh, d).unwrap();
    assert_eq!(class(half), GT_ZERO_LT_POS_ONE | NON_INTEGRAL);
    assert_eq!(class(nz), NEG_ZERO);
    assert_eq!(class(den), GT_ZERO_LT_POS_ONE | NON_INTEGRAL | POS_ZERO);
    assert_eq!(class(nan), NAN);
    assert_eq!(class(ninf), NEG_INF);
    assert_eq!(class(two), GT_POS_ONE);
    assert_eq!(class(vec), NEG_ONE | GT_POS_ONE | NON_INTEGRAL);
    assert_eq!(class(h16), GT_ZERO_LT_POS_ONE | NON_INTEGRAL);
}

/// `fmul_fp_class` with `src_eq` (:400-410): x * x is not negative; with
/// `src_neg_eq`, x * -x is not positive. `handle_sz` (:693-700) then gives
/// back both zeros, the instruction not preserving the sign of zero.
#[test]
fn a_square_is_not_negative() {
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = sh.after_impl();
    let mut b = Builder::at(&mut sh, c);
    let x = b.undef(1, 32).unwrap();
    let sq = b.alu(NirOp::Fmul, &[x.into(), x.into()]).unwrap();
    let nx = b.alu(NirOp::Fneg, &[x.into()]).unwrap();
    let nsq = b.alu(NirOp::Fmul, &[x.into(), nx.into()]).unwrap();
    let sat = b.alu(NirOp::Fsat, &[x.into()]).unwrap();
    let mut fp = FpState::new();
    assert_eq!(fp.analyze(&sh, x).unwrap(), UNKNOWN);
    assert_eq!(fp.analyze(&sh, sq).unwrap(), ANY_POS | ANY_ZERO | NAN | NON_INTEGRAL);
    assert_eq!(fp.analyze(&sh, nsq).unwrap(), ANY_NEG | ANY_ZERO | NAN | NON_INTEGRAL);
    /* fsat (:1058-1077): max(+0, x) and min(+1, x) */
    assert_eq!(fp.analyze(&sh, sat).unwrap(), ANY_ZERO | GT_ZERO_LT_POS_ONE | POS_ONE | NON_INTEGRAL);
}

/// `perform_analysis` (:70-114) keeps its queries on a stack in the
/// arena, so a chain of thousands of values costs no machine stack:
/// 1 + 1 + ... stays above one (`fadd_fp_class`, :529-546, integral).
#[test]
fn a_long_chain_is_walked_without_recursion() {
    let mut buf = std::vec![0u8; 1 << 22];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = sh.after_impl();
    let mut b = Builder::at(&mut sh, c);
    let one = f32c(&mut b, 1.0);
    let mut x = one;
    for _ in 0..5000 {
        x = b.alu(NirOp::Fadd, &[x.into(), one.into()]).unwrap();
    }
    let mut fp = FpState::new();
    assert_eq!(fp.analyze(&sh, x).unwrap(), GT_POS_ONE);
}

/// The answers are kept until `invalidate` (`nir_invalidate_fp_analysis_state`),
/// as nir_search does after each replacement.
#[test]
fn invalidate_forgets_the_answers() {
    let mut buf = std::vec![0u8; 1 << 16];
    let arena = Arena::new(&mut buf);
    let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
    let c = sh.after_impl();
    let mut b = Builder::at(&mut sh, c);
    let x = b.undef(1, 32).unwrap();
    let two = f32c(&mut b, 2.0);
    let n = b.alu(NirOp::Fneg, &[x.into()]).unwrap();
    let mut fp = FpState::new();
    assert_eq!(fp.analyze(&sh, n).unwrap(), UNKNOWN);
    let s = sh.instr_src(sh.def_instr(n), 0);
    sh.src_rewrite(s, two);
    assert_eq!(fp.analyze(&sh, n).unwrap(), UNKNOWN, "the old answer is kept");
    fp.invalidate();
    assert_eq!(fp.analyze(&sh, n).unwrap(), LT_NEG_ONE);
}
