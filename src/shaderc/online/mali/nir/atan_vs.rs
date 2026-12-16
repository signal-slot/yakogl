// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan, nir_atan2)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The shapes of the front end's `atan` and `atan2` (builtin_call.rs) the
//! vertex walk recognises, to build them as Mesa's `nir_atan` and
//! `nir_atan2` (nir_builtin_builder.c:251, :301) at 32 bits: the Horner
//! polynomial in `u * u`, the range reduction's fix-up `ffma(|u|, res,
//! bias)`, `nir_copysign` in place of the front end's `fabs(t) * fsign(x)`,
//! and atan2's `ffma(b2f(flip), pi/2, atan)`
//! (docs/notes/mali-fmares2-lowering.md, K10).

use super::*;

/// `nir_atan`'s coefficients, the highest power first (the front end's
/// `ATAN_COEFFS`, the FAU words of deqp_fmaloc_fma_atan's vertex shader).
const ATAN_K: [u32; 6] = [0xBC46_C6A5, 0x3D5B_E101, 0xBDF0_555D, 0x3E46_8BC1, 0xBEAA_5476, 0x3F7F_FEA5];
/// `-pi / 2`, the fix-up's bias above 1.
const MINUS_HALF_PI: u32 = 0xBFC9_0FDB;
/// `pi / 2`, atan2's turn of the left half-plane.
const HALF_PI: u32 = 0x3FC9_0FDB;

fn alu_of(m: &Module<'_>, s: ir::Src) -> Option<(AluOp, [ir::Src; 3])> {
    match m.def(s.val) {
        Some(IrOp::Alu(op, ss)) => Some((*op, *ss)),
        _ => None,
    }
}

/// `s` is a constant whose every lane read is `c`.
fn splat_of(m: &Module<'_>, s: ir::Src, c: u32) -> bool {
    matches!(m.def(s.val), Some(IrOp::ConstF32(v)) if s.swizzle.iter().all(|&k| v[k as usize & 3] == c))
}

/// A front-end `ffma` is step `i` (1..=5) of `nir_atan`'s polynomial:
/// `ffma(res, fmul(u, u), #k[i])`, `res` the constant `k[0]` at the first
/// step and the step before at the others.
fn atan_poly_step(m: &Module<'_>, srcs: &[ir::Src; 3]) -> Option<usize> {
    let i = (1..ATAN_K.len()).find(|&i| splat_of(m, srcs[2], ATAN_K[i]))?;
    let (AluOp::Fmul, [u, v, _]) = alu_of(m, srcs[1])? else { return None };
    if u != v {
        return None;
    }
    let first = if i == 1 {
        splat_of(m, srcs[0], ATAN_K[0])
    } else {
        matches!(alu_of(m, srcs[0]), Some((AluOp::Ffma, p)) if p[1] == srcs[1] && splat_of(m, p[2], ATAN_K[i - 1]))
    };
    first.then_some(i)
}

/// A front-end `ffma` is a step of `nir_atan`'s polynomial
/// ([`atan_poly_step`]).
pub(super) fn is_atan_poly(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    atan_poly_step(m, srcs).is_some()
}

/// A front-end `ffma` is `nir_atan`'s fix-up of the range reduction,
/// `ffma(fabs(u), res, bcsel(le1, 0.0, -pi/2))`, `res` the polynomial's
/// last step.
pub(super) fn is_atan_fixup(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let abs = matches!(alu_of(m, srcs[0]), Some((AluOp::Fabs, _)));
    let res = matches!(alu_of(m, srcs[1]), Some((AluOp::Ffma, p)) if atan_poly_step(m, &p) == Some(ATAN_K.len() - 1));
    let bias = matches!(alu_of(m, srcs[2]), Some((AluOp::Bcsel, [_, z, k]))
        if splat_of(m, z, F32_ZERO) && splat_of(m, k, MINUS_HALF_PI));
    abs && res && bias
}

