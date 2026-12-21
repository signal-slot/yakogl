// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_range_analysis.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_range_analysis.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_instr_set.c
// Upstream-Copyright: Copyright (C) 2014, 2018 Intel Corporation (nir_search.c, nir_search.h,
//    nir_range_analysis.c, nir_range_analysis.h, nir_opt_constant_folding.c)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir_instr_set.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The floating-point class analysis the algebraic conditions read
//! (`nir_analyze_fp_class`, nir_range_analysis.c:760-1397): which of twelve
//! classes (negative infinity, below -1, -1, ..., NaN, non-integral) a
//! value can be in.
//!
//! The whole of Mesa's `process_fp_query` is here, every opcode it names,
//! and the same walk: an explicit stack of queries, a source's query pushed
//! before its user is computed (`perform_analysis`, :70-114), so a long
//! chain of values costs scratch, not machine stack. The answers are kept
//! per def until [`FpState::invalidate`], as Mesa's `range_ht` keeps them
//! per `def->index`; nir_search invalidates after every replacement.
//!
//! What it leaves out: the two intrinsics Mesa classifies
//! (`load_typed_buffer_amd`, `load_front_face_fsign`, :702-739) are not in
//! the shader NIR's intrinsic table, so every intrinsic is
//! `FP_CLASS_UNKNOWN` here as in Mesa for the others; the float controls
//! are GL's (execution mode 0), so `nir_is_rounding_mode_rtz` is false.

use super::super::MaliError;
use super::{alu_type, fp, AluType, DefId, InstrId, Kind, NirOp, SamplerDim, Shader, TexOp};
use crate::shaderc::online::arena::{AVec, Arena};

/// `fp_class_bit` and the masks of nir_range_analysis.h:44-75.
pub mod fc {
    pub const NEG_INF: u16 = 1 << 0;
    pub const LT_NEG_ONE: u16 = 1 << 1;
    pub const NEG_ONE: u16 = 1 << 2;
    pub const LT_ZERO_GT_NEG_ONE: u16 = 1 << 3;
    pub const NEG_ZERO: u16 = 1 << 4;
    pub const POS_ZERO: u16 = 1 << 5;
    pub const GT_ZERO_LT_POS_ONE: u16 = 1 << 6;
    pub const POS_ONE: u16 = 1 << 7;
    pub const GT_POS_ONE: u16 = 1 << 8;
    pub const POS_INF: u16 = 1 << 9;
    pub const NAN: u16 = 1 << 10;
    /// A value that can have a fractional part; it adds to the others.
    pub const NON_INTEGRAL: u16 = 1 << 11;
    pub const UNKNOWN: u16 = (1 << 12) - 1;
    pub const ANY_ZERO: u16 = NEG_ZERO | POS_ZERO;
    pub const ANY_INF: u16 = NEG_INF | POS_INF;
    pub const ANY_NEG_FINITE: u16 = LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
    pub const ANY_NEG: u16 = ANY_NEG_FINITE | NEG_INF;
    pub const ANY_POS_FINITE: u16 = GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
    pub const ANY_POS: u16 = ANY_POS_FINITE | POS_INF;
    pub const ANY_FINITE: u16 = ANY_NEG_FINITE | ANY_ZERO | ANY_POS_FINITE;
}

use fc::*;

/// A component of a constant as a float (`nir_const_value_as_float`);
/// None for a bit size without a float type (Mesa's UNREACHABLE).
pub fn const_as_float(bits: u8, v: u64) -> Option<f64> {
    Some(match bits {
        16 => super::fold_helpers::half_to_float(v as u16) as f64,
        32 => f32::from_bits(v as u32) as f64,
        64 => f64::from_bits(v),
        _ => return None,
    })
}

/// The ALU instruction that defines `d` (`nir_def_as_alu`), if it is one.
pub fn alu_of(sh: &Shader, d: DefId) -> Option<(InstrId, NirOp, u8)> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, .. } => Some((i, op, fp_math_ctrl)),
        _ => None,
    }
}

/// `nir_src_is_const`: the def is a load_const's.
pub fn is_const(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::LoadConst { .. })
}

/// `nir_ssa_alu_instr_src_components` (nir.c): the channels an ALU
/// instruction reads of source `n`.
pub fn alu_src_components(sh: &Shader, i: InstrId, op: NirOp, n: usize) -> usize {
    match op.info().input_sizes[n] {
        0 => sh.def(sh.instr(i).def).comps as usize,
        s => s as usize,
    }
}

/// `nir_alu_srcs_equal` (nir_instr_set.c:570-580) of two sources of one
/// instruction.
pub fn alu_srcs_equal(sh: &Shader, i: InstrId, op: NirOp, s1: usize, s2: usize) -> bool {
    let (a, b) = (sh.src(sh.instr_src(i, s1 as u32)), sh.src(sh.instr_src(i, s2 as u32)));
    (0..alu_src_components(sh, i, op, s1)).all(|c| a.swizzle[c] == b.swizzle[c])
        && sh.src_def(sh.instr_src(i, s1 as u32)) == sh.src_def(sh.instr_src(i, s2 as u32))
}

