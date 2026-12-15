// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vertex `all(equal(a, b))` of 32-bit float lanes as Mesa's
//! `nir_lower_alu_width` leaves it (plan #494 item fix-bs-contract-a,
//! fragment_ops.interaction.basic_shader.33 and .54).

use super::*;

/// `ball_fequalN(a, b)` that [`vs_reduce`]'s shape arms do not take: a
/// vector against constants of different values (`s == vec2(-3.0, -0.5)`),
/// or two computed vectors (`p == o` of two attributes). Mesa's
/// `lower_reduction` cuts it into one `feq` per lane, last lane first, and
/// an `iand` chain of them (`iand(iand(iand(feq(w), feq(z)), feq(y)),
/// feq(x))`); no algebraic rule joins `feq`s of different operands, so the
/// chain stays (deqp_bs_contract_a_live54: `FCMP_OR.f32.eq.m1` of z,
/// `FCMP_AND.f32.eq.m1` of w on it, then y's and x's compares and their
/// `LSHIFT_AND.i32`; deqp_bs_contract_a_live33: two lanes against their
/// own FAU constants). A lane of two constants reaches here only when it
/// does not decide the reduction ([`vs_reduce`]'s `decided`): a true lane,
/// `iand(a, ~0)`, which Mesa's constant folding drops, so it is left out
/// and the other lanes keep their order. `None` for every other form (a
/// 16-bit lane, a bool, a lane against 0.0, a reduction other than
/// `ball_fequal`), which the caller refuses as before.
pub(super) fn vs_feq_chain(
    vs: &mut Nir<'_>,
    w: &Walk<'_>,
    a: AluOp,
    op: AluOp,
    cs: [ir::Src; 3],
    s: ir::Src,
    n: usize,
) -> Result<Option<Val>, MaliError> {
    if a != AluOp::Ball || op != AluOp::Feq || !(2..=4).contains(&n) {
        return Ok(None);
    }
    let wide = |v: Val| match v {
        Val::Lane(nd, _) => vs.nodes[nd as usize].bits == 32,
        Val::Const(_) => true,
        _ => false,
    };
    let mut lanes = [(Val::Undef, Val::Undef); 4];
    for (i, l) in lanes.iter_mut().enumerate().take(n) {
        let j = s.swizzle[i] as usize;
        let (p, q) = (lane(w, cs[0], j), lane(w, cs[1], j));
        /* a lane against 0.0 meets nir_opt_algebraic.py's
         * `feq(fadd(fabs(a), fabs(b)), 0.0)` rule ([`vs_reduce`]'s own
         * arm), not this chain */
        let zero = |v: Val| matches!(v, Val::Const(c) if c & 0x7fff_ffff == 0);
        if !wide(p) || !wide(q) || zero(p) != zero(q) {
            return Ok(None);
        }
        *l = (p, q);
    }
    let u = Val::Undef;
    let mut acc: Option<Val> = None;
    for &(p, q) in lanes[..n].iter().rev() {
        if let (Val::Const(x), Val::Const(y)) = (p, q) {
            /* not deciding: a true lane, iand(a, ~0) = a */
            if f32::from_bits(x) == f32::from_bits(y) {
                continue;
            }
            return Ok(None);
        }
        let e = vs.alu(Alu::Fcmp(Cmpf::Eq), p, q, u)?;
        acc = Some(match acc {
            None => e,
            Some(c) => vs.alu(Alu::Iand, c, e, u)?,
        });
    }
    Ok(acc)
}
