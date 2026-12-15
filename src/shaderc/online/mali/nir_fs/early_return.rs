// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lone colour lane of a flattened early-return chain (glmark2 ideas fs
//! 1aca, docs/notes/mali-fragcolor-lane.md section 5): the inner selects at
//! fp32, the outer one at fp16.

use super::*;

/// `bcsel(iand(a, b), t, e)` (the select [`lane_tree`] meets) is the outer
/// `if` of a function's three early returns flattened, `e` the inner two:
/// `bcsel(a, .., bcsel(b, .., ..))` on the `&&`'s own two fp16 compares, in
/// either order, whose last side is no select (gm2_ideaslane_6's
/// `lampdir`). Mesa's first `nir_opt_peephole_select` (gl_nir_linker.c:94-99)
/// flattens the two inner `if`s as 32-bit selects of the returned value's
/// `f2f32` sides; `nir_opt_phi_precision` narrows the outer `if`'s phi, so
/// bifrost's peephole makes it a 16-bit select of the fp32 chain narrowed
/// (section 5.2).
pub(super) fn early_return_chain(f: &Fs<'_>, m: Val, t: Val, e: Val) -> bool {
    let fcmp16 = |m: Val| f.mask16(m) && matches!(f.alu_of(m), Some((Alu::Fcmp(_), _)));
    let Some((Alu::Iand, [a, b, _])) = f.alu_of(m) else { return false };
    let Some((Alu::Bcsel, [m1, _, e1])) = f.alu_of(e) else { return false };
    let Some((Alu::Bcsel, [m2, _, e2])) = f.alu_of(e1) else { return false };
    /* the inner masks are the `&&`'s two operands, the last side no
     * select, the then side computed */
    !matches!(t, Val::Const(_))
        && fcmp16(m1)
        && fcmp16(m2)
        && ((m1 == a && m2 == b) || (m1 == b && m2 == a))
        && !matches!(f.alu_of(e2), Some((Alu::Bcsel, _)))
}

/// An fp32 node of one lane ([`Pairs::wide`]), one per value (`nir_opt_cse`
/// of the chains the lamps share).
pub(super) fn wide_node(pr: &mut Pairs, p: P, place: (u32, u8)) -> Result<u8, MaliError> {
    if let Some(i) = (0..pr.n).find(|&i| pr.wide[i] && pr.nodes[i] == p) {
        return Ok(i as u8);
    }
    let x = pr.push(p, place)?;
    pr.scalar[x as usize] = true;
    pr.wide[x as usize] = true;
    Ok(x)
}

/// The fp32 value of `v`, a side of an inner select of the chain
/// ([`early_return_chain`]): a select on an fp16 compare is the 32-bit
/// select of its sides on the compare's widened mask (`S16_TO_S32` of the
/// mask's low half, `CSEL.u32.eq mask32, 0, else, then`); any other value is
/// its fp16 lane ([`lane_tree`]) widened (`F16_TO_F32`).
pub(super) fn wide_side(f: &Fs<'_>, pr: &mut Pairs, v: Val, pair: u8, ubo: &UboLayout) -> Result<u8, MaliError> {
    let place = (f.key(v), pair);
    match f.alu_of(v) {
        Some((Alu::Bcsel, [m, t, e])) if f.mask16(m) && matches!(f.alu_of(m), Some((Alu::Fcmp(_), _))) => {
            let Some((c, s)) = f.alu_of(m) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let x = lane_tree(f, pr, s[0], pair, ubo)?;
            let y = lane_tree(f, pr, s[1], pair, ubo)?;
            let cmp = lone_node(pr, P::Op(c, [x, y, 0]), place)?;
            let mask = wide_node(pr, P::Op(Alu::I2i32, [cmp, 0, 0]), place)?;
            let t = wide_side(f, pr, t, pair, ubo)?;
            let e = wide_side(f, pr, e, pair, ubo)?;
            wide_node(pr, P::Op(Alu::Bcsel, [mask, t, e]), place)
        }
        /* a lane of a vector negation with a partner (`-p`'s x and y):
         * `nir_opt_vectorize` keeps the pair, one `FADD.v2f16 r6, r0.neg,
         * 0x0.neg`, each lane widened from its half (`F16_TO_F32 r9, r6.h1`) */
        _ if neg_pair(f, v).is_some() => {
            let (a, b, h) = neg_pair(f, v).ok_or(MaliError::Defect(Defect::IrIndex))?;
            let x = pair_node(f, pr, a, b, pair, ubo)?;
            let part = lone_node(pr, P::Leaf(Leaf::Part { x, h }), place)?;
            wide_node(pr, P::Op(Alu::F2f32, [part, 0, 0]), place)
        }
        _ => {
            let x = lane_tree(f, pr, v, pair, ubo)?;
            wide_node(pr, P::Op(Alu::F2f32, [x, 0, 0]), place)
        }
    }
}