/// `nir_const_value_negative_equal` (nir_instr_set.c:405-444).
fn const_negative_equal(c1: u64, c2: u64, base: u8, bits: u8) -> bool {
    match (base, bits) {
        (alu_type::FLOAT, 16) => {
            let f = super::fold_helpers::half_to_float;
            f(c1 as u16) == -f(c2 as u16)
        }
        (alu_type::FLOAT, 32) => f32::from_bits(c1 as u32) == -f32::from_bits(c2 as u32),
        (alu_type::FLOAT, 64) => f64::from_bits(c1) == -f64::from_bits(c2),
        (alu_type::INT | alu_type::UINT, 8) => c1 as i8 == (c2 as i8).wrapping_neg(),
        (alu_type::INT | alu_type::UINT, 16) => c1 as i16 == (c2 as i16).wrapping_neg(),
        (alu_type::INT | alu_type::UINT, 32) => c1 as i32 == (c2 as i32).wrapping_neg(),
        (alu_type::INT | alu_type::UINT, 64) => c1 as i64 == (c2 as i64).wrapping_neg(),
        _ => false,
    }
}

/// `nir_alu_srcs_negative_equal` (nir_instr_set.c:446-568) of two sources
/// of one instruction, with the source's own input type.
pub fn alu_srcs_negative_equal(sh: &Shader, i: InstrId, op: NirOp, s1: usize, s2: usize) -> bool {
    let base = AluType(op.info().input_types[s1]).base().0;
    let (a, b) = (*sh.src(sh.instr_src(i, s1 as u32)), *sh.src(sh.instr_src(i, s2 as u32)));
    let (da, db) = (sh.src_def(sh.instr_src(i, s1 as u32)), sh.src_def(sh.instr_src(i, s2 as u32)));
    let n = alu_src_components(sh, i, op, s1);
    if is_const(sh, da) {
        if !is_const(sh, db) || sh.def(da).bits != sh.def(db).bits {
            return false;
        }
        let bits = sh.def(da).bits;
        let (ka, kb) = (sh.const_values(sh.def_instr(da)), sh.const_values(sh.def_instr(db)));
        return (0..n).all(|c| const_negative_equal(ka[a.swizzle[c] as usize], kb[b.swizzle[c] as usize], base, bits));
    }
    let neg_op = if base == alu_type::FLOAT { NirOp::Fneg } else { NirOp::Ineg };
    /* get_neg_instr (:395-403) */
    let actual = |d: DefId| -> (bool, DefId, [u8; 16]) {
        match alu_of(sh, d) {
            Some((ni, o, _)) if o == neg_op => {
                let mut swz = [0u8; 16];
                let s = sh.instr_src(ni, 0);
                for (c, w) in swz.iter_mut().enumerate().take(alu_src_components(sh, ni, o, 0)) {
                    *w = sh.src(s).swizzle[c];
                }
                (true, sh.src_def(s), swz)
            }
            _ => {
                let mut swz = [0u8; 16];
                for (c, w) in swz.iter_mut().enumerate().take(sh.def(d).comps as usize) {
                    *w = c as u8;
                }
                (false, d, swz)
            }
        }
    };
    let (n1, d1, w1) = actual(da);
    let (n2, d2, w2) = actual(db);
    if n1 == n2 || d1 != d2 {
        return false;
    }
    (0..n).all(|c| w1[a.swizzle[c] as usize] == w2[b.swizzle[c] as usize])
}

/// `analyze_fp_constant` (nir_range_analysis.c:117-172).
fn analyze_fp_constant(bits: u8, vals: &[u64]) -> Option<u16> {
    let mut r = 0;
    for &x in vals {
        let v = const_as_float(bits, x)?;
        if !v.is_nan() && super::fold_helpers::floor64(v) != v {
            r |= NON_INTEGRAL;
        }
        r |= if v.is_nan() {
            NAN
        } else if v == f64::NEG_INFINITY {
            NEG_INF
        } else if v < -1.0 {
            LT_NEG_ONE
        } else if v == -1.0 {
            NEG_ONE
        } else if v < 0.0 {
            LT_ZERO_GT_NEG_ONE
        } else if v.to_bits() == 0 {
            POS_ZERO
        } else if v == 0.0 {
            NEG_ZERO
        } else if v < 1.0 {
            GT_ZERO_LT_POS_ONE
        } else if v == 1.0 {
            POS_ONE
        } else if v < f64::INFINITY {
            GT_POS_ONE
        } else {
            POS_INF
        };
        /* a denormal may be flushed to zero */
        if v != 0.0 {
            let min = match bits {
                64 => f64::MIN_POSITIVE,
                32 => f32::MIN_POSITIVE as f64,
                _ => 1.0 / 16384.0,
            };
            if v.abs() < min {
                r |= if v < 0.0 { NEG_ZERO } else { POS_ZERO };
            }
        }
    }
    Some(r)
}

/// `fneg_fp_class` (:215-235).
pub fn fneg_fp_class(src: u16) -> u16 {
    let mut r = src & (NAN | NON_INTEGRAL);
    for (n, p) in [
        (NEG_INF, POS_INF),
        (LT_NEG_ONE, GT_POS_ONE),
        (NEG_ONE, POS_ONE),
        (LT_ZERO_GT_NEG_ONE, GT_ZERO_LT_POS_ONE),
        (NEG_ZERO, POS_ZERO),
    ] {
        if src & p != 0 {
            r |= n;
        }
        if src & n != 0 {
            r |= p;
        }
    }
    r
}

