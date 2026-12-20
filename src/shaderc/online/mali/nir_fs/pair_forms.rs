// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The predicates that decide how two lanes pair.

use super::*;

/// `v` is a 16-bit select of one lane on its own fp16 compare whose sides
/// are computed (the form [`lane_tree`]'s `Bcsel` arm takes), all of it
/// computed from the narrowed position ([`reaches_frag16`]): not a select
/// of constants (cflow_74_ifoutput's, [`select_lane`]). Another select
/// beside a constant in the colour has no reference here.
pub(super) fn lone_select(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    match f.alu_of(v) {
        Some((Alu::Bcsel, [m, t, e])) => {
            nd.bits == 16
                && f.mask16(m)
                && matches!(f.alu_of(m), Some((Alu::Fcmp(_), _)))
                && !(matches!(t, Val::Const(_)) && matches!(e, Val::Const(_)))
                && reaches_frag16(f, v, 0)
        }
        _ => false,
    }
}

/// `v` is the 16-bit `b2f` of an fp32 compare of two varyings' lanes
/// ([`lane_tree`]'s arm of [`Leaf::Word`] operands): a lane alone, its
/// mask's `MUX.v2i16 0x0, 0x3C000000.h11, m.h00`. After a constant in its
/// colour word, the lane is the word's high half (deqp_fsint2_step_lowp_vec2's
/// `color.yz = step(in0, in1)`: `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`).
pub(super) fn varying_cmp_b2f(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let Some((Alu::B2f, [m @ Val::Lane(mn, 0), ..])) = f.alu_of(v) else { return false };
    f.nir.nodes[n as usize].bits == 16
        && f.nir.nodes[mn as usize].bits == 32
        && matches!(f.alu_of(m), Some((Alu::Fcmp(_), [a, b, _]))
            if [a, b].iter().all(|&x| f.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS)))
}

/// `v` is such a `b2f` ([`varying_cmp_b2f`]) of a mediump shader whose
/// compare is a lane of a vector compare that `nir_opt_vectorize` pairs
/// with another lane before the late rule (each operand the same value
/// in both, or one aligned pair of a varying's components): Mesa keeps
/// that pair one fp16 compare, its `b2f` the `.f1` result
/// (deqp_intval3_opfs_step_float_vec2_mediump's `step(v_in0.z, v_in1.yx)`:
/// `FCMP_OR.v2f16.ge.f1 r0, r1^.h10, r0^.h00, 0x0`), which these nodes do
/// not draw. Of `step(v_in0.wy, v_in1.yx)` the `w` and `y` lanes pair no
/// way, so each compare is fp32 (deqp_fsint2_step_lowp_vec2).
pub(super) fn fp16_cmp_pairs(f: &Fs<'_>, v: Val) -> bool {
    let Some((Alu::B2f, [Val::Lane(c, 0), ..])) = f.alu_of(v) else { return false };
    if f.prec.highp {
        return false;
    }
    let nd = f.nir.nodes[c as usize];
    let pairs = |x: Val, y: Val| {
        x == y
            || match (f.input_lane(x), f.input_lane(y)) {
                (Some((v, i)), Some((w, j))) => v == w && i / 2 == j / 2,
                _ => false,
            }
    };
    let at = f.origin[c as usize];
    (0..f.nir.n).any(|k| {
        let o = f.nir.nodes[k];
        k != c as usize
            && f.origin[k] == at
            && o.kind == nd.kind
            && pairs(nd.src[0], o.src[0])
            && pairs(nd.src[1], o.src[1])
    })
}

