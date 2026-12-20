// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex walk's trigonometric built-ins (plan #435 item
//! fmavs-trig-lower2): the front end's `ffma`s of `asin`, `acos`, `atan`,
//! `atan(y, x)` and `refract` (builtin_call.rs), which the walk's
//! catch-all refused as "a fused multiply-add other than a matrix
//! product's". Each is recognised by its shape and its constants, and
//! built as Mesa's NIR has it (tools/mali/testdata/deqp_fmavs2_trig_*).

use super::*;

/* `build_asin`'s polynomial (nir_builtin_builder.c:185, builtin_call.rs
 * `asin`) */
const ASIN_C1: u32 = 0x3d98_1627; // 0.074261
const ASIN_C2: u32 = 0xbe59_3484; // -0.2121144
const ASIN_C3: u32 = 0x3fc9_0da4; // 1.5707288
pub(super) const SIXTH: u32 = 0x3e2a_aaab;
const HALF_PI: u32 = 0x3fc9_0fdb;

/// IR source `s` is the constant `bits` in every lane it reads.
fn konst(m: &Module<'_>, s: ir::Src, bits: u32) -> bool {
    matches!(m.def(s.val), Some(IrOp::ConstF32(c)) if s.swizzle.iter().all(|&k| c[k as usize & 3] == bits))
}

/// IR source `s` is a constant splat, its word.
fn splat(m: &Module<'_>, s: ir::Src) -> Option<u32> {
    match m.def(s.val) {
        Some(IrOp::ConstF32(c)) => {
            let w = c[s.swizzle[0] as usize & 3];
            s.swizzle.iter().all(|&k| c[k as usize & 3] == w).then_some(w)
        }
        _ => None,
    }
}

/// The ALU operation defining IR source `s`, and its sources.
fn alu(m: &Module<'_>, s: ir::Src) -> Option<(AluOp, [ir::Src; 3])> {
    match m.def(s.val) {
        Some(IrOp::Alu(a, ss)) => Some((*a, *ss)),
        _ => None,
    }
}

/// The words of `atan`'s polynomial after its first (builtin_call.rs
/// `ATAN_COEFFS`), each an addend of the Horner step.
fn atan_coeff(w: u32) -> bool {
    [0.053_681_377f32, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3].iter().any(|c| c.to_bits() == w)
}

/// A front-end `ffma` is a step of a trigonometric built-in's expansion
/// (builtin_call.rs `asin`, `atan`, `atan2`): `asin`'s polynomial of
/// `|x|` (its series is [`asin_series`]), `atan`'s Horner steps in `u * u`
/// and its range fix-up `ffma(|u|, res, bcsel(..))`, `atan2`'s
/// `ffma(b2f(flip), pi/2, atan)`.
pub(in super::super) fn is_trig_ffma(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let op = |k: usize| alu(m, s[k]).map(|(a, _)| a);
    /* asin: `ffma(|x|, c, c')`, `ffma(|x|, p, c)` */
    if op(0) == Some(AluOp::Fabs) && [ASIN_C1, ASIN_C2, ASIN_C3].iter().any(|&c| konst(m, s[2], c)) {
        return true;
    }
    /* atan's Horner step: `ffma(res, u * u, c)` */
    if op(1) == Some(AluOp::Fmul) && splat(m, s[2]).is_some_and(atan_coeff) {
        return true;
    }
    /* atan's fix-up: `ffma(|u|, res, bcsel(le1, 0.0, -pi/2))` */
    if op(0) == Some(AluOp::Fabs) && op(1) == Some(AluOp::Ffma) && op(2) == Some(AluOp::Bcsel) {
        return true;
    }
    /* atan2's `ffma(b2f(flip), pi/2, a)` */
    op(0) == Some(AluOp::B2f) && konst(m, s[1], HALF_PI)
}

