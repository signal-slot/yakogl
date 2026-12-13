// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Integer constant folding ([`fold_int`]) as NIR's front end folds.

use super::*;

pub(super) fn is_zero(v: Val) -> bool {
    matches!(v, Val::Const(F32_ZERO | F32_NEG_ZERO))
}

/// A float constant the folding may compute with: finite, and normal or
/// zero (NIR folds subnormals under the shader's denorm mode, which is not
/// transcribed).
pub(in super::super) fn plain(bits: u32) -> bool {
    let e = (bits >> 23) & 0xff;
    e != 0xff && (e != 0 || bits & 0x7f_ffff == 0)
}

/// `nir_opt_constant_folding` (`nir_constant_expressions.py`) of the
/// integer [`Alu`] operations on constant operands `k` whose folded shapes
/// a reference draws byte-equal, the result of `bits` bits: the explicit
/// level's `f2i16` of a finite float in range and its `u2u32`
/// (`build_sfixed_8_8` on a constant, [`Nir::sfixed_8_8`]:
/// `textureCubeLod(a, d, 6.5)`'s 8.8 level `0x680`,
/// deqp_constrnd_lod_const_vs's FAU word), and `ior` (deqp_cfold2_const_other_ior's
/// `!false || false`). The other integer and boolean folds (the compares, `inot`,
/// the 32-bit arithmetic and conversions) are as exact, but the shapes they
/// let through differ from Mesa's after the fold (the select chain of a
/// uniform array read at a constant index, light_amount_2_2 and
/// deqp_cfold2_zero_operand_icmp; a mediump `inot` of a bool,
/// deqp_cfold2_const_call_other_bvec): they keep the refusal. `None`: not
/// such an operation, or a conversion out of range.
pub(super) fn fold_int_const(op: Alu, bits: u8, k: [u32; 3]) -> Option<u32> {
    let f = f32::from_bits(k[0]);
    match (op, bits) {
        (Alu::F2i, 16) if f > -32769.0 && f < 32768.0 => Some(u32::from(f as i16 as u16)),
        (Alu::U2u32, 32) => Some(k[0] & 0xffff),
        (Alu::Ior, 32) => Some(k[0] | k[1]),
        _ => None,
    }
}

/// [`fold_int`] of the walk's 32-bit integer or boolean [`Alu`] operation
/// `op` on the constant operands `x` and `y` (ConstantFold step A of
/// docs/notes/mali-deqp-cfold2.md): the compares (`>` and `>=` with the
/// operands swapped), the bitwise and arithmetic operations and the
/// conversions, each through the one fold the fragment walk uses. `iabs`
/// (`abs(9)`, deqp_cfold2_const_other_iabs) and `isub` are folded here as
/// `nir_constant_expressions.py` gives them. `None` for an operation that
/// is no integer one, and for `iand`: the one constant `iand` the measure
/// meets is the sign test of the front end's `atan` expansion
/// (deqp_cfold2_const_call_transcendental_atan), whose folded value is not
/// Mesa's `atanf` (step B of the note), so it stays refused.
pub(super) fn fold_int_alu(op: Alu, x: u32, y: u32) -> Option<u32> {
    let (a, p, q) = match op {
        Alu::Icmp(Cmpf::Lt) => (AluOp::Ilt, x, y),
        Alu::Icmp(Cmpf::Le) => (AluOp::Ile, x, y),
        Alu::Icmp(Cmpf::Gt) => (AluOp::Ilt, y, x),
        Alu::Icmp(Cmpf::Ge) => (AluOp::Ile, y, x),
        Alu::Icmp(Cmpf::Eq) => (AluOp::Ieq, x, y),
        Alu::Icmp(Cmpf::Ne) => (AluOp::Ine, x, y),
        Alu::Inot => (AluOp::Inot, x, y),
        Alu::Ior => (AluOp::Ior, x, y),
        Alu::Ixor => (AluOp::Ixor, x, y),
        Alu::Iadd => (AluOp::Iadd, x, y),
        Alu::Imul => (AluOp::Imul, x, y),
        Alu::Ineg => (AluOp::Ineg, x, y),
        /* in an int's range: the cast of another value is not defined */
        Alu::F2i if f32::from_bits(x).abs() < 2_147_483_648.0 => (AluOp::F2i, x, y),
        Alu::I2f => (AluOp::I2f, x, y),
        Alu::B2i => (AluOp::B2i, x, y),
        Alu::U2f => return Some((x as f32).to_bits()),
        Alu::Isub => return Some(x.wrapping_sub(y)),
        Alu::Iabs => return Some((x as i32).wrapping_abs() as u32),
        _ => return None,
    };
    match fold_int(a, Val::Const(p), Val::Const(q)) {
        Some(Val::Const(r)) => Some(r),
        _ => None,
    }
}

