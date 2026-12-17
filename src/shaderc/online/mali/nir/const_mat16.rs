// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A mediump or lowp `const` matrix times an attribute vector at 16 bits
//! (K6a, [`vs_const_mat16`]).

use super::*;

/// fp16 1.0.
const H_ONE: u32 = 0x3c00;

/// One term of [`vs_const_mat16`]'s pair or lane: the column's fp16 halves,
/// the narrowed scale lane, its column (the vector's lane it scales) and
/// whether the pair is cut into its lanes.
#[derive(Clone, Copy)]
struct Term {
    h: [u32; 2],
    scale: Val,
    col: usize,
    split: bool,
}

/// A term of a [`is_const_vec_mat_term`] product, as Mesa's NIR computes it
/// at 16 bits (section 5a of docs/notes/mali-fmares-lowering.md): the sum
/// `c0 * v.x + c1 * v.y + ...` of the `const` columns in column order, cut
/// into aligned lane pairs and an odd lane alone (`nir_lower_alu_width`
/// with `bi_vectorize_filter`), a pair whose column halves are both 0.0 gone
/// (`fmul(a, 0.0)`), and of the two first terms left the earlier one fused
/// (`fadd(fmul(a, b), c)` is `ffma(a, b, c)`, nir_opt_algebraic.py's late
/// fusion), each later one fused over the sum. The front end's chain is
/// `fmul` of column 1, then `ffma`s of columns 0, 2, 3 ([`is_mat_term`]);
/// each pair's state is the value its accumulator lanes hold: 0.0 (no term
/// yet), one term's `fmul` (made here, left to [`dce`] once a later term
/// fuses the term) or a sum. A column's constant is shrunk to the lanes its
/// pairs read, an equal half read again from its first place
/// (`nir_opt_shrink_vectors`), and a pair whose two halves then lie in two
/// words is cut into its lanes and their `vec2` (`alu_is_swizzled_in_bounds`
/// of `nir_lower_alu_width`): deqp_fmares_k6_const_lowp_mat4_vec4's column
/// 3 `(0.2, -0.3, 0.2, 1.0)`, its z and w `FMA.v2f16 r2, u6.w0, r1.h11,
/// 0x0.neg` and `FMA.v2f16 r3, 0x3C000000.h11, r1.h11, 0x0.neg` and
/// `MKVEC.v2i16 r2, r2^.h0, r3^.h0`. An odd lane is scalar arithmetic from
/// the start: 1.0 times the lane over nothing is the lane, the attribute's
/// fp32 lane itself (`f2f32(f2fmp(a))` is `a`;
/// deqp_fmares_k6_const_lowp_mat3_vec3's `z`).
pub(super) fn vs_const_mat16(
    vs: &mut Nir<'_>,
    a: AluOp,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    width: usize,
    out: &mut [Val; 4],
) -> Result<(), MaliError> {
    /* a mat2's or mat3's column has no lane past its rows (the front
     * end's term is four lanes wide): those lanes stay undefined */
    let width = (0..width).take_while(|&i| lane(w, s[0], i) != Val::Undef).count();
    let mut col = [0u32; 4];
    for (i, c) in col.iter_mut().enumerate().take(width) {
        let Val::Const(v) = lane(w, s[0], i) else {
            return Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd });
        };
        *c = half(v)?;
    }
    if width == 0 {
        return Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd });
    }
    /* the components the column's terms read: both lanes of a pair not
     * all 0.0, an odd lane not 0.0 */
    let mut read = [false; 4];
    for k in (0..width).step_by(2) {
        let hi = (k + 1).min(width - 1);
        let live = col[k] != 0 || col[hi] != 0;
        read[k] = live;
        read[hi] = live;
    }
    /* `nir_opt_shrink_vectors`: each read component's place in the
     * shrunk constant */
    let mut uniq = [0u32; 4];
    let (mut n, mut place) = (0usize, [0usize; 4]);
    for i in (0..width).filter(|&i| read[i]) {
        match uniq[..n].iter().position(|&u| u == col[i]) {
            Some(j) => place[i] = j,
            None => {
                uniq[n] = col[i];
                place[i] = n;
                n += 1;
            }
        }
    }
    let raw = lane(w, s[1], 0);
    let narrow = vs_class_of(vs, m, s[1].val)? == Prec::Medium;
    let (Some(l @ Val::Lane(inp, cur)), true) = (vs_lane16(vs, raw, narrow), narrow) else {
        return Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd });
    };
    if !matches!(vs.nodes[inp as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) {
        return Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd });
    }
    let scale = vs_narrow32(vs, l, false)?;
    let cur = usize::from(cur);
    let acc = |i: usize| if a == AluOp::Ffma { lane(w, s[2], i) } else { Val::Const(F32_ZERO) };
    /* the products that become addends (a later column's over one term)
     * stand where the column's `fmul` stood, before every pair's sum of
     * the column (the lowp mat4's z and w `fmul`s of column 3 before the
     * `FMA.v2f16` of x and y); their `vec2` before its reader */
    for k in (0..width.saturating_sub(1)).step_by(2) {
        let t = Term { h: [col[k], col[k + 1]], scale, col: cur, split: place[k] / 2 != place[k + 1] / 2 };
        if t.h == [0, 0] {
            continue;
        }
        if let Some(first) = pair_single(vs, acc(k), acc(k + 1)) {
            if column(vs, inp, first.scale)?.is_some_and(|c| c < cur) {
                product(vs, t)?;
            }
        }
    }
    for k in (0..width).step_by(2) {
        if k + 1 == width {
            let t = Term { h: [col[k]; 2], scale, col: cur, split: false };
            out[k] = lane16(vs, t, raw, acc(k))?;
            continue;
        }
        let t = Term { h: [col[k], col[k + 1]], scale, col: cur, split: place[k] / 2 != place[k + 1] / 2 };
        let [p, q] = pair16(vs, inp, t, [acc(k), acc(k + 1)])?;
        out[k] = p;
        out[k + 1] = q;
    }
    out[width..].fill(Val::Undef);
    Ok(())
}