/// `fmul_fp_class` (:237-434); `mulz` for `fmulz`, whose 0 times
/// anything is +0.
fn fmul_fp_class(left: u16, right: u16, mulz: bool, src_eq: bool, src_neg_eq: bool) -> u16 {
    if left == UNKNOWN && right == UNKNOWN && !src_eq && !src_neg_eq {
        return UNKNOWN;
    }
    let zero_nan = if mulz { POS_ZERO } else { NAN };
    let mut r = 0;
    if left & NAN != 0 {
        if right & ANY_ZERO != 0 {
            r |= zero_nan;
        }
        if right & (ANY_NEG | ANY_POS | NAN) != 0 {
            r |= NAN;
        }
    }
    if left & NEG_INF != 0 {
        if right & ANY_ZERO != 0 {
            r |= zero_nan;
        }
        if right & ANY_NEG != 0 {
            r |= POS_INF;
        }
        if right & ANY_POS != 0 {
            r |= NEG_INF;
        }
        if right & NAN != 0 {
            r |= NAN;
        }
    }
    if left & POS_INF != 0 {
        if right & ANY_ZERO != 0 {
            r |= zero_nan;
        }
        if right & ANY_POS != 0 {
            r |= POS_INF;
        }
        if right & ANY_NEG != 0 {
            r |= NEG_INF;
        }
        if right & NAN != 0 {
            r |= NAN;
        }
    }
    if left & ANY_NEG_FINITE != 0 {
        if right & POS_ZERO != 0 {
            r |= if mulz { POS_ZERO } else { NEG_ZERO };
        }
        r |= fneg_fp_class(right & (NEG_ZERO | POS_INF | NEG_INF | NAN));
    }
    if left & ANY_POS_FINITE != 0 {
        if right & NEG_ZERO != 0 {
            r |= if mulz { POS_ZERO } else { NEG_ZERO };
        }
        r |= right & (POS_ZERO | POS_INF | NEG_INF | NAN);
    }
    if left & LT_NEG_ONE != 0 {
        if right & LT_NEG_ONE != 0 {
            r |= POS_INF | GT_POS_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= GT_POS_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
        if right & GT_POS_ONE != 0 {
            r |= NEG_INF | LT_NEG_ONE;
        }
        if right & POS_ONE != 0 {
            r |= LT_NEG_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
    }
    if left & GT_POS_ONE != 0 {
        if right & GT_POS_ONE != 0 {
            r |= POS_INF | GT_POS_ONE;
        }
        if right & POS_ONE != 0 {
            r |= GT_POS_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
        if right & LT_NEG_ONE != 0 {
            r |= NEG_INF | LT_NEG_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= LT_NEG_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
    }
    if left & NEG_ONE != 0 {
        r |= fneg_fp_class(right & !ANY_ZERO);
    }
    if left & POS_ONE != 0 {
        r |= right & !ANY_ZERO;
    }
    if left & LT_ZERO_GT_NEG_ONE != 0 {
        if right & LT_NEG_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= POS_ZERO | GT_ZERO_LT_POS_ONE;
        }
        if right & GT_POS_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
        if right & POS_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= NEG_ZERO | LT_ZERO_GT_NEG_ONE;
        }
    }
    if left & GT_ZERO_LT_POS_ONE != 0 {
        if right & GT_POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
        if right & POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= POS_ZERO | GT_ZERO_LT_POS_ONE;
        }
        if right & LT_NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= NEG_ZERO | LT_ZERO_GT_NEG_ONE;
        }
    }
    if left & NEG_ZERO != 0 {
        if mulz {
            r |= POS_ZERO;
        } else {
            if right & (ANY_INF | NAN) != 0 {
                r |= NAN;
            }
            if right & (ANY_NEG_FINITE | NEG_ZERO) != 0 {
                r |= POS_ZERO;
            }
            if right & (ANY_POS_FINITE | POS_ZERO) != 0 {
                r |= NEG_ZERO;
            }
        }
    }
    if left & POS_ZERO != 0 {
        if mulz {
            r |= POS_ZERO;
        } else {
            if right & (ANY_INF | NAN) != 0 {
                r |= NAN;
            }
            if right & (ANY_POS_FINITE | POS_ZERO) != 0 {
                r |= POS_ZERO;
            }
            if right & (ANY_NEG_FINITE | NEG_ZERO) != 0 {
                r |= NEG_ZERO;
            }
        }
    }
    if src_eq || src_neg_eq {
        /* x * x and x * -x make no new +-1 */
        if left & (POS_ONE | NEG_ONE) == 0 {
            r &= !(POS_ONE | NEG_ONE);
        }
        if src_eq {
            r &= !(ANY_NEG | NEG_ZERO);
        } else if mulz {
            r &= !ANY_POS;
        } else {
            r &= !(ANY_POS | POS_ZERO);
        }
    }
    integral_rule(left | right, r)
}

/// The last step of `fmul_fp_class` and `fadd_fp_class`: a fraction only
/// from a fractional source.
fn integral_rule(sources: u16, mut r: u16) -> u16 {
    if sources & NON_INTEGRAL != 0 {
        if r & (LT_NEG_ONE | LT_ZERO_GT_NEG_ONE | GT_ZERO_LT_POS_ONE | GT_POS_ONE) != 0 {
            r |= NON_INTEGRAL;
        }
    } else {
        r &= !(LT_ZERO_GT_NEG_ONE | GT_ZERO_LT_POS_ONE);
    }
    r
}