/// `nir_opt_constant_folding` of one lane of the front end's integer and
/// boolean operation `a` (a boolean is NIR's 32-bit 0 / ~0 after
/// `pan_nir_lower_bool_to_bitsize`), and the rules of nir_opt_algebraic.py
/// that a constant or a repeated operand decides: `iadd(a, 0)`,
/// `imul(a, 1)`, `imul(a, 0)`, `iand(a, 0)`, `iand(a, ~0)`, `ior(a, 0)`,
/// `ior(a, ~0)`, `iand(a, a)`, `ior(a, a)`, `ixor(a, a)` (each a
/// commutative match). `None` when nothing folds. The integer arithmetic
/// an unrolled loop's counter leaves folds so (its step, its test, its
/// conversion), and so do the int and bool constants GLSL's front end does
/// not (case 72's `iv.x + iv.y == 3 && bv.x && !bv.y`).
pub(in super::super) fn fold_int(a: AluOp, x: Val, y: Val) -> Option<Val> {
    let ci = |v: Val| match v {
        Val::Const(c) => Some(c),
        _ => None,
    };
    let mask = |t: bool| Val::Const(if t { u32::MAX } else { 0 });
    let k = |c: u32| Some(Val::Const(c));
    let f = f32::from_bits;
    match (a, ci(x), ci(y)) {
        (AluOp::Iadd, Some(p), Some(q)) => k(p.wrapping_add(q)),
        (AluOp::Imul, Some(p), Some(q)) => k(p.wrapping_mul(q)),
        (AluOp::Ineg, Some(p), _) => k(p.wrapping_neg()),
        (AluOp::Ishl, Some(p), Some(q)) => k(p << (q & 31)),
        (AluOp::Ishr, Some(p), Some(q)) => k(((p as i32) >> (q & 31)) as u32),
        (AluOp::Ushr, Some(p), Some(q)) => k(p >> (q & 31)),
        (AluOp::Iand, Some(p), Some(q)) => k(p & q),
        (AluOp::Ior, Some(p), Some(q)) => k(p | q),
        (AluOp::Ixor, Some(p), Some(q)) => k(p ^ q),
        (AluOp::Ilt, Some(p), Some(q)) => Some(mask((p as i32) < (q as i32))),
        (AluOp::Ile, Some(p), Some(q)) => Some(mask((p as i32) <= (q as i32))),
        (AluOp::Ult, Some(p), Some(q)) => Some(mask(p < q)),
        (AluOp::Ule, Some(p), Some(q)) => Some(mask(p <= q)),
        (AluOp::Ieq, Some(p), Some(q)) => Some(mask(p == q)),
        (AluOp::Ine, Some(p), Some(q)) => Some(mask(p != q)),
        (AluOp::I2f, Some(p), _) => k((p as i32 as f32).to_bits()),
        (AluOp::F2i, Some(p), _) => k(f(p) as i32 as u32),
        (AluOp::B2f, Some(p), _) => k(if p != 0 { F32_ONE } else { F32_ZERO }),
        (AluOp::B2i, Some(p), _) => k(u32::from(p != 0)),
        (AluOp::I2b, Some(p), _) => Some(mask(p != 0)),
        (AluOp::F2b, Some(p), _) => Some(mask(f(p) != 0.0)),
        (AluOp::Bnot | AluOp::Inot, Some(p), _) => k(!p),
        /* a float counter's test (`for (float i = 0.0; i < 8.0; ..)`) */
        (AluOp::Flt, Some(p), Some(q)) => Some(mask(f(p) < f(q))),
        (AluOp::Fle, Some(p), Some(q)) => Some(mask(f(p) <= f(q))),
        (AluOp::Feq, Some(p), Some(q)) => Some(mask(f(p) == f(q))),
        (AluOp::Iadd | AluOp::Ior | AluOp::Ixor, Some(0), _) | (AluOp::Imul, Some(1), _) => Some(y),
        (AluOp::Iadd | AluOp::Ior | AluOp::Ixor, _, Some(0)) | (AluOp::Imul, _, Some(1)) => Some(x),
        (AluOp::Iand | AluOp::Imul, Some(0), _) | (AluOp::Iand | AluOp::Imul, _, Some(0)) => k(0),
        (AluOp::Ior, Some(u32::MAX), _) | (AluOp::Ior, _, Some(u32::MAX)) => k(u32::MAX),
        (AluOp::Iand, Some(u32::MAX), _) => Some(y),
        (AluOp::Iand, _, Some(u32::MAX)) => Some(x),
        (AluOp::Iand | AluOp::Ior, _, _) if x == y => Some(x),
        (AluOp::Ixor, _, _) if x == y => k(0),
        _ => None,
    }
}