/// `v` is a 16-bit select that [`bcsel_const_ops`] made: a mediump
/// compare's mask with a computed operand, a constant on one side and a
/// computed fp16 sum or product on the other (gm2_nbshrf_6's `refract`). As a lane
/// alone it is [`lane_tree`]'s `Bcsel` arm, `MUX.v2i16 r1, r1^.h00,
/// 0x38000000.h11, r2^.h00`, then packed with the constant beside it.
pub(super) fn computed_select(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let Some((Alu::Bcsel, [m, t, e])) = f.alu_of(v) else { return false };
    let Some((Alu::Fcmp(_), s)) = f.alu_of(m) else { return false };
    let one_const = matches!(t, Val::Const(_)) != matches!(e, Val::Const(_));
    /* the computed side an fp16 sum or product, not another select or a
     * `b2f` (the `fmul(b2f(a), b)` selects of a compare's product,
     * deqp_fclane_bcast_compare_array, are no such shape) */
    let arith = |x: Val| f.is_f16(x) && matches!(f.alu_of(x), Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _)));
    f.nir.nodes[n as usize].bits == 16
        && f.mask16(m)
        && one_const
        && [t, e].iter().all(|&x| matches!(x, Val::Const(_)) || arith(x))
        && s[..2].iter().any(|&x| f.alu_of(x).is_some())
}

/// `v` is the narrowed position's lane ([`Fs::frag16_lane`]) or a 16-bit
/// operation reading one, through any depth.
pub(super) fn reaches_frag16(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    if f.frag16.is_none() {
        return false;
    }
    if f.frag16_lane(v).is_some() {
        return true;
    }
    let Val::Lane(n, _) = v else { return false };
    let nd = f.nir.nodes[n as usize];
    let Kind::Alu(op) = nd.kind else { return false };
    nd.bits == 16 && depth < 32 && nd.src[..op.arity()].iter().any(|&s| reaches_frag16(f, s, depth + 1))
}

/// Varying lanes `a` and `b` pair only as [`Leaf::Lanes`] ([`vectorise`]'s
/// arms for two lanes of loads the link keeps whole): lanes of different
/// conversions, which as an operation's operands nir_opt_vectorize does not
/// pair (two definitions).
pub(super) fn split_lanes(f: &Fs<'_>, a: Val, b: Val) -> Result<bool, MaliError> {
    if f.alu_of(a).is_some() || f.alu_of(b).is_some() {
        return Ok(false);
    }
    let (Some((v, i)), Some((w, j))) = (f.input_lane(a), f.input_lane(b)) else { return Ok(false) };
    /* a lane the layout placed nowhere is no whole varying's lane, so the
     * pair is no split sum (deqp_irindex_mat4_pair_unread) */
    if !placed(f, v, i) || !placed(f, w, j) {
        return Ok(false);
    }
    let ((k, i), (e, j)) = (index(f, v, i)?, index(f, w, j)?);
    let whole = |k: u8| f.varyings[k as usize].whole;
    Ok(if k == e { i != j && i / 2 != j / 2 && whole(k) } else { whole(k) && whole(e) })
}

/// Two sums of varying lanes nir_opt_vectorize could make one operation of
/// two lanes: each source pair is one lane, or two lanes of one varying in
/// one aligned pair of its components (`alu_srcs_equal`: the same
/// definition and `swizzle[0] & ~1` equal; the varying's `f2f16` is one
/// definition until `nir_lower_alu_width`), or two constants.
pub(super) fn sums_pair(f: &Fs<'_>, sa: &[Val; 3], sb: &[Val; 3]) -> bool {
    (0..2).all(|k| {
        let (x, y) = (sa[k], sb[k]);
        if x == y || matches!((x, y), (Val::Const(_), Val::Const(_))) {
            return true;
        }
        match (f.alu_of(x), f.alu_of(y), f.input_lane(x), f.input_lane(y)) {
            (None, None, Some((v, i)), Some((w, j))) => v == w && i / 2 == j / 2,
            _ => false,
        }
    })
}

/// Lanes `a` and `b` are sums [`vectorise`] keeps one lane each: a source
/// pair of theirs is [`split_lanes`], and neither sum pairs with the other
/// or with another sum of the colour ([`sums_pair`]; deqp_arith_op_binary_add's
/// `in0 + in1.yzx` pairs x with z, which stays refused).
pub(super) fn split_sum(f: &Fs<'_>, a: Val, b: Val) -> Result<bool, MaliError> {
    split_op(f, a, b, Alu::Fadd)
}

