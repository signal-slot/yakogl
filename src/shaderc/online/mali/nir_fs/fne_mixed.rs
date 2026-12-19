// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A float `!=` lane of a mediump fragment shader whose operands are not
//! two varyings' lanes: a varying's lane against a constant or a uniform,
//! and an integer uniform's float against a constant (the walk's `Fne`
//! arm, [`instr_builtin`]).

use super::*;

/// One lane of `x != y` that is not two varyings' lanes, as Mesa 26.2.1
/// builds it; `None` when the operands are no form measured here.
///
/// - A varying's lane or an integer's float against a constant, or a
///   varying's lane against an integer's float: the compare at fp32 (the
///   `f2fmp` of the varying gone at the link, an integer's float lowered
///   by no `lower_precision`), the constant its fp32 word in the FAU, the
///   operands in order (deqp_fne_mixed_cond15, `vec2(c, e) != vec2(d, c)`:
///   `FCMP_OR.f32.ne.m1 r0, u3.w0, r0^, 0x0` of 5.0 against `d`, then
///   `S32_TO_F32 r3, u2.w1` and `FCMP_OR.f32.ne.m1 r0, r3^, u3.w0, r0^`,
///   the `bany` chained into the second compare; deqp_fne_mixed_cond20_cut's
///   `vec4(..) != b`, four `FCMP_OR.f32.ne.m1` of the lanes against their
///   constants, each chained into the next).
/// - An fp16 uniform's half against a varying's lane: the varying
///   narrowed and the compare at fp16, its `b2f16` the compare's `.f1`
///   result (deqp_fne_mixed_cond15's `f != float(b)`: `FADD.f32 r0.h0,
///   r1^, 0x0.neg`, `FCMP_OR.v2f16.ne.f1 r0, u2.w0.h00, r0^.h00, 0x0`).
///
/// Two constants are not this lowering's (the constant fold's).
pub(super) fn fne_mixed(f: &mut Fs<'_>, x: Val, y: Val, at: usize) -> Result<Option<Val>, MaliError> {
    let u = Val::Undef;
    let varying = |f: &Fs<'_>, v: Val| f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    let konst = |v: Val| matches!(v, Val::Const(_));
    let wide = |f: &Fs<'_>, v: Val| varying(f, v) || f.int_float(v);
    let fp32 = (wide(f, x) && (konst(y) || wide(f, y))) || (konst(x) && wide(f, y));
    if fp32 {
        return f.op32(Alu::Fcmp(Cmpf::Ne), [x, y, u], at).map(Some);
    }
    let half = |f: &Fs<'_>, v: Val| f.uniform_dword(v).is_some();
    if (half(f, x) && varying(f, y)) || (varying(f, x) && half(f, y)) {
        return f.node(Alu::Fcmp(Cmpf::Ne), [x, y, u], at).map(Some);
    }
    /* a computed fp16 lane against a constant or an fp16 uniform's half:
     * `fneu` kept by nir_opt_algebraic, `bi_emit_alu`'s `nir_op_fneu` at
     * 16 bits, the other operand's half in the FAU (deqp_fne_comp_*) */
    let other = |f: &Fs<'_>, v: Val| konst(v) || half(f, v);
    if (f.is_f16(x) && other(f, y)) || (other(f, x) && f.is_f16(y)) {
        return f.node(Alu::Fcmp(Cmpf::Ne), [x, y, u], at).map(Some);
    }
    Ok(None)
}