/// A front-end `fmul` is `asin`'s `body * fsign(x)` (builtin_call.rs
/// `asin`, `result0`), `body` the `pi/2 - sqrt(1 - |x|) * tail`. Mesa's
/// `build_asin` multiplies the other way, `fsign(x) * body`
/// (nir_builtin_builder.c:185; deqp_fmavs2_trig_asin_highp_float's
/// `FMA.f32 r0, r1^, r0^, 0x0.neg`, the sign in `r1`), and so does the
/// `acos` fusion of it (`FMA.f32 r0, r1^.neg, r0^, u7.w1`).
pub(in super::super) fn is_asin_sign(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let Some((AluOp::Fadd, [hp, nprod, _])) = alu(m, s[0]) else { return false };
    let Some((AluOp::Fsign, _)) = alu(m, s[1]) else { return false };
    konst(m, hp, HALF_PI) && matches!(alu(m, nprod), Some((AluOp::Fneg, _)))
}

/// The `x` of `asin`'s series step `ffma(x * x, 1/6, 1.0)` (builtin_call.rs
/// `asin`). Mesa's `build_asin` has `ffma(x * (1/6), x, 1.0)`
/// (nir_builtin_builder.c; deqp_fmavs2_trig_asin_highp_float's `FMA.f32
/// r1, r2, u8.w0, 0x0.neg`, then the `FMA` by `x` plus 1.0); the front
/// end's `x * x` is left to [`dce`].
pub(in super::super) fn asin_series(m: &Module<'_>, s: &[ir::Src; 3]) -> Option<ir::Src> {
    let (AluOp::Fmul, [a, b, _]) = alu(m, s[0])? else { return None };
    (a == b && konst(m, s[1], SIXTH) && konst(m, s[2], F32_ONE)).then_some(a)
}

/// A front-end `fsqrt` is `asin`'s `sqrt(1 - |x|)` (builtin_call.rs
/// `asin`). Mesa lowers the vector `fsqrt` (`lower_fsqrt`,
/// nir_opt_algebraic.py) before `nir_lower_alu_width` splits it: every
/// lane's `frsq`, then every lane's `frcp` (deqp_fmavs2_trig_acos_highp_vec2:
/// `FRSQ.f32 r4`, `FRSQ.f32 r5`, `FRCP.f32 r4`, `FRCP.f32 r5`), as the
/// fragment walk's `asincos`.
pub(in super::super) fn is_asin_root(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let Some((AluOp::Fadd, [one, nax, _])) = alu(m, s[0]) else { return false };
    let Some((AluOp::Fneg, [ax, ..])) = alu(m, nax) else { return false };
    konst(m, one, F32_ONE) && matches!(alu(m, ax), Some((AluOp::Fabs, _)))
}

/// The IR source that reads `inner` through `outer`'s swizzle: lane `i` of
/// `outer`'s operation, when that operation passes `inner`'s lanes through.
fn through(outer: ir::Src, inner: ir::Src) -> ir::Src {
    ir::Src { val: inner.val, swizzle: core::array::from_fn(|i| inner.swizzle[outer.swizzle[i] as usize & 3]) }
}

/// `atan`'s sign fix-up, the front end's `fabs(t) * fsign(x)`: the sources
/// `t` and `x` read through the product's swizzles (the fragment walk's
/// `atan_sign`). Mesa's is `nir_copysign(t, x)`, `ior(iand(t, 0x7fffffff),
/// iand(x, 0x80000000))` (nir_builtin_builder.h), the sign's mask first
/// (deqp_fmavs2_trig_atan_highp_float: `LSHIFT_AND.i32 r1, r2^, 0x0.b00,
/// u9.w0`, `LSHIFT_AND.i32 r0, r0^, 0x0.b00, 0x7FFFFFFF`, `LSHIFT_OR`).
pub(in super::super) fn vs_atan_sign(m: &Module<'_>, s: &[ir::Src; 3]) -> Option<(ir::Src, ir::Src)> {
    let (t, x) = super::super::nir_fs::atan_sign(m, AluOp::Fmul, s)?;
    Some((through(s[0], t), through(s[1], x)))
}