/// [`split_sum`] of two `min`s or two `max`es: the same rule
/// (deqp_opform_min_vec3's `min(v_in0.zxy, v_in1.yzx)`, `FMIN.v2f16 r1,
/// r1^.h00, r2.h11` per lane, then `MKVEC.v2i16 r1, r1^.h0, r3^.h0`). A
/// lane that pairs with another of the colour (a scalar bound,
/// deqp_opform_clamp_vec3_float's `FMAX.v2f16 r1, r1^, r0.h00` of y and
/// z) stays refused.
pub(super) fn split_minmax(f: &Fs<'_>, a: Val, b: Val) -> Result<bool, MaliError> {
    match (f.alu_of(a), f.alu_of(b)) {
        (Some((op @ (Alu::Fmin | Alu::Fmax), _)), Some((o2, _))) if o2 == op => split_op(f, a, b, op),
        _ => Ok(false),
    }
}

/// [`split_sum`] of two products of varyings' lanes: the same rule
/// (deqp_fclres_k0_mul_vec2_lp's `v_in0.wy * v_in1.yx`, `FMA.v2f16 r1,
/// r1^.h00, r2.h11, 0x0.neg` per lane). A product with a uniform's word or a
/// computed lane has no reference as two lanes apart
/// (deqp_fsunires_mat4_compmult_dyn stays refused).
pub(super) fn split_product(f: &Fs<'_>, a: Val, b: Val) -> Result<bool, MaliError> {
    let (Some((Alu::Fmul, sa)), Some((Alu::Fmul, sb))) = (f.alu_of(a), f.alu_of(b)) else { return Ok(false) };
    if ![sa[0], sa[1], sb[0], sb[1]].iter().all(|&v| f.alu_of(v).is_none() && f.varying_lane(v)) {
        return Ok(false);
    }
    split_op(f, a, b, Alu::Fmul)
}

/// [`split_sum`] for operation `want` (`fadd`, `fmul`, `fmin` or `fmax`).
pub(super) fn split_op(f: &Fs<'_>, a: Val, b: Val, want: Alu) -> Result<bool, MaliError> {
    let (Some((oa, sa)), Some((ob, sb))) = (f.alu_of(a), f.alu_of(b)) else { return Ok(false) };
    if oa != want || ob != want {
        return Ok(false);
    }
    if a == b || !(split_lanes(f, sa[0], sb[0])? || split_lanes(f, sa[1], sb[1])?) || sums_pair(f, &sa, &sb) {
        return Ok(false);
    }
    let Some(colour) = f.colour else { return Ok(false) };
    /* every sum the colour reads, a few operations deep (the sums under
     * `* 0.25 + 0.5`) */
    let mut stack = [Val::Undef; 64];
    let mut n = 0;
    for c in colour {
        stack[n] = c;
        n += 1;
    }
    let mut seen = 0;
    while n > 0 && seen < 256 {
        n -= 1;
        seen += 1;
        let c = stack[n];
        let Some((op, sc)) = f.alu_of(c) else { continue };
        if op == want && ((c != a && sums_pair(f, &sa, &sc)) || (c != b && sums_pair(f, &sb, &sc))) {
            return Ok(false);
        }
        for &s in &sc[..op.arity()] {
            if n < stack.len() {
                stack[n] = s;
                n += 1;
            }
        }
    }
    Ok(true)
}

/// Lanes `x` and `y` are halves of two different words of Mesa's fp16
/// uniform block, one of them a matrix's (or vector's) row: two loads
/// (`load_ubo` of each column) that `nir_opt_vectorize` does not share
/// (`alu_srcs_equal`: one definition), so an operation over them is a lane
/// alone each ([`vectorise`]'s product arm). Two one-component rows are
/// packed by [`vectorise`]'s group B arm instead (deqp_unif2_fs_other).
pub(super) fn matrix_halves(f: &Fs<'_>, ubo: &UboLayout, x: Val, y: Val) -> bool {
    let (Some(d), Some(e)) = (f.uniform_dword(x), f.uniform_dword(y)) else { return false };
    match (ubo.half(d), ubo.half(e)) {
        (Some((w, _, _)), Some((v, _, _))) => {
            w != v && (ubo.row_comps(d).is_some_and(|n| n > 1) || ubo.row_comps(e).is_some_and(|n| n > 1))
        }
        _ => false,
    }
}

