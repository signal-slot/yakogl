// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The operator suite's colour `color * scale + bias` over a highp value
//! narrowed where the mediump `color` takes it (plan #494's F-COLNODE): the
//! shapes the walk must build at fp32 for that colour to take the route of
//! [`int_colour16`].

use super::*;

/// A front-end `ffma` is `smoothstep`'s `3.0 - 2.0 * t`: `ffma(-2.0, t,
/// 3.0)` of two constant splats (builtin_call.rs, "smoothstep"; the vertex
/// walk's `is_smoothstep_inner`). On a highp varying's island
/// ([`Fs::hp32`]) Mesa computes it at fp32 as the rest of the island
/// (deqp_arith_op_common_smoothstep_fs_highp: `FMA.f32 r1,
/// 0x40000000.neg, r0, u2.w0`, then the two products `t * t * (3 - 2t)`).
pub(super) fn smoothstep_inner(m: &Module<'_>, a: AluOp, s: &[ir::Src; 3]) -> bool {
    let splat = |x: ir::Src, c: f32| match m.def(x.val) {
        Some(ir::Op::ConstF32(v)) => x.swizzle.iter().all(|&k| v[k as usize & 3] == c.to_bits()),
        _ => false,
    };
    a == AluOp::Ffma && splat(s[0], -2.0) && splat(s[2], 3.0)
}

/// `smoothstep`'s last product on fp32 lanes, as the front end writes it:
/// `(t * t) * ffma(-2.0, t, 3.0)` (builtin_call.rs) is Mesa's `t * (t *
/// (3.0 - 2.0 * t))` (nir_builtin_builder.c `nir_smoothstep`; the vertex
/// walk's `vs_smoothstep_tail`). Every lane's inner product, then every
/// lane's outer one, as `nir_lower_alu_to_scalar` splits the two vector
/// products (deqp_arith_op_common_smoothstep_fs_highp: `FMA.f32 r1, r0,
/// r1^, 0x0.neg`, then `FMA.f32 r0, r0^, r1^, 0x0.neg`). The `t * t` the
/// front end made is left unread. None when a lane has another shape.
pub(super) fn smoothstep_tail32(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    a: AluOp,
    srcs: &[ir::Src; 3],
    vals: &[[Val; 4]],
    id: usize,
) -> Result<Option<[Val; 4]>, MaliError> {
    if a != AluOp::Fmul {
        return Ok(None);
    }
    let lane = |k: usize, i: usize| -> Val {
        vals.get(srcs[k].val.0 as usize).map_or(Val::Undef, |v| v[srcs[k].swizzle[i] as usize & 3])
    };
    let (minus_two, three) = (Val::Const((-2.0f32).to_bits()), Val::Const(3.0f32.to_bits()));
    let tail = |x: Val, y: Val| match (f.alu_of(x), f.alu_of(y)) {
        (Some((Alu::Fmul, [t, t2, _])), Some((Alu::Ffma, [k, t3, c]))) if t == t2 && t == t3 => {
            (k == minus_two && c == three).then_some((t, y))
        }
        _ => None,
    };
    let w = width_of(m, ir::ValueId(id as u32)).min(4);
    let mut ts = [(Val::Undef, Val::Undef); 4];
    for (i, t) in ts.iter_mut().enumerate().take(w) {
        match tail(lane(0, i), lane(1, i)) {
            Some(x) => *t = x,
            None => return Ok(None),
        }
    }
    if w == 0 {
        return Ok(None);
    }
    let u = Val::Undef;
    let mut inner = [u; 4];
    for (i, o) in inner.iter_mut().enumerate().take(w) {
        *o = f.op32(Alu::Fmul, [ts[i].0, ts[i].1, u], id)?;
    }
    let mut out = [u; 4];
    for (i, o) in out.iter_mut().enumerate().take(w) {
        *o = f.op32(Alu::Fmul, [ts[i].0, inner[i], u], id)?;
    }
    Ok(Some(out))
}