/// The sources `t` and `x` of atan's sign, the front end's `fmul(fabs(t),
/// fsign(x))` (the IR operation `a` over `srcs`), `t` the fix-up
/// ([`is_atan_fixup`]): Mesa's `nir_copysign(t, x)`.
pub(super) fn atan_sign(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> Option<(ir::Src, ir::Src)> {
    if a != AluOp::Fmul {
        return None;
    }
    let (AluOp::Fabs, [t, ..]) = alu_of(m, srcs[0])? else { return None };
    let (AluOp::Fsign, [x, ..]) = alu_of(m, srcs[1])? else { return None };
    let (AluOp::Ffma, f) = alu_of(m, t)? else { return None };
    is_atan_fixup(m, &f).then_some((t, x))
}

/// IR value `id` is the `fsign(x)` only atan's sign reads ([`atan_sign`]):
/// Mesa has no `fsign` there, so the walk makes none.
pub(super) fn is_atan_fsign(m: &Module<'_>, id: usize) -> bool {
    let mut readers = 0;
    let mut sign = false;
    for op in m.instrs.iter() {
        op.for_each_src(|s| readers += usize::from(s.val.0 as usize == id));
        if let IrOp::Alu(a, s) = op {
            sign |= s[1].val.0 as usize == id && atan_sign(m, *a, s).is_some();
        }
    }
    sign && readers == 1
}

/// A front-end `ffma` is atan2's `ffma(b2f(flip), pi/2, atan)`, `flip` the
/// `fle(x, 0.0)` and `atan` the signed arc tangent ([`atan_sign`]).
pub(super) fn is_atan2_arc(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let flip = matches!(alu_of(m, srcs[0]), Some((AluOp::B2f, [f, ..]))
        if matches!(alu_of(m, f), Some((AluOp::Fle, _))));
    let arc = matches!(alu_of(m, srcs[2]), Some((a, s)) if atan_sign(m, a, &s).is_some());
    flip && splat_of(m, srcs[1], HALF_PI) && arc
}

/// Walked value `v` is `nir_copysign`'s `ior(iand(t, 0x7fffffff), iand(x,
/// 0x80000000))`, an fp32 `atan`'s result as the walk builds it.
fn vs_is_copysign(vs: &Nir<'_>, v: Val) -> bool {
    let mask = |v: Val, k: u32| matches!(vs_alu_of(vs, v), Some((Alu::Iand, [_, Val::Const(c), _])) if c == k);
    matches!(vs_alu_of(vs, v), Some((Alu::Ior, [t, x, _])) if mask(t, 0x7fff_ffff) && mask(x, 0x8000_0000))
}

/// Walked value `v` is an fp32 `atan`'s result ([`vs_is_copysign`]) or an
/// `atan2`'s: the select of `fneg(arc)` and `arc`, `arc` the `ffma(b2f(flip),
/// pi/2, atan)`.
pub(super) fn vs_is_atan_result(vs: &Nir<'_>, v: Val) -> bool {
    let arc = |v: Val| {
        matches!(vs_alu_of(vs, v), Some((Alu::Ffma, [_, Val::Const(HALF_PI), a])) if vs_is_copysign(vs, a))
    };
    vs_is_copysign(vs, v) || matches!(vs_alu_of(vs, v), Some((Alu::Bcsel, [_, _, a])) if arc(a))
}

/// Walked value `v` is known not to be negative, as nir_range_analysis
/// reads these operations: a constant with its sign bit clear, an `fabs`,
/// a product or a select of two such values, the reciprocal of one.
fn vs_not_negative(vs: &Nir<'_>, v: Val, depth: u8) -> bool {
    if depth > 8 {
        return false;
    }
    let nn = |v: Val| vs_not_negative(vs, v, depth + 1);
    match (v, vs_alu_of(vs, v)) {
        (Val::Const(c), _) => c >> 31 == 0 && plain(c),
        (_, Some((Alu::Fabs, _))) => true,
        (_, Some((Alu::Fmul, [a, b, _]))) => a == b || (nn(a) && nn(b)),
        (_, Some((Alu::Bcsel, [_, a, b]))) => nn(a) && nn(b),
        (_, Some((Alu::Frcp, [a, ..]))) => nn(a),
        _ => false,
    }
}

/// `fabs(v)` is `v`: a select known not to be negative
/// ([`vs_not_negative`]; atan2's `tan` and the `u` of its `nir_atan`).
pub(super) fn vs_abs_is_self(vs: &Nir<'_>, v: Val) -> bool {
    matches!(vs_alu_of(vs, v), Some((Alu::Bcsel, _))) && vs_not_negative(vs, v, 0)
}