/// Lanes `a` and `b` are the same lane of two vector operations (an
/// `ffma`, `fadd` or `fmul` of [`Fs::pair_lane`], each with its mate lane)
/// of two IR instructions, over halves of two words of a mediump uniform
/// matrix ([`matrix_halves`]) and no varying's lane: one row of a matrix
/// product, `res[0][0]` beside `res[1][0]`. `nir_opt_vectorize` keeps each
/// column's instruction one operation of two lanes, so the two lanes are
/// halves of their columns' pairs ([`lane_tree`]'s [`Leaf::Part`]), not
/// one operation of the row (deqp_fsunif_mat2_mul_mat2). A varying
/// factor (deqp_fsunires_mat4_compmult_dyn) keeps its refusal.
pub(super) fn column_first(f: &Fs<'_>, ubo: &UboLayout, a: Val, b: Val) -> bool {
    let (Val::Lane(na, _), Val::Lane(nb, _)) = (a, b) else { return false };
    let (Some((la, i, wa)), Some((lb, j, wb))) = (f.pair_lane(a, None), f.pair_lane(b, None)) else { return false };
    let mate = |l: &[Val; 4], i: usize, w: usize| (i ^ 1) < w && l[i ^ 1] != Val::Undef;
    let (Some((oa, sa)), Some((ob, sb))) = (f.alu_of(a), f.alu_of(b)) else { return false };
    a != b
        && i == j
        && f.origin[na as usize] != f.origin[nb as usize]
        && mate(&la, i, wa)
        && mate(&lb, j, wb)
        && oa == ob
        && matches!(oa, Alu::Ffma | Alu::Fadd | Alu::Fmul)
        && (0..oa.arity()).any(|k| matrix_halves(f, ubo, sa[k], sb[k]))
        && !sa[..oa.arity()].iter().chain(&sb[..ob.arity()]).any(|&x| f.input_lane(x).is_some())
}

/// Lanes `a` and `b`, the colour's first word, are the same operation of
/// two IR instructions of two lanes, each on a lane of a matrix varying's
/// column (a mediump `mat2`'s `res[0][0], res[1][0]`): a sum, product or
/// `ffma` ([`Fs::pair_lane`]; a column whose other lane nothing reads is an
/// operation of one lane, deqp_fcr4_mat2_float_mul_lp's `FMA.v2f16 r3,
/// r0.h00, r2.h00, 0x0.neg` beside the factored sum of the other two), or a
/// negation. `nir_opt_vectorize` pairs the lanes of each column's
/// operation on the column's own `f2fmp` pair, never a lane of one column
/// with a lane of the other ([`vectorise`]). A `mat3` or `mat4` column, a
/// highp matrix, or such a pair as an operation's operand has no reference
/// here.
pub(super) fn column_lanes(f: &Fs<'_>, a: Val, b: Val) -> bool {
    let (Val::Lane(na, _), Val::Lane(nb, _)) = (a, b) else { return false };
    let mat = |l: u8| f.mat_col.checked_shr(u32::from(l)).is_some_and(|m| m & 3 != 0);
    let two = |v: Val| matches!(v, Val::Lane(n, _) if f.ir_comps.get(f.origin[n as usize] as usize) == Some(&2));
    let lane = |v: Val| {
        two(v)
            && (f.pair_lane(v, None).filter(|&(_, i, w)| w <= 2 && i < 2).is_some()
                || (f.wide(v) && matches!(f.alu_of(v), Some((Alu::Fneg, _)))))
            && f.alu_of(v).is_some_and(|(op, s)| {
                s[..op.arity()].iter().any(|&x| {
                    f.alu_of(x).is_none()
                        && (f.input_lane(x).is_some_and(|(l, _)| mat(l)) || f.uniform_dword(x).is_some())
                })
            })
    };
    a != b
        && !f.prec.highp
        && f.alu_of(a).map(|x| x.0) == f.alu_of(b).map(|x| x.0)
        && f.colour.is_some_and(|c| (a, b) == (c[0], c[1]))
        && f.origin[na as usize] != f.origin[nb as usize]
        && lane(a)
        && lane(b)
}