/// `fadd_fp_class` (:436-600).
fn fadd_fp_class(left: u16, right: u16) -> u16 {
    if left == UNKNOWN && right == UNKNOWN {
        return UNKNOWN;
    }
    let mut r = (left | right) & NAN;
    if left & NEG_INF != 0 {
        if right & POS_INF != 0 {
            r |= NAN;
        }
        if right & (ANY_FINITE | NEG_INF) != 0 {
            r |= NEG_INF;
        }
    }
    if left & POS_INF != 0 {
        if right & NEG_INF != 0 {
            r |= NAN;
        }
        if right & (ANY_FINITE | POS_INF) != 0 {
            r |= POS_INF;
        }
    }
    if left & LT_NEG_ONE != 0 {
        r |= right & ANY_INF;
        if right & LT_NEG_ONE != 0 {
            r |= NEG_INF | LT_NEG_ONE;
        }
        if right & (NEG_ONE | LT_ZERO_GT_NEG_ONE | ANY_ZERO) != 0 {
            r |= LT_NEG_ONE;
        }
        if right & (GT_ZERO_LT_POS_ONE | POS_ONE) != 0 {
            r |= LT_NEG_ONE | NEG_ONE | LT_ZERO_GT_NEG_ONE;
        }
        if right & GT_POS_ONE != 0 {
            r |= ANY_FINITE;
        }
    }
    if left & GT_POS_ONE != 0 {
        r |= right & ANY_INF;
        if right & GT_POS_ONE != 0 {
            r |= POS_INF | GT_POS_ONE;
        }
        if right & (POS_ONE | GT_ZERO_LT_POS_ONE | ANY_ZERO) != 0 {
            r |= GT_POS_ONE;
        }
        if right & (LT_ZERO_GT_NEG_ONE | NEG_ONE) != 0 {
            r |= GT_POS_ONE | POS_ONE | GT_ZERO_LT_POS_ONE;
        }
        if right & LT_NEG_ONE != 0 {
            r |= ANY_FINITE;
        }
    }
    if left & NEG_ONE != 0 {
        r |= right & ANY_INF;
        if right & (LT_NEG_ONE | NEG_ONE | LT_ZERO_GT_NEG_ONE) != 0 {
            r |= LT_NEG_ONE;
        }
        if right & (LT_ZERO_GT_NEG_ONE | ANY_ZERO | GT_ZERO_LT_POS_ONE) != 0 {
            r |= NEG_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE;
        }
        if right & POS_ONE != 0 {
            r |= POS_ZERO;
        }
        if right & GT_POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
    }
    if left & POS_ONE != 0 {
        r |= right & ANY_INF;
        if right & (GT_POS_ONE | POS_ONE | GT_ZERO_LT_POS_ONE) != 0 {
            r |= GT_POS_ONE;
        }
        if right & (GT_ZERO_LT_POS_ONE | ANY_ZERO | LT_ZERO_GT_NEG_ONE) != 0 {
            r |= POS_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= POS_ZERO;
        }
        if right & LT_NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
    }
    if left & LT_ZERO_GT_NEG_ONE != 0 {
        r |= right & ANY_INF;
        if right & LT_NEG_ONE != 0 {
            r |= LT_NEG_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= LT_NEG_ONE | NEG_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= LT_NEG_ONE | NEG_ONE | LT_ZERO_GT_NEG_ONE;
        }
        if right & ANY_ZERO != 0 {
            r |= LT_ZERO_GT_NEG_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | ANY_ZERO | GT_ZERO_LT_POS_ONE;
        }
        if right & POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE;
        }
        if right & GT_POS_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE;
        }
    }
    if left & GT_ZERO_LT_POS_ONE != 0 {
        r |= right & ANY_INF;
        if right & GT_POS_ONE != 0 {
            r |= GT_POS_ONE;
        }
        if right & POS_ONE != 0 {
            r |= GT_POS_ONE | POS_ONE;
        }
        if right & GT_ZERO_LT_POS_ONE != 0 {
            r |= GT_POS_ONE | POS_ONE | GT_ZERO_LT_POS_ONE;
        }
        if right & ANY_ZERO != 0 {
            r |= GT_ZERO_LT_POS_ONE;
        }
        if right & LT_ZERO_GT_NEG_ONE != 0 {
            r |= GT_ZERO_LT_POS_ONE | ANY_ZERO | LT_ZERO_GT_NEG_ONE;
        }
        if right & NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE;
        }
        if right & LT_NEG_ONE != 0 {
            r |= LT_ZERO_GT_NEG_ONE | NEG_ONE | LT_NEG_ONE;
        }
    }
    if left & NEG_ZERO != 0 {
        r |= right;
    }
    if left & POS_ZERO != 0 {
        r |= right & !NEG_ZERO;
        if right & NEG_ZERO != 0 {
            r |= POS_ZERO;
        }
    }
    integral_rule(left | right, r)
}