/// The column of a narrowed lane `scale` of attribute load `inp`: the
/// vector's lane it is the narrowing of.
fn column(vs: &mut Nir<'_>, inp: u16, scale: Val) -> Result<Option<usize>, MaliError> {
    let Kind::Input { comps, .. } = vs.nodes[inp as usize].kind else {
        return Err(MaliError::Defect(Defect::IrIndex));
    };
    for c in 0..comps {
        if vs_narrow_input(vs, inp, c)? == scale {
            return Ok(Some(usize::from(c)));
        }
    }
    Ok(None)
}

/// The odd lane of [`vs_const_mat16`]: scalar arithmetic, folded as
/// nir_opt_algebraic folds it (a 0.0 term gone, 1.0 times the lane over
/// nothing the attribute's own fp32 lane `raw`, a sum over that lane the
/// term fused over the lane's narrowing).
fn lane16(vs: &mut Nir<'_>, t: Term, raw: Val, acc: Val) -> Result<Val, MaliError> {
    let u = Val::Undef;
    let h = t.h[0];
    if h == 0 {
        return Ok(acc);
    }
    let node = |vs: &mut Nir<'_>, op: Alu, src: [Val; 3]| -> Result<Val, MaliError> {
        Ok(Val::Lane(vs_node16w(vs, op, src, 1)?, 0))
    };
    let Val::Lane(inp, _) = raw else { return Err(MaliError::Defect(Defect::IrIndex)) };
    match acc {
        Val::Const(F32_ZERO) if h == H_ONE => Ok(raw),
        Val::Const(F32_ZERO) => node(vs, Alu::Fmul, [Val::Const(h), t.scale, u]),
        Val::Lane(n, _) if n == inp => {
            let z = vs_narrow32(vs, acc, false)?;
            node(vs, Alu::Ffma, [Val::Const(h), t.scale, z])
        }
        Val::Lane(f, 0) if single(vs, f).is_some() => {
            let Some(first) = single(vs, f) else { return Err(MaliError::Defect(Defect::IrIndex)) };
            match column(vs, inp, first.scale)? {
                /* `fadd(fmul(first), fmul(t))`: the earlier column fused,
                 * the later one's product its addend (the first's own
                 * `fmul` left to [`dce`]) */
                Some(c) if c < t.col => {
                    let p = node(vs, Alu::Fmul, [Val::Const(h), t.scale, u])?;
                    node(vs, Alu::Ffma, [Val::Const(first.h[0]), first.scale, p])
                }
                Some(_) => node(vs, Alu::Ffma, [Val::Const(h), t.scale, acc]),
                None => Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd }),
            }
        }
        v if vs_is_f16(vs, v) => node(vs, Alu::Ffma, [Val::Const(h), t.scale, v]),
        _ => Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd }),
    }
}

/// A one-lane `fmul` of a constant and a lane this module made.
fn single(vs: &Nir<'_>, f: u16) -> Option<Term> {
    match vs.nodes[f as usize] {
        NirNode { kind: Kind::Alu(Alu::Fmul), src: [Val::Const(h), scale, Val::Undef], bits: 16, width: 1 } => {
            Some(Term { h: [h, h], scale, col: 0, split: false })
        }
        _ => None,
    }
}

/// The halves of a two-lane fp16 constant operand ([`konst`]).
fn halves(vs: &Nir<'_>, v: Val) -> Option<[u32; 2]> {
    match v {
        Val::Const(h) => Some([h, h]),
        Val::Lane(c, 0) => match vs.nodes[c as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Vec2), src: [Val::Const(x), Val::Const(y), Val::Undef], bits: 16, ..
            } => Some([x, y]),
            _ => None,
        },
        _ => None,
    }
}