/// One of lanes `a` and `b` is paired by [`mates`] with a lane that is not
/// the other: the two are no operation of two lanes.
pub(super) fn mated_apart(pr: &Pairs, a: Val, b: Val) -> bool {
    let (Val::Lane(na, _), Val::Lane(nb, _)) = (a, b) else { return false };
    let mate = |n: u16| pr.mate.get(n as usize).copied().flatten();
    let other = |n: u16, o: u16| mate(n).is_some_and(|(lo, hi)| lo != o && hi != o);
    other(na, nb) || other(nb, na)
}

/// Node `n` is an `ffma` of a dot product's chain of three or four lanes
/// (one IR instruction: `fmul`, then an `ffma` a lane, each the addend of
/// the next), not a lane of a vector `ffma`: every other `ffma` of its
/// instruction is up or down its chain of addends.
pub(super) fn dot_chain(f: &Fs<'_>, n: u16) -> bool {
    let ffma = |k: usize| matches!(f.nir.nodes[k].kind, Kind::Alu(Alu::Ffma));
    let reaches = |from: usize, to: usize| {
        let mut cur = from;
        for _ in 0..4 {
            if cur == to {
                return true;
            }
            match f.nir.nodes[cur] {
                NirNode { kind: Kind::Alu(Alu::Ffma), src: [_, _, Val::Lane(a, _)], .. } => cur = a as usize,
                _ => return false,
            }
        }
        false
    };
    let n = n as usize;
    let others = || (0..f.nir.n).filter(|&k| k != n && f.origin[k] == f.origin[n] && ffma(k));
    /* (a dot product of four lanes has no reference here: the `mat4`
     * control deqp_fcr4_vec4_mat4_mul_mp sums two of them, and Mesa appends
     * the second chain's products to the first's) */
    ffma(n) && others().count() == 1 && others().all(|k| reaches(n, k) || reaches(k, n))
}

/// Lanes `a` and `b`, one word of the colour, are sums, products, `ffma`s
/// (a dot product's chain: deqp_fcr4_vec2_mat2_mul_lp's `v_coords *
/// v_mat2`, two `FMA.v2f16` of one lane a column, then `MKVEC.v2i16 r1,
/// r0.h0, r1^.h0`) and negations two scalar IR operations made (no lane of a vector operation,
/// [`Fs::is_vector_node`]) that [`mates`] did not pair, each over the lanes
/// of generic varyings and constants alone: each its own tree
/// ([`vectorise`]). Another leaf (a uniform, a texel, the position) has
/// its own forms' arms, and such a pair as an operation's operand has no
/// reference (gm2_fsarith2_3's `normalize(vec3(d.x - d.y, d.x - d.z, h))`
/// stays refused).
pub(super) fn scalar_pair(f: &Fs<'_>, pr: &Pairs, a: Val, b: Val) -> bool {
    /* Some(a varying's lane among the leaves) */
    fn walk(f: &Fs<'_>, pr: &Pairs, v: Val, depth: u8) -> Option<bool> {
        match (f.alu_of(v), v) {
            (Some((op @ (Alu::Fadd | Alu::Fmul | Alu::Fneg | Alu::Ffma), s)), Val::Lane(n, _)) if depth < 16 => {
                let lone = f.nir.nodes[n as usize].bits == 16
                    && (!f.is_vector_node(n) || dot_chain(f, n))
                    && pr.mate.get(n as usize).copied().flatten().is_none();
                if !lone {
                    return None;
                }
                let mut x = false;
                for &v in &s[..op.arity()] {
                    x |= walk(f, pr, v, depth + 1)?;
                }
                Some(x)
            }
            (Some(_), _) => None,
            (None, Val::Const(_)) => Some(false),
            (None, _) if f.uniform_dword(v).is_some() => Some(false),
            (None, _) => f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS).map(|_| true),
        }
    }
    let (Val::Lane(na, _), Val::Lane(nb, _)) = (a, b) else { return false };
    a != b
        && f.colour.is_some_and(|c| (a, b) == (c[0], c[1]) || (a, b) == (c[2], c[3]))
        && f.alu_of(a).is_some()
        && f.alu_of(b).is_some()
        && f.origin[na as usize] != f.origin[nb as usize]
        && walk(f, pr, a, 0) == Some(true)
        && walk(f, pr, b, 0) == Some(true)
}