/// Node value `v` is `atan`'s copysign ([`vs_atan_sign`]): `ior(iand(t,
/// 0x7fffffff), iand(x, 0x80000000))`.
pub(in super::super) fn vs_is_copysign(vs: &Nir<'_>, v: Val) -> bool {
    let Some((Alu::Ior, [mag, sign, _])) = vs_alu_of(vs, v) else { return false };
    matches!(vs_alu_of(vs, mag), Some((Alu::Iand, [_, Val::Const(0x7fff_ffff), _])))
        && matches!(vs_alu_of(vs, sign), Some((Alu::Iand, [_, Val::Const(0x8000_0000), _])))
}

/// Node value `v` is never negative nor -0.0 (nir_range_analysis.c's
/// `fp_class` for the shapes `atan(y, x)` makes): a constant without the
/// sign bit, an `fabs`, a clamp from 0.0, a product or a select of two such
/// values, a reciprocal of one. The vertex twin of the fragment walk's
/// `Fs::not_negative`: `fabs` of such a value is the value
/// (nir_opt_algebraic.py `('fabs', 'a(is_not_negative)')`;
/// deqp_fmavs2_trig_atan2_highp_vec2's `FCMP_OR.f32.ge.m1 r8, 0x3F800000,
/// r0` of the tangent, no `.abs`).
pub(in super::super) fn vs_not_negative(vs: &Nir<'_>, v: Val) -> bool {
    match (v, vs_alu_of(vs, v)) {
        (Val::Const(c), _) => c & 0x8000_0000 == 0 && f32::from_bits(c) >= 0.0,
        (_, Some((Alu::Fabs | Alu::Fclamp(clamp::ZERO_ONE | clamp::ZERO_INF), ..))) => true,
        (_, Some((Alu::Fmul, [p, q, _]))) => vs_not_negative(vs, p) && vs_not_negative(vs, q),
        (_, Some((Alu::Bcsel, [_, p, q]))) => vs_not_negative(vs, p) && vs_not_negative(vs, q),
        (_, Some((Alu::Frcp, [p, ..]))) => vs_not_negative(vs, p),
        /* `fexp2` of any operand (nir_range_analysis.c's `fexp2`: no
         * negative class, no -0.0; all_features.vertex.55's `atan(exp2(..))`,
         * whose `frcp` is an `fexp2` too, [`super::vs_fold_rcp_exp`]) */
        (_, Some((Alu::Fexp2, ..))) => true,
        _ => false,
    }
}

/// Node value `v` is `atan(y, x)`'s last step, `bcsel(c, fneg(arc), arc)`
/// (builtin_call.rs `atan2`).
pub(in super::super) fn vs_is_atan2_select(vs: &Nir<'_>, v: Val) -> bool {
    let Some((Alu::Bcsel, [_, n, arc])) = vs_alu_of(vs, v) else { return false };
    matches!(vs_alu_of(vs, n), Some((Alu::Fneg, [a, ..])) if a == arc)
}

/// The `eta` of `refract`'s `fmul(eta * eta, 1.0 - d * d)` (builtin_call.rs
/// `refract`), read through the product's swizzle. Mesa's GLSL builtin
/// nests it, `eta * (eta * (1.0 - d * d))` (builtin_functions.cpp
/// `_refract`; deqp_fmavs2_trig_refract_highp_vec4_float: `FMA.f32 r9, r11,
/// r9^, 0x0.neg`, then `FMA.f32 r9, r11.neg, r9^, 0x3F800000` of `k`).
pub(in super::super) fn refract_eta2(m: &Module<'_>, s: &[ir::Src; 3]) -> Option<ir::Src> {
    let (AluOp::Fmul, [e, f, _]) = alu(m, s[0])? else { return None };
    let (AluOp::Fadd, [one, nd2, _]) = alu(m, s[1])? else { return None };
    let (AluOp::Fneg, [d2, ..]) = alu(m, nd2)? else { return None };
    let (AluOp::Fmul, [d, d_, _]) = alu(m, d2)? else { return None };
    (e == f && d == d_ && konst(m, one, F32_ONE)).then(|| through(s[0], e))
}