/// The term a pair's accumulator lanes `p`, `q` hold when they are one
/// term's `fmul` made by [`pair16`], whole or cut into its lanes (its
/// column not yet known).
fn pair_single(vs: &Nir<'_>, p: Val, q: Val) -> Option<Term> {
    let (Val::Lane(n, 0), Val::Lane(n1, 1)) = (p, q) else { return None };
    if n != n1 {
        return None;
    }
    match vs.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::Fmul), src: [c, Val::Pair(f, swz), Val::Undef], bits: 16, width: 2 } => {
            let scale = Val::Lane(f, if swz == Swz::H11 { 1 } else { 0 });
            Some(Term { h: halves(vs, c)?, scale, col: 0, split: false })
        }
        NirNode {
            kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(x, 0), Val::Lane(y, 0), Val::Undef], bits: 16, ..
        } => {
            let (tx, ty) = (single(vs, x)?, single(vs, y)?);
            (tx.scale == ty.scale).then_some(Term { h: [tx.h[0], ty.h[0]], scale: tx.scale, col: 0, split: true })
        }
        _ => None,
    }
}

/// The constant operand of a whole pair: one half in both (`.h00`) or the
/// `vec2` of the two halves, one word (`select.rs`).
fn konst(vs: &mut Nir<'_>, h: [u32; 2]) -> Result<Val, MaliError> {
    if h[0] == h[1] {
        return Ok(Val::Const(h[0]));
    }
    Ok(Val::Lane(vs_node16(vs, Alu::Vec2, [Val::Const(h[0]), Val::Const(h[1]), Val::Undef])?, 0))
}

/// The `fmul` nodes of term `t` without their `vec2` ([`emit`] finds
/// them, CSE'd).
fn product(vs: &mut Nir<'_>, t: Term) -> Result<(), MaliError> {
    let u = Val::Undef;
    if t.split {
        for h in t.h {
            vs_node16w(vs, Alu::Fmul, [Val::Const(h), t.scale, u], 1)?;
        }
    } else {
        let c = konst(vs, t.h)?;
        let sc = vs_pair16(vs, t.scale, t.scale)?;
        vs_node16(vs, Alu::Fmul, [c, sc, u])?;
    }
    Ok(())
}

/// `op` of term `t` over the addend lanes `acc` (`fmul` without one): a
/// two-lane node, or with `t.split` one node per lane and their `vec2`.
fn emit(vs: &mut Nir<'_>, op: Alu, t: Term, acc: [Val; 2]) -> Result<[Val; 2], MaliError> {
    let u = Val::Undef;
    if t.split {
        let mut l = [u; 2];
        for i in 0..2 {
            let src = [Val::Const(t.h[i]), t.scale, if op == Alu::Ffma { acc[i] } else { u }];
            l[i] = Val::Lane(vs_node16w(vs, op, src, 1)?, 0);
        }
        let v = vs_node16(vs, Alu::Vec2, [l[0], l[1], u])?;
        return Ok([Val::Lane(v, 0), Val::Lane(v, 1)]);
    }
    let c = konst(vs, t.h)?;
    let sc = vs_pair16(vs, t.scale, t.scale)?;
    let ad = if op == Alu::Ffma { vs_pair16(vs, acc[0], acc[1])? } else { u };
    let n = vs_node16(vs, op, [c, sc, ad])?;
    Ok([Val::Lane(n, 0), Val::Lane(n, 1)])
}

/// One pair of [`vs_const_mat16`] over its accumulator lanes `acc`, the
/// scale a lane of attribute load `inp`.
fn pair16(vs: &mut Nir<'_>, inp: u16, t: Term, acc: [Val; 2]) -> Result<[Val; 2], MaliError> {
    if t.h == [0, 0] {
        return Ok(acc);
    }
    if acc == [Val::Const(F32_ZERO); 2] {
        return emit(vs, Alu::Fmul, t, acc);
    }
    if let Some(first) = pair_single(vs, acc[0], acc[1]) {
        match column(vs, inp, first.scale)? {
            /* `fadd(fmul(first), fmul(t))`: the earlier column fused, the
             * later one's product its addend (the first's own `fmul` left
             * to [`dce`]); the front end's head is column 1, so column 0's
             * `ffma` is fused over it as made */
            Some(c) if c < t.col => {
                let p = emit(vs, Alu::Fmul, t, acc)?;
                return emit(vs, Alu::Ffma, first, p);
            }
            Some(_) => return emit(vs, Alu::Ffma, t, acc),
            None => return Err({ std::eprintln!("CFTRACE FusedMultiplyAdd {}:{}", file!(), line!()); MaliError::FusedMultiplyAdd }),
        }
    }
    if acc.iter().all(|&v| vs_is_f16(vs, v)) {
        return emit(vs, Alu::Ffma, t, acc);
    }
    Err(MaliError::FusedMultiplyAdd)
}