/// The row of a [`Pairs::wide`] node `x` over its sources' values `s`.
pub(super) fn wide_row(p: &mut Prog<'_>, pr: &Pairs, x: u8, s: &[Src; 3], rows: &mut u128) -> Result<Src, MaliError> {
    let P::Op(a, _) = pr.nodes[x as usize] else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let r = |op: Alu, bits: u8| Row { op, bits, width: 1 };
    Ok(Src::ssa(match a {
        /* the 16-bit sources' low half: a lane alone, or a pair's half the
         * operand names (`F16_TO_F32 r5, u2.w0.h1`) */
        Alu::I2i32 | Alu::F2f32 => row(p, rows, r(a, 32), &[s[0]])?,
        Alu::Bcsel => row(p, rows, r(a, 32), &s[..3])?,
        Alu::F2f16 => row(p, rows, r(a, 16), &[s[0]])?,
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    }))
}

/// Node `n` is a uniform's aligned pair in order (`u2.w0`), the dividend of
/// a quotient pair in a shader with an early-return chain (a [`Pairs::wide`]
/// node in the graph, which [`wide_side`] makes before the chain's sides):
/// Mesa divides it on the uniform's own word (gm2_ideaslane_6's `FMA.v2f16
/// r1, u2.w0, r4^.h00, r1^.neg` of `q.xy / q.w`), as a varying's converted
/// pair ([`divided_pair`]). No other reference draws a uniform dividend.
pub(super) fn early_return_quotient(pr: &Pairs, n: u8) -> bool {
    matches!(pr.nodes[n as usize], P::Leaf(Leaf::Uniform { comp, swz: Swz::H01, .. }) if comp % 2 == 0)
        && pr.wide[..pr.n].iter().any(|&w| w)
}

/// `v` is a lane of a vector `fneg` with a partner in its aligned pair:
/// the pair's two lanes and `v`'s half.
fn neg_pair(f: &Fs<'_>, v: Val) -> Option<(Val, Val, u8)> {
    let Val::Lane(n, _) = v else { return None };
    if !matches!(f.alu_of(v), Some((Alu::Fneg, _))) || !f.is_vector_node(n) {
        return None;
    }
    let o = f.origin[n as usize] as usize;
    let mut w = usize::from(*f.ir_comps.get(o)?).min(4);
    let lanes = *f.ir_vals.get(o)?;
    /* the lanes past the last one read are gone (`nir_opt_shrink_vectors`:
     * `vec3(-p)`'s w, so z is an operation of its own) */
    while w > 1 && !f.read(lanes[w - 1]) {
        w -= 1;
    }
    let i = lanes[..w].iter().position(|&x| x == v)?;
    let (a, b) = (lanes[i & !1], *lanes.get((i & !1) + 1).filter(|_| (i & !1) + 1 < w)?);
    let neg = |x: Val| matches!(f.alu_of(x), Some((Alu::Fneg, _)));
    (neg(a) && neg(b)).then_some((a, b, (i % 2) as u8))
}

/// The pair of mates `lo`, `hi` ([`Pairs::mate`]) is the one whose
/// [`vectorise`] is under way ([`Pairs::open`]): a lane of it that the pair
/// builds alone is that lane's own tree, not the pair again.
pub(super) fn mate_open(pr: &Pairs, lo: u16, hi: u16) -> bool {
    pr.open[..pr.nopen].contains(&(Val::Lane(lo, 0), Val::Lane(hi, 0)))
}

/// `b`, the partner lane of a vector operation's pair, is undefined and the
/// shader has an early-return chain (a [`Pairs::wide`] node in the graph): the
/// shared quotient `p.xyz / p.w` of several lamps (gm2_ideaslane_7) keeps a
/// fourth lane the walk left undefined, and its z is an operation of its
/// own (`FMA.v2f16 r3, r2.h00, r1.h00, 0x0.neg`). Elsewhere such a pair
/// keeps its refusal (deqp_fcr4_mat3_mat3_mul_mp, [`Fs::pair_lane`]).
pub(super) fn undef_partner(pr: &Pairs, b: Val) -> bool {
    b == Val::Undef && pr.wide[..pr.n].iter().any(|&w| w)
}