/// `refract(I, N, eta)` of floats: the front end's `ffma(fneg(eta * d +
/// sqrt(k)), N, eta * I)` (builtin_call.rs `refract`), whose steps record
/// one lane, not the 0 of a vector's splat steps (`scalar_step`), so the
/// fragment walk's `refract_ffma` does not take it. Built as
/// [`vs_refract`] builds a vector's lanes (deqp_fmavs_refract_highp_float_float:
/// `FMA.f32 r0, r1^, r0^, 0x0.neg` of `t * N`, then `FMA.f32 r0, r7^, r4^,
/// r0^.neg`).
pub(in super::super) fn refract_ffma_float(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let one = |v: ir::ValueId| m.lanes.get(v.0 as usize) == Some(&1);
    let Some((AluOp::Fneg, [t, ..])) = alu(m, s[0]) else { return false };
    let Some((AluOp::Fadd, [ed, sk, _])) = alu(m, t) else { return false };
    let Some((AluOp::Fmul, [eta, _, _])) = alu(m, s[2]) else { return false };
    matches!(alu(m, ed), Some((AluOp::Fmul, [e, ..])) if e.val == eta.val)
        && matches!(alu(m, sk), Some((AluOp::Fsqrt, _)))
        && [s[0].val, t.val, s[2].val].iter().all(|&v| one(v))
}

/// Node value `v` is `refract`'s last step, `bcsel(flt(k, 0.0), 0.0, val)`
/// (builtin_call.rs `refract`), `val` its sum ([`vs_refract`]).
pub(in super::super) fn vs_is_refract_select(vs: &Nir<'_>, v: Val) -> bool {
    let Some((Alu::Bcsel, [c, Val::Const(0), val])) = vs_alu_of(vs, v) else { return false };
    matches!(vs_alu_of(vs, c), Some((Alu::Fcmp(Cmpf::Lt), [_, Val::Const(0), _])))
        && matches!(vs_alu_of(vs, val), Some((Alu::Fadd | Alu::Ffma, _)))
}

/// `refract`'s `eta * I - t * N` (the front end's `ffma(fneg(t), N, eta *
/// I)`, the fragment walk's `refract_ffma`) for every lane of `lanes`, as
/// Mesa's GLSL builtin has it before the late fusion: every lane's `t * N`,
/// then its `fneg`, then `fadd(eta * I, ..)`, which [`fuse`] makes `ffma(eta,
/// I, fneg(t * N))` (deqp_fmavs2_trig_refract_highp_vec4_float: `FMA.f32 r3,
/// r8, r3^, 0x0.neg` for each lane, then `FMA.f32 r3, r11, r5^, r3^.neg`).
pub(in super::super) fn vs_refract(
    vs: &mut Nir<'_>,
    xs: &[[Val; 4]; 3],
    lanes: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    let u = Val::Undef;
    let live = |i: usize| (0..3).all(|k| xs[k][i] != u);
    let mut p = [u; 4];
    for i in (0..lanes).filter(|&i| live(i)) {
        let t = match vs_alu_of(vs, xs[0][i]) {
            Some((Alu::Fneg, [t, ..])) => t,
            _ => return Err(MaliError::FusedMultiplyAdd),
        };
        p[i] = vs.alu(Alu::Fmul, t, xs[1][i], u)?;
    }
    for i in (0..lanes).filter(|&i| live(i)) {
        p[i] = vs.alu(Alu::Fneg, p[i], u, u)?;
    }
    for i in (0..lanes).filter(|&i| live(i)) {
        out[i] = vs.alu(Alu::Fadd, xs[2][i], p[i], u)?;
    }
    Ok(())
}