/// The [`int_colour16`] route's two-lane fp16 operations once its varying
/// lanes are converted ([`int_colour16_inputs`]): [`Fs::alu16`] holds a
/// constant against a pair as one fp16 half, both lanes' (`color * 0.5`),
/// which the route's selection, pairing as [`vectorize16`] does, reads as
/// a word of two halves (`select_highp`'s `pairs16`). The half is made the
/// word of two (`0x3800` to `0x38003800`), as Mesa's constant is
/// (deqp_intval3_opfs_sequence_bool_vec2_mediump: `FMA.v2f16 r1, r1^,
/// 0x38000000.h11, 0x0.neg`). Called before [`vectorize16`] pairs the
/// one-lane operations, whose constants are words already; the route has
/// no look-up, so no other two-lane operation stands yet.
pub fn splat_words16(f: &mut Fs<'_>) {
    for nd in f.nir.nodes[..f.nir.n].iter_mut() {
        if let NirNode { kind: Kind::Alu(op), bits: 16, width: 2, src } = nd {
            if matches!(op, Alu::Fmul | Alu::Fadd | Alu::Ffma) {
                for s in src.iter_mut() {
                    if let Val::Const(c) = *s {
                        if c <= 0xffff {
                            *s = Val::Const(c | c << 16);
                        }
                    }
                }
            }
        }
    }
}

/// The fp16 compares and `b2f`s the [`int_colour16`] route takes beside
/// converted varying lanes: dEQP's `sequence` operator's `ivec2(vec2(b) +
/// v)` of `bool b = (v_in.z > 0.0)` (no_side_effects.{lowp,mediump}_
/// bool_vec2: `FCMP_OR.v2f16.lt.f1 r0, 0x0, r0^.h00, 0x0`, the `b2f`
/// folded into the compare's `.f1` result, then `FADD.v2f16 r2, r0.h00,
/// r2^.h00` per lane, `F16_TO_S32.rtz`, `S32_TO_F32`, the narrowing;
/// deqp_intval3_opfs_sequence_bool_vec2_mediump). Every fp16 compare is
/// of a varying lane and a constant, every `b2f` of such a compare, every
/// fp16 operation on a varying lane reads only varying lanes and those
/// `b2f`s, and no integer arithmetic stands beside the conversions. The
/// side-effect forms (`in2++` before the sum, `in1 + ivec4(in0)`) have
/// other words in Mesa's program: left out.
pub(super) fn b2f_sum16(f: &Fs<'_>) -> bool {
    let live = |k: usize| f.live[k / 64] >> (k % 64) & 1 != 0;
    let node = |v: Val| match v {
        Val::Lane(n, _) => Some(f.nir.nodes[n as usize]),
        _ => None,
    };
    let cmp16 = |v: Val| matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, .. }));
    let b2f16 =
        |v: Val| matches!(node(v), Some(NirNode { kind: Kind::Alu(Alu::B2f), bits: 16, src, .. }) if cmp16(src[0]));
    (0..f.nir.n).filter(|&k| live(k)).all(|k| match f.nir.nodes[k] {
        NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 16, src, .. } => {
            matches!((src[0], src[1]), (Val::Const(_), x) | (x, Val::Const(_)) if f.input_lane(x).is_some())
        }
        NirNode { kind: Kind::Alu(Alu::B2f), bits: 16, src, .. } => cmp16(src[0]),
        NirNode { kind: Kind::Alu(op @ (Alu::Fadd | Alu::Fmul | Alu::Ffma)), bits: 16, width: 1, src }
            if src[..op.arity()].iter().any(|&v| f.input_lane(v).is_some()) =>
        {
            src[..op.arity()].iter().all(|&v| f.input_lane(v).is_some() || b2f16(v))
        }
        NirNode { kind: Kind::Alu(op), bits: 32, .. } => !op.is_int() || op == Alu::F2i32,
        _ => true,
    })
}