/// The lane `nir_opt_vectorize` pairs the fp32 uniform word's narrowing
/// `v` ([`Fs::wide_uniform`]) with, and whether `v` is the pair's first:
/// it hashes a source by its component's aligned pair (`swizzle[0] &
/// ~(max_vec - 1)`, nir_opt_vectorize.c:55-66, `max_vec` 2 for a 16-bit
/// result) and joins an instruction with the first unpaired one of the same
/// hash, in instruction order (:651-686), the earlier one's lane first
/// (:549-609). A struct's members are one load then (the struct at an
/// even word), so the aligned pair is the word's (`w / 2`).
pub(super) fn wide_mate(f: &Fs<'_>, ubo: &UboLayout, v: Val) -> Option<(Val, bool)> {
    /* a struct member's word ([`UboLayout::struct_word`]); a matrix
     * column's or an array element's is a load of its own */
    let word = |x: Val| {
        let d = f.wide_uniform(x)?;
        ubo.word(d).filter(|&w| ubo.half(d).is_none() && ubo.struct_word(w))
    };
    let mut open: [Option<(Val, u16)>; 8] = [None; 8];
    for &id in &f.nir.order[..f.nir.len] {
        let x = Val::Lane(id, 0);
        let Some(w) = word(x) else { continue };
        match open.iter().position(|o| o.is_some_and(|(_, k)| k / 2 == w / 2)) {
            Some(i) => {
                let (m, _) = open[i].take()?;
                if m == v {
                    return Some((x, true));
                }
                if x == v {
                    return Some((m, false));
                }
            }
            None => {
                let i = open.iter().position(|o| o.is_none())?;
                open[i] = Some((x, w));
            }
        }
    }
    None
}

/// The node of the fp32 uniform word's narrowing `v` alone: a half of the
/// pair [`wide_mate`] makes ([`Leaf::WidePair`] read through
/// [`Leaf::Part`]), or its own narrowing ([`Leaf::WideLane`]).
pub(super) fn wide_lane(
    f: &Fs<'_>,
    pr: &mut Pairs,
    v: Val,
    place: (u32, u8),
    ubo: &UboLayout,
) -> Result<PairId, MaliError> {
    let at = |x: Val| -> Result<(u16, u8), MaliError> {
        let d = f.wide_uniform(x).ok_or(MaliError::Defect(Defect::IrIndex))?;
        let w = ubo.word(d).ok_or(MaliError::FsUniform)?;
        let (base, _) = ubo.load_of(w).ok_or(MaliError::FsUniform)?;
        Ok((base, (w - base) as u8))
    };
    let Some((m, first)) = wide_mate(f, ubo, v) else {
        let (base, comp) = at(v)?;
        return lone_node(pr, P::Leaf(Leaf::WideLane { base, comp }), place);
    };
    let ((b0, c0), (b1, c1)) = if first { (at(v)?, at(m)?) } else { (at(m)?, at(v)?) };
    let leaf = P::Leaf(Leaf::WidePair { b0, c0, b1, c1 });
    let w = match (0..pr.n).find(|&i| pr.nodes[i] == leaf) {
        Some(i) => PairId::new(i),
        None => pr.push(leaf, place)?,
    };
    lone_node(pr, P::Leaf(Leaf::Part { x: w, h: u8::from(!first) }), place)
}