/// `frcp_fp_class` (:602-634).
fn frcp_fp_class(src: u16) -> u16 {
    let mut r = src & NAN;
    if src & NEG_INF != 0 {
        r |= NEG_ZERO;
    }
    if src & POS_INF != 0 {
        r |= POS_ZERO;
    }
    if src & NEG_ZERO != 0 {
        r |= NEG_INF;
    }
    if src & POS_ZERO != 0 {
        r |= POS_INF;
    }
    if src & NEG_ONE != 0 {
        r |= NEG_ONE;
    }
    if src & POS_ONE != 0 {
        r |= POS_ONE;
    }
    if src & LT_NEG_ONE != 0 {
        r |= LT_ZERO_GT_NEG_ONE | NEG_ZERO | NON_INTEGRAL;
    }
    if src & GT_POS_ONE != 0 {
        r |= GT_ZERO_LT_POS_ONE | POS_ZERO | NON_INTEGRAL;
    }
    if src & LT_ZERO_GT_NEG_ONE != 0 {
        r |= LT_NEG_ONE | NEG_INF | NON_INTEGRAL;
    }
    if src & GT_ZERO_LT_POS_ONE != 0 {
        r |= GT_POS_ONE | POS_INF | NON_INTEGRAL;
    }
    r
}

/// `fsqrt_fp_class` (:636-654).
fn fsqrt_fp_class(src: u16) -> u16 {
    let mut r = src & (NAN | ANY_ZERO);
    if src & ANY_NEG != 0 {
        r |= NAN;
    }
    if src & GT_ZERO_LT_POS_ONE != 0 {
        r |= GT_ZERO_LT_POS_ONE | NON_INTEGRAL;
    }
    if src & POS_ONE != 0 {
        r |= POS_ONE;
    }
    if src & GT_POS_ONE != 0 {
        r |= GT_POS_ONE | POS_ONE | NON_INTEGRAL;
    }
    if src & POS_INF != 0 {
        r |= POS_INF;
    }
    r
}

/// `fmin_part` (:656-667): the classes of `value` not above the highest
/// class of `upper`.
fn fmin_part(upper: u16, value: u16) -> u16 {
    let m = ANY_NEG | ANY_ZERO | ANY_POS;
    let (upper, value) = (upper & m, value & m);
    /* util_last_bit: works for 0 too */
    let last = 16 - upper.leading_zeros();
    value & ((1u32 << last) - 1) as u16
}

/// `fmin_fp_class` (:669-691).
fn fmin_fp_class(left: u16, right: u16) -> u16 {
    let mut r = 0;
    if left & NAN != 0 {
        r |= right;
    }
    if right & NAN != 0 {
        r |= left;
    }
    r |= fmin_part(left, right);
    r |= fmin_part(right, left);
    if (left | right) & NON_INTEGRAL != 0
        && r & (LT_NEG_ONE | LT_ZERO_GT_NEG_ONE | GT_ZERO_LT_POS_ONE | GT_POS_ONE) != 0
    {
        r |= NON_INTEGRAL;
    }
    r
}

/// `handle_sz` (:693-700): without `preserve_signed_zero`, a zero may be
/// either zero.
fn handle_sz(fp_math_ctrl: u8, src: u16) -> u16 {
    if fp_math_ctrl & fp::PRESERVE_SIGNED_ZERO != 0 || src & ANY_ZERO == 0 {
        src
    } else {
        src | ANY_ZERO
    }
}

/// The opcodes whose class reads one source's (`process_fp_query`'s first
/// switch, :785-848), two, or three; None for the others.
fn fp_srcs(op: NirOp) -> usize {
    use NirOp::*;
    match op {
        Bcsel => 2,
        Mov | Fabs | Fexp2 | Flog2 | Frcp | Fsqrt | Frsq | Fneg | Fsat | Fsign | Ffloor | Fceil | Ftrunc
        | FroundEven | Ffract | Fsin | Fcos | FsinNormalized2Pi | FcosNormalized2Pi | F2f16 | F2f16Rtz | F2f16Rtne
        | F2f32 | F2f64 | Fdot2 | Fdot3 | Fdot4 | Fdot8 | Fdot16 | Fdot2Replicated | Fdot3Replicated
        | Fdot4Replicated | Fdot8Replicated | Fdot16Replicated => 1,
        Fadd | Fsub | Fmax | Fmin | Fmul | FmulRtz | Fmulz | Fpow | Vec2 => 2,
        Ffma | FfmaWeak | Ffmaz | Fmad | Fmadz | Flrp => 3,
        _ => 0,
    }
}

/// The ALU part of `process_fp_query` (:849-1373), from the classes of the
/// sources `s` (in source order; bcsel's are its sources 1 and 2).
fn alu_fp_class(sh: &Shader, i: InstrId, op: NirOp, fp_math_ctrl: u8, s: &[u16; 3]) -> u16 {
    use NirOp::*;
    let def = sh.def(sh.instr(i).def);
    let src_bits = |n: u32| sh.def(sh.src_def(sh.instr_src(i, n))).bits;
    let mut r = UNKNOWN;
    match op {
        B2i16 | B2i32 | B2i64 => r = POS_ZERO | GT_ZERO_LT_POS_ONE,
        B2f16 | B2f32 | B2f64 => r = POS_ZERO | POS_ONE,
        Vec2 | Bcsel => r = s[0] | s[1],
        I2f16 | I2f32 | I2f64 => {
            r &= !(NAN | NON_INTEGRAL | GT_ZERO_LT_POS_ONE | LT_ZERO_GT_NEG_ONE | NEG_ZERO);
            if def.bits > 16 || src_bits(0) <= 16 {
                r &= !ANY_INF;
            }
        }
        U2f16 | U2f32 | U2f64 => {
            r &= !(NAN | NON_INTEGRAL | GT_ZERO_LT_POS_ONE | NEG_ZERO | ANY_NEG);
            if def.bits > 16 || src_bits(0) < 16 {
                r &= !ANY_INF;
            }
        }
        F2f16 | F2f16Rtz | F2f16Rtne | F2f32 | F2f64 => {
            r = handle_sz(fp_math_ctrl, s[0]);
            if src_bits(0) > def.bits {
                /* GL's execution mode: nir_is_rounding_mode_rtz is false */
                let rtz = op == F2f16Rtz;
                if r & LT_NEG_ONE != 0 {
                    if !rtz {
                        r |= NEG_INF;
                    }
                    r |= NEG_ONE;
                }
                if r & GT_POS_ONE != 0 {
                    if !rtz {
                        r |= POS_INF;
                    }
                    r |= POS_ONE;
                }
                if r & LT_ZERO_GT_NEG_ONE != 0 {
                    if !rtz {
                        r |= NEG_ONE;
                    }
                    r |= NEG_ZERO;
                }
                if r & GT_ZERO_LT_POS_ONE != 0 {
                    if !rtz {
                        r |= POS_ONE;
                    }
                    r |= POS_ZERO;
                }
            }
        }
        Fneg => r = fneg_fp_class(s[0]),
        Fabs => {
            r = s[0];
            r |= fneg_fp_class(r & (ANY_NEG | NEG_ZERO));
            r &= !(ANY_NEG | NEG_ZERO);
        }
        Fadd => r = fadd_fp_class(s[0], s[1]),
        Fsub => r = fadd_fp_class(s[0], fneg_fp_class(s[1])),
        Fexp2 => {
            let src = s[0];
            r = 0;
            if src & NEG_INF != 0 {
                r |= POS_ZERO;
            }
            if src & LT_NEG_ONE != 0 {
                r |= POS_ZERO | GT_ZERO_LT_POS_ONE | NON_INTEGRAL;
            }
            if src & (NEG_ONE | LT_ZERO_GT_NEG_ONE) != 0 {
                r |= GT_ZERO_LT_POS_ONE | NON_INTEGRAL;
            }
            if src & (LT_ZERO_GT_NEG_ONE | ANY_ZERO | GT_ZERO_LT_POS_ONE) != 0 {
                r |= POS_ONE;
            }
            if src & (GT_ZERO_LT_POS_ONE | POS_ONE) != 0 {
                r |= GT_POS_ONE;
            }
            if src & GT_POS_ONE != 0 {
                r |= GT_POS_ONE | POS_INF;
            }
            if src & POS_INF != 0 {
                r |= POS_INF;
            }
            if src & NON_INTEGRAL != 0 {
                r |= NON_INTEGRAL;
            }
            if src & NAN != 0 {
                r |= NAN;
            }
        }
        Flog2 => {
            r = 0;
            if s[0] & (ANY_NEG | NAN) != 0 {
                r |= NAN;
            }
            if s[0] & ANY_ZERO != 0 {
                r |= NEG_INF;
            }
            if s[0] & GT_ZERO_LT_POS_ONE != 0 {
                r |= ANY_NEG | NON_INTEGRAL;
            }
            if s[0] & POS_ONE != 0 {
                r |= POS_ZERO;
            }
            if s[0] & GT_POS_ONE != 0 {
                r |= GT_ZERO_LT_POS_ONE | POS_ONE | GT_POS_ONE | NON_INTEGRAL;
            }
            if s[0] & POS_INF != 0 {
                r |= POS_INF;
            }
        }
        Fmax => r = fneg_fp_class(fmin_fp_class(fneg_fp_class(s[0]), fneg_fp_class(s[1]))),
        Fmin => r = fmin_fp_class(s[0], s[1]),
        Fmul | FmulRtz | Fmulz => {
            let src_eq = alu_srcs_equal(sh, i, op, 0, 1);
            let d0 = sh.src_def(sh.instr_src(i, 0));
            let src_neg_eq = !is_const(sh, d0) && alu_srcs_negative_equal(sh, i, op, 0, 1);
            r = fmul_fp_class(s[0], s[1], op == Fmulz, src_eq, src_neg_eq);
        }
        Frcp => {
            if def.bits < 64 {
                r = frcp_fp_class(handle_sz(fp_math_ctrl, s[0]));
            }
        }
        Mov => r = s[0],
        Fsat => {
            r = s[0];
            if r & (ANY_NEG | NEG_ZERO | NAN) != 0 {
                r &= !(ANY_NEG | NEG_ZERO | NAN);
                r |= POS_ZERO;
            }
            if r & (GT_POS_ONE | POS_INF) != 0 {
                r &= !(GT_POS_ONE | POS_INF);
                r |= POS_ONE;
            }
            if r & GT_ZERO_LT_POS_ONE == 0 {
                r &= !NON_INTEGRAL;
            }
        }
        Fsign => {
            r = 0;
            if s[0] & ANY_NEG != 0 {
                r |= NEG_ONE;
            }
            if s[0] & ANY_ZERO != 0 {
                r |= ANY_ZERO;
            }
            if s[0] & ANY_POS != 0 {
                r |= POS_ONE;
            }
            if s[0] & NAN != 0 {
                r |= NEG_ONE | ANY_ZERO | POS_ONE;
            }
        }
        Fsqrt => {
            if def.bits < 64 {
                r = fsqrt_fp_class(s[0]);
            }
        }
        Frsq => {
            if def.bits < 64 {
                r = frcp_fp_class(fsqrt_fp_class(handle_sz(fp_math_ctrl, s[0])));
            }
        }
        Ffloor | Fceil | Ftrunc | FroundEven => {
            r = s[0];
            if r & NON_INTEGRAL != 0 {
                let (lt_neg_one, lt_zero, gt_zero, gt_pos_one) = match op {
                    Ffloor => (0, NEG_ONE, POS_ZERO, POS_ONE),
                    Fceil => (NEG_ONE, NEG_ZERO, POS_ONE, 0),
                    Ftrunc => (NEG_ONE, NEG_ZERO, POS_ZERO, POS_ONE),
                    _ => (NEG_ONE, NEG_ZERO | NEG_ONE, POS_ZERO | POS_ONE, POS_ONE),
                };
                if r & LT_NEG_ONE != 0 {
                    r |= lt_neg_one;
                }
                if r & LT_ZERO_GT_NEG_ONE != 0 {
                    r |= lt_zero;
                }
                if r & GT_ZERO_LT_POS_ONE != 0 {
                    r |= gt_zero;
                }
                if r & GT_POS_ONE != 0 {
                    r |= gt_pos_one;
                }
                r &= !(NON_INTEGRAL | LT_ZERO_GT_NEG_ONE | GT_ZERO_LT_POS_ONE);
            }
        }
        Ffract => {
            r = 0;
            if s[0] & (ANY_INF | NAN) != 0 {
                r |= NAN;
            }
            if s[0] & NON_INTEGRAL != 0 {
                r |= GT_ZERO_LT_POS_ONE | NON_INTEGRAL;
            }
            if s[0] & LT_ZERO_GT_NEG_ONE != 0 {
                r |= POS_ONE;
            }
            if s[0] & (LT_NEG_ONE | NEG_ONE | ANY_ZERO | POS_ONE | GT_POS_ONE) != 0 {
                r |= POS_ZERO;
            }
        }
        Fsin | Fcos | FsinNormalized2Pi | FcosNormalized2Pi => {
            r = NEG_ONE | LT_ZERO_GT_NEG_ONE | ANY_ZERO | GT_ZERO_LT_POS_ONE | POS_ONE | NON_INTEGRAL;
            if s[0] & (NAN | ANY_INF) != 0 {
                r |= NAN;
            }
        }
        Fdot2 | Fdot3 | Fdot4 | Fdot8 | Fdot16 | Fdot2Replicated | Fdot3Replicated | Fdot4Replicated
        | Fdot8Replicated | Fdot16Replicated => {
            r = if alu_srcs_equal(sh, i, op, 0, 1) {
                ANY_POS | POS_ZERO
            } else if alu_srcs_negative_equal(sh, i, op, 0, 1) {
                ANY_NEG | NEG_ZERO
            } else {
                UNKNOWN
            };
            if s[0] & NAN != 0 {
                r |= NAN;
            }
            if s[0] & NON_INTEGRAL != 0 {
                r |= NON_INTEGRAL;
            }
        }
        Fpow => {
            let (left, right) = (s[0], s[1]);
            if right & (ANY_NEG | ANY_POS) == 0 {
                r = ANY_POS;
            } else if left & (ANY_NEG | NEG_ZERO) != 0 {
                r = UNKNOWN;
            } else {
                r = ANY_POS | ANY_ZERO;
                if right & (ANY_NEG | NON_INTEGRAL) != 0 || left & NON_INTEGRAL != 0 {
                    r |= NON_INTEGRAL;
                }
            }
            r |= NAN;
        }
        Fmad | Fmadz | Ffma | Ffmaz => {
            let mulz = matches!(op, Ffmaz | Fmadz);
            let src_eq = alu_srcs_equal(sh, i, op, 0, 1);
            let d0 = sh.src_def(sh.instr_src(i, 0));
            let src_neg_eq = !is_const(sh, d0) && alu_srcs_negative_equal(sh, i, op, 0, 1);
            r = fadd_fp_class(fmul_fp_class(s[0], s[1], mulz, src_eq, src_neg_eq), s[2]);
            /* fma(a, b, +0.0) is -0.0 when a * b underflows */
            let underflow = (s[0] & LT_ZERO_GT_NEG_ONE != 0 && s[1] & GT_ZERO_LT_POS_ONE != 0)
                || (s[1] & LT_ZERO_GT_NEG_ONE != 0 && s[0] & GT_ZERO_LT_POS_ONE != 0);
            if !src_eq && underflow && s[2] & POS_ZERO != 0 {
                r |= NEG_ZERO;
            }
        }
        Flrp => {
            let inner = fadd_fp_class(s[1], fneg_fp_class(s[0]));
            r = fadd_fp_class(s[0], fmul_fp_class(s[2], inner, false, false, false));
            r |= NAN;
        }
        _ => {}
    }
    if AluType(op.info().output_type).base().0 == alu_type::FLOAT {
        r = handle_sz(fp_math_ctrl, r);
    }
    r
}

/// `tex_fp_class` (:741-758).
fn tex_fp_class(sh: &Shader, n: u32) -> u16 {
    let t = sh.tex(n);
    if !t.is_shadow {
        return UNKNOWN;
    }
    let mut r = POS_ZERO | POS_ONE;
    if t.op != TexOp::Tg4 || t.dim == SamplerDim::Cube {
        r |= GT_ZERO_LT_POS_ONE | NON_INTEGRAL;
    }
    r
}

/// One query of `perform_analysis`: the def, how many source queries it
/// pushed (0 before its first visit), and where its result goes.
#[derive(Clone, Copy)]
struct Query {
    def: DefId,
    pushed: u32,
    result: u32,
}

/// `nir_fp_analysis_state` and the two stacks of `perform_analysis`, in
/// the scratch arena. One lives for one algebraic pass.
pub struct FpState<'a> {
    /// Per def (by [`DefId`]): the class and the generation that computed
    /// it; an older generation is no answer.
    cache: AVec<'a, (u32, u16)>,
    generation: u32,
    queries: AVec<'a, Query>,
    results: AVec<'a, u16>,
}

impl<'a> FpState<'a> {
    /// `nir_create_fp_analysis_state`.
    pub fn new() -> FpState<'a> {
        FpState { cache: AVec::new(), generation: 1, queries: AVec::new(), results: AVec::new() }
    }

    /// `nir_free_fp_analysis_state`: the scratch back to the arena.
    pub fn release(self, a: &Arena<'a>) {
        self.results.release(a);
        self.queries.release(a);
        self.cache.release(a);
    }

    /// `nir_invalidate_fp_analysis_state`: forget every answer.
    pub fn invalidate(&mut self) {
        self.generation += 1;
    }

    fn lookup(&self, d: DefId) -> Option<u16> {
        match self.cache.as_slice().get(d.0 as usize) {
            Some(&(g, c)) if g == self.generation => Some(c),
            _ => None,
        }
    }

    fn insert(&mut self, sh: &Shader<'_, 'a>, d: DefId, c: u16) -> Result<(), MaliError> {
        while self.cache.len() <= d.0 as usize {
            self.cache.push(sh.arena, (0, 0)).map_err(|_| MaliError::OutOfScratch)?;
        }
        self.cache[d.0 as usize] = (self.generation, c);
        Ok(())
    }

    fn push(&mut self, sh: &Shader<'_, 'a>, def: DefId) -> Result<(), MaliError> {
        let result = self.results.len() as u32;
        self.results.push(sh.arena, 0).map_err(|_| MaliError::OutOfScratch)?;
        self.queries.push(sh.arena, Query { def, pushed: 0, result }).map_err(|_| MaliError::OutOfScratch)
    }

    /// `nir_analyze_fp_class` (:1378-1397): the classes `d` can be in.
    pub fn analyze(&mut self, sh: &Shader<'_, 'a>, d: DefId) -> Result<u16, MaliError> {
        self.push(sh, d)?;
        while let Some(&q) = self.queries.as_slice().last() {
            if q.pushed == 0 {
                if let Some(c) = self.lookup(q.def) {
                    self.results[q.result as usize] = c;
                    self.queries.pop();
                    continue;
                }
            }
            /* the sources' results are the last `pushed` ones, in push order */
            let mut src = [0u16; 3];
            let n = q.pushed as usize;
            let top = self.results.len();
            src[..n].copy_from_slice(&self.results.as_slice()[top - n..]);
            for _ in 0..n {
                self.results.pop();
            }
            let before = self.queries.len();
            let r = self.process(sh, q, &src)?;
            if self.queries.len() > before {
                self.queries[before - 1].pushed = (self.queries.len() - before) as u32;
                continue;
            }
            self.results[q.result as usize] = r;
            self.insert(sh, q.def, r)?;
            self.queries.pop();
        }
        let r = self.results.pop().unwrap_or(UNKNOWN);
        debug_assert!(self.results.is_empty());
        Ok(r)
    }

    /// `process_fp_query` (:760-1376): the class of `q.def`, or its source
    /// queries pushed on its first visit.
    fn process(&mut self, sh: &Shader<'_, 'a>, q: Query, src: &[u16; 3]) -> Result<u16, MaliError> {
        let i = sh.def_instr(q.def);
        let (op, fp_math_ctrl) = match sh.instr(i).kind {
            Kind::LoadConst { .. } => {
                let bits = sh.def(q.def).bits;
                /* Mesa's UNREACHABLE for a constant without a float size */
                return analyze_fp_constant(bits, sh.const_values(i)).ok_or(MaliError::Arithmetic);
            }
            Kind::Intrinsic { .. } => return Ok(UNKNOWN),
            Kind::Tex(n) => return Ok(tex_fp_class(sh, n)),
            Kind::Alu { op, fp_math_ctrl, .. } => (op, fp_math_ctrl),
            _ => return Ok(UNKNOWN),
        };
        if q.pushed == 0 {
            let n = fp_srcs(op);
            if n != 0 {
                /* bcsel's classes are those of its sources 1 and 2 */
                let first = if op == NirOp::Bcsel { 1 } else { 0 };
                for k in first..first + n {
                    self.push(sh, sh.src_def(sh.instr_src(i, k as u32)))?;
                }
                return Ok(0);
            }
        }
        Ok(alu_fp_class(sh, i, op, fp_math_ctrl, src))
    }
}

impl Default for FpState<'_> {
    fn default() -> Self {
        Self::new()
    }
}
