// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! TEX_MULTI's chain of look-ups through `refract()` (glmark2 refract fs
//! 3fae; docs/notes/mali-fs-refract.md, "fs 3fae's look-ups"), and the
//! specular term beside it ("fs 3fae's specular term").

use super::*;

/// A one-lane fp16 operation of the kinds a refract chain adds under a
/// coordinate: the normalize's `frsq`, a divide's `frcp`, `refract`'s
/// compare and select.
fn chain_op(nd: NirNode) -> bool {
    matches!(nd, NirNode { kind: Kind::Alu(Alu::Frsq | Alu::Frcp | Alu::Fcmp(_) | Alu::Bcsel), bits: 16, width: 1, .. })
}

/// `nd` is the fp16 `frcp` of a uniform's lane.
pub(super) fn uniform_rcp(f: &Fs<'_>, nd: NirNode) -> bool {
    matches!(nd, NirNode { kind: Kind::Alu(Alu::Frcp), bits: 16, width: 1, src }
        if matches!(src[0], Val::Lane(u, _) if matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. })))
}

/// The shader of [`multi16`] has a computed coordinate that reads, through
/// fp16 arithmetic, a `frsq`, a `frcp`, a compare or a select
/// (gm2_refrtex_1..3): its coordinates pair as [`pair_chain`]'s, not
/// [`pair_coords`]'s.
pub(super) fn coord_chain(f: &Fs<'_>) -> bool {
    let mut seen = [false; MAX_NODES];
    let mut stack = [0u16; 128];
    let mut sp = 0;
    for (_, t) in f.live_look_ups() {
        if t.coord != TexCoord::Computed {
            continue;
        }
        for v in &f.nir.nodes[t.node as usize].src[..2] {
            if let (Some((n, _)), true) = (alu16(f, *v), sp < stack.len()) {
                stack[sp] = n;
                sp += 1;
            }
        }
    }
    while sp > 0 {
        sp -= 1;
        let n = stack[sp];
        if core::mem::replace(&mut seen[n as usize], true) {
            continue;
        }
        let nd = f.nir.nodes[n as usize];
        /* a step's reciprocal of a uniform lane is no link of a chain
         * (terrain fs c549's `1.0 / resolution.x`, gm2_terrtex_1:
         * [`tilt_pair`]'s step) */
        if chain_op(nd) && !uniform_rcp(f, nd) {
            return true;
        }
        let Kind::Alu(op) = nd.kind else { continue };
        for v in &nd.src[..op.arity()] {
            if let (Some((m, _)), true) = (alu16(f, *v), sp < stack.len()) {
                stack[sp] = m;
                sp += 1;
            }
        }
    }
    false
}

/// The fp16 lanes `(a, b)` of a chain's coordinate as one source of a
/// two-lane node (gm2_refrtex_1..3): [`coord_pair`]'s constants, texel
/// words and aligned pairs; one lane read twice its low half in both lanes
/// (`.h00`: the normalize's `FRSQ`, `refract`'s scalars, a divide's
/// `FRCP`); two one-lane operations alike one operation of two lanes over
/// their sources' pairs, two selects on one mask among them (`MUX.v2i16
/// r1, r1^, 0x0, r2^.h00`). The later of the two lanes' nodes becomes the
/// operation of two lanes, in its place, and every reader of either lane
/// reads its lane of it: NIR has the GLSL vector's `xy` as one value, read
/// by each coordinate and, lane by lane, by the dot products. Any other
/// pair: None.
fn chain_pair(f: &mut Fs<'_>, a: Val, b: Val, depth: u8) -> Result<Option<Val>, MaliError> {
    let half = |v: u32| f16_rtne(v).map(u32::from).ok_or(MaliError::Fp16Inexact);
    match (a, b) {
        (Val::Const(p), Val::Const(q)) => return Ok(Some(Val::Const(half(p)? | half(q)? << 16))),
        (Val::Lane(n, c), Val::Lane(m, d))
            if n == m
                && c / 2 == d / 2
                && (c == d || (c % 2 == 0 && d == c + 1))
                && matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Tex, bits: 16, .. }) =>
        {
            let swz = match (c == d, c % 2) {
                (false, _) => Swz::H01,
                (true, 0) => Swz::H00,
                _ => Swz::H11,
            };
            let mut at = 0;
            return Ok(Some(Val::Pair(texel_word(f, n, c / 2, &mut at)?, swz)));
        }
        (Val::Lane(n, c), Val::Lane(m, d)) if n == m => {
            let nd = f.nir.nodes[n as usize];
            let swz = match (nd.kind, nd.bits, nd.width, c, d) {
                (Kind::Alu(_), 16, 2, 0, 1) => Swz::H01,
                (Kind::Alu(_), 16, 1 | 2, 0, 0) => Swz::H00,
                (Kind::Alu(_), 16, 2, 1, 1) => Swz::H11,
                _ => return Ok(None),
            };
            return Ok(Some(Val::Pair(n, swz)));
        }
        _ => {}
    }
    let (Val::Lane(n, 0), Val::Lane(m, 0)) = (a, b) else { return Ok(None) };
    let (x, y) = (f.nir.nodes[n as usize], f.nir.nodes[m as usize]);
    let (Kind::Alu(op), 16, 1) = (x.kind, x.bits, x.width) else { return Ok(None) };
    if y.kind != x.kind || y.bits != 16 || y.width != 1 {
        return Ok(None);
    }
    if depth > 64 {
        return Err(MaliError::TexCount);
    }
    if !matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fneg | Alu::Bcsel) {
        return Ok(None);
    }
    let mut src = [Val::Undef; 3];
    for k in 0..op.arity() {
        /* read again: a source's pairing moves the readers of its lanes */
        let (a, b) = (f.nir.nodes[n as usize].src[k], f.nir.nodes[m as usize].src[k]);
        match chain_pair(f, a, b, depth + 1)? {
            Some(v) => src[k] = v,
            None => return Ok(None),
        }
    }
    /* a select's mask is one lane's compare, read as `.h00` */
    if op == Alu::Bcsel && !matches!(src[0], Val::Pair(_, Swz::H00)) {
        return Ok(None);
    }
    let pos = |f: &Fs<'_>, id: u16| f.nir.order[..f.nir.len].iter().position(|&o| o == id);
    let defect = MaliError::Defect(Defect::IrIndex);
    let (pn, pm) = (pos(f, n).ok_or(defect)?, pos(f, m).ok_or(defect)?);
    /* the later lane's node becomes the operation of two lanes: its
     * place, its instruction and its number stay */
    let id = if pn > pm {
        redirect(f, m, Val::Lane(n, 1));
        n
    } else {
        redirect(f, m, Val::Lane(m, 1));
        redirect(f, n, Val::Lane(m, 0));
        m
    };
    f.nir.nodes[id as usize] = NirNode { kind: x.kind, src, bits: 16, width: 2 };
    Ok(Some(Val::Pair(id, Swz::H01)))
}

/// The coordinates of a chain ([`coord_chain`]), each an operation of two
/// lanes ([`chain_pair`]); one that does not pair is refused as before
/// ([`MaliError::TexCount`]).
pub(super) fn pair_chain(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let dependent = tex_dependent(f);
    for j in 0..f.nlook {
        let t = f.look_ups[j];
        if !t.live() || t.coord != TexCoord::Computed {
            continue;
        }
        let nd = f.nir.nodes[t.node as usize];
        let Some(Val::Pair(id, Swz::H01)) = chain_pair(f, nd.src[0], nd.src[1], 0)? else {
            return Err(MaliError::TexCount);
        };
        f.nir.nodes[t.node as usize].src[..2].copy_from_slice(&[Val::Lane(id, 0), Val::Lane(id, 1)]);
    }
    reflect_neg(f)?;
    colour_ffma(f);
    nir::dce(&mut f.nir, None);
    if dependent {
        tree_order(f)?;
    }
    Ok(())
}

/// `reflect`'s `-2.0 * dot(N, I)` beside a chain (gm2_refrtex_4's
/// specular term): the front end's `fmul(d, -2.0)`, read only as the first
/// source of `ffma`s, is `fadd(d, d)` and an `fneg` each reader folds as a
/// modifier, as [`reflect_scale`] has it on the pair graph (`FADD.v2f16 r7,
/// r7^.h00, r7^.h00`, then `FMA.v2f16 r0, r7.neg.h00, r4^, r0^`).
fn reflect_neg(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let mut k = 0;
    while k < f.nir.len {
        let id = f.nir.order[k];
        k += 1;
        let nd = f.nir.nodes[id as usize];
        let d = match nd {
            NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, src: [d, Val::Const(F32_MINUS_TWO), _] }
            | NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, src: [Val::Const(F32_MINUS_TWO), d, _] } => d,
            _ => continue,
        };
        if !matches!(d, Val::Lane(..)) || !reflect_scale(f, Val::Lane(id, 0)) {
            continue;
        }
        f.nir.nodes[id as usize] = NirNode { kind: Kind::Alu(Alu::Fadd), src: [d, d, Val::Undef], ..nd };
        let neg = NirNode { kind: Kind::Alu(Alu::Fneg), src: [Val::Undef; 3], bits: 16, width: 1 };
        let n = f.nir.insert_before(k, neg)?;
        f.origin[n as usize] = f.origin[id as usize];
        redirect(f, id, Val::Lane(n, 0));
        f.nir.nodes[n as usize].src[0] = Val::Lane(id, 0);
        k += 1;
    }
    Ok(())
}

/// The colour `vecN(s) * c + t` beside a chain (gm2_refrtex_4's `vec4(0.75)
/// * h + c`): the walk's one product of the constant and the lane, read by
/// every colour sum, is Mesa's vector product, fused into the vector sum
/// before the vector is split (`nir_opt_algebraic_late`'s `ffma` of a
/// product used once): each sum is `ffma(c, s, t)`, two of them one
/// `FMA.v2f16 r1, u6.w1, r0.h00, r2^` once paired.
fn colour_ffma(f: &mut Fs<'_>) {
    let colour_sum = |f: &Fs<'_>, u: u16| {
        matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, .. })
            && f.nir.uses(u).all(|(r, _)| matches!(f.nir.nodes[r as usize].kind, Kind::Store { .. }))
    };
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let (NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, src: [a, b, _] }, true) =
            (nd, matches!(nd.src[..2], [Val::Const(_), Val::Lane(..)] | [Val::Lane(..), Val::Const(_)]))
        else {
            continue;
        };
        if f.nir.uses(id).count() < 2 || !f.nir.uses(id).all(|(u, _)| colour_sum(f, u)) {
            continue;
        }
        for j in 0..f.nir.len {
            let u = f.nir.order[j] as usize;
            let s = f.nir.nodes[u].src;
            let t = match (s[0], s[1]) {
                (Val::Lane(m, 0), t) | (t, Val::Lane(m, 0)) if m == id && colour_sum(f, u as u16) => t,
                _ => continue,
            };
            f.nir.nodes[u] = NirNode { kind: Kind::Alu(Alu::Ffma), src: [a, b, t], bits: 16, width: 1 };
        }
    }
}

/// The forms of a chain measured byte-equal to Mesa 26.2.1's drm-shim
/// (tools/mali/testdata/gm2_refrtex_1..4). Under a coordinate: the
/// varyings' conversions, fp16 sums, products, multiply-adds and negations
/// of one lane or two, one-lane `frsq`, `frcp` and compares, selects, and
/// the look-ups' texel words. The colour: texels, or sums, products and
/// multiply-adds of texels, constants and a `pow` ([`multi_forms`]'s, and
/// [`colour_ffma`]'s). Under a `pow` of a constant exponent that the colour
/// reads (3fae's specular term, gm2_refrtex_4): the same fp16 operations
/// and dot products, `reflect`'s multiply-adds ([`reflect_neg`]) and the
/// `max(0.0, ..)` of a dot product (`.clamp_0_inf`). A `max` or a `pow`
/// anywhere else, or an operation of another kind, is not a chain's form:
/// [`MaliError::Arithmetic`]. A uniform, or an admitted operation that
/// neither a coordinate, the colour nor the `pow` reads, has no reference
/// ([`MaliError::TexCount`]).
pub(super) fn chain_forms(f: &Fs<'_>) -> Result<(), MaliError> {
    let node = |v: Val| match v {
        Val::Lane(n, _) | Val::Pair(n, _) => Some(f.nir.nodes[n as usize]),
        _ => None,
    };
    let input = |v: Val| matches!(node(v), Some(NirNode { kind: Kind::Input { .. }, .. }));
    let admitted = |op: Alu| {
        matches!(
            op,
            Alu::F2f16
                | Alu::Vec2
                | Alu::Fadd
                | Alu::Fmul
                | Alu::Ffma
                | Alu::Fneg
                | Alu::Bcsel
                | Alu::Frsq
                | Alu::Frcp
                | Alu::Fcmp(_)
                | Alu::Fclamp(clamp::ZERO_INF)
                | Alu::Fpow
        )
    };
    for &id in &f.nir.order[..f.nir.len] {
        if matches!(f.nir.nodes[id as usize].kind, Kind::Alu(op) if !admitted(op)) {
            return Err(MaliError::Arithmetic);
        }
    }
    /* the nodes the coordinates read, and those a `pow` of a constant
     * exponent reads: the order holds each after its sources */
    let mut under = [false; MAX_NODES];
    let mut spec = [false; MAX_NODES];
    for k in (0..f.nir.len).rev() {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        if let NirNode { kind: Kind::Alu(Alu::Fpow), bits: 16, width: 1, src: [_, Val::Const(_), _] } = nd {
            spec[id as usize] = true;
        }
        let (arity, sp) = match nd.kind {
            Kind::Tex => (2, false),
            Kind::Alu(Alu::Fpow) if spec[id as usize] => (1, true),
            Kind::Alu(op) if under[id as usize] || spec[id as usize] => (op.arity(), spec[id as usize]),
            _ => (0, false),
        };
        for v in &nd.src[..arity] {
            if let Val::Lane(n, _) | Val::Pair(n, _) = *v {
                if sp {
                    spec[n as usize] = true;
                }
                if under[id as usize] || nd.kind == Kind::Tex {
                    under[n as usize] = true;
                }
            }
        }
    }
    /* a `max` or a `pow` beside the look-ups outside the specular term */
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        if matches!(nd.kind, Kind::Alu(Alu::Fclamp(_) | Alu::Fpow)) && (under[id as usize] || !spec[id as usize]) {
            return Err(MaliError::Arithmetic);
        }
    }
    /* a dot product is the walk's chain of one-lane multiply-adds, the
     * last term a product: three terms, a `vec3`'s (a `refract` or a
     * `normalize` of `vec2` or `vec4` has no reference) */
    let terms = |id: u16| {
        let mut n = 1;
        let mut v = Val::Lane(id, 0);
        while let Some((Alu::Ffma, [_, _, tail])) = f.alu_of(v) {
            n += 1;
            v = tail;
        }
        let v = match f.alu_of(v) {
            Some((Alu::Fneg, [p, ..])) => p,
            _ => v,
        };
        matches!(f.alu_of(v), Some((Alu::Fmul, _))).then_some(n)
    };
    let dot_top = |id: u16| {
        matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Ffma), width: 1, .. })
            && !f.nir.uses(id).any(|(u, s)| {
                s == 2 && matches!(f.nir.nodes[u as usize], NirNode { kind: Kind::Alu(Alu::Ffma), width: 1, .. })
            })
    };
    /* `reflect`'s `ffma(-(d + d), N, I)` ([`reflect_neg`]) */
    let reflect = |nd: NirNode| match f.alu_of(nd.src[0]) {
        Some((Alu::Fneg, [s, ..])) => matches!(f.alu_of(s), Some((Alu::Fadd, [a, b, _])) if a == b),
        _ => false,
    };
    let colour = |v: Val| match (v, node(v)) {
        (Val::Const(_), _) => true,
        (_, Some(NirNode { kind: Kind::Tex, .. })) => true,
        (Val::Lane(n, _) | Val::Pair(n, _), Some(NirNode { kind: Kind::Alu(Alu::Fadd | Alu::Fmul), bits: 16, .. })) => {
            !under[n as usize]
        }
        (Val::Lane(n, _), Some(NirNode { kind: Kind::Alu(Alu::Fpow), .. })) => spec[n as usize],
        _ => false,
    };
    for &id in &f.nir.order[..f.nir.len] {
        let nd = f.nir.nodes[id as usize];
        let (u, sp) = (under[id as usize], spec[id as usize]);
        let ok = match nd.kind {
            Kind::Input { .. } | Kind::Store { .. } | Kind::Tex => true,
            Kind::Alu(Alu::F2f16) => nd.bits == 16 && input(nd.src[0]),
            Kind::Alu(Alu::Vec2) => nd.bits == 16 && nd.width == 2 && f.texel(nd.src[0]).is_some(),
            Kind::Alu(Alu::Frsq | Alu::Frcp | Alu::Fcmp(_)) => (u || sp) && nd.bits == 16 && nd.width == 1,
            /* the specular term's own: its `pow` of the clamp, read by the
             * colour, and the clamp of its dot product */
            Kind::Alu(Alu::Fpow) => {
                nd.bits == 16
                    && matches!(f.alu_of(nd.src[0]), Some((Alu::Fclamp(_), _)))
                    && f.nir.uses(id).all(|(r, _)| !under[r as usize] && !spec[r as usize])
            }
            Kind::Alu(Alu::Fclamp(_)) => {
                nd.bits == 16
                    && nd.width == 1
                    && matches!(nd.src[0], Val::Lane(d, 0) if dot_top(d) && terms(d) == Some(3))
            }
            Kind::Alu(Alu::Fadd | Alu::Fmul) if !u && !sp => nd.bits == 16 && nd.src[..2].iter().all(|&v| colour(v)),
            Kind::Alu(Alu::Ffma) if !u && !sp => {
                nd.bits == 16 && matches!(nd.src[0], Val::Const(_)) && nd.src.iter().all(|&v| colour(v))
            }
            Kind::Alu(Alu::Ffma) if sp && !u && nd.width == 1 && reflect(nd) => nd.bits == 16,
            Kind::Alu(_) => (u || sp) && nd.bits == 16 && (!dot_top(id) || terms(id) == Some(3)),
            _ => false,
        };
        if !ok {
            return Err(MaliError::TexCount);
        }
    }
    Ok(())
}

/// The compare `c` is `refract`'s `k < 0.0` with a constant ratio whose
/// fp16 square is below one: `k = 1.0 - c * (1.0 - d * d)` with `0 < c <
/// 1` cannot be negative. Mesa's range analysis gives `d * d` of equal
/// sources no sign below zero, `1 - d * d` at most one and its product
/// with `c` below one (nir_range_analysis.c `fmul_fp_class`,
/// `fadd_fp_class`), so `flt(k, 0.0)` is false (nir_opt_algebraic.py:2047)
/// and the select is its computed side: gm2_refrtex_3's second `refract`,
/// by `1.0 / 1.2`, has no `FCMP_OR` and no `MUX`. A ratio of one or more
/// keeps its select (gm2_nbshrf_6, gm2_refrtex_1, _2).
pub(super) fn refract_never_total(f: &Fs<'_>, c: Val) -> bool {
    let one_minus = |v: Val| match f.alu_of(v) {
        Some((Alu::Fadd, [Val::Const(F32_ONE), n, _])) => match f.alu_of(n) {
            Some((Alu::Fneg, [p, ..])) => f.alu_of(p).filter(|(op, _)| *op == Alu::Fmul).map(|(_, s)| (s[0], s[1])),
            _ => None,
        },
        _ => None,
    };
    let Some((Alu::Fcmp(Cmpf::Lt), [k, Val::Const(0), _])) = f.alu_of(c) else { return false };
    let Some((a, b)) = one_minus(k) else { return false };
    let (sq, om) = match (a, b) {
        (Val::Const(sq), om) | (om, Val::Const(sq)) => (sq, om),
        _ => return false,
    };
    let below_one = f16_rtne(sq).is_some_and(|h| h != 0 && h < 0x3c00);
    below_one && matches!(one_minus(om), Some((x, y)) if x == y && matches!(x, Val::Lane(..)))
}

/// IR value `rcp` is the `frcp` of `1.0 / c` passed as an argument of a
/// built-in the front end expands (`refract(q, n, 1.0 / k)`): one of the
/// quotient's readers is a built-in's scalar step ([`scalar_step`]). GLSL
/// folds a constant argument when it inlines the call, in `float`, and
/// lower_precision rounds the result once (gm2_refrtex_3's `1.0 / 1.2`,
/// the FAU half 0x3aab), where the quotient of an expression is folded on
/// the halves ([`fold_rcp16`], gm2_nbshrf_7's 0x3aaa).
pub(super) fn call_arg_rcp(m: &Module<'_>, rcp: ir::ValueId) -> bool {
    let reads = |op: &ir::Op, v: ir::ValueId| {
        let mut hit = false;
        op.for_each_src(|s| hit |= s.val == v);
        hit
    };
    let one = |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(c)) if c.iter().all(|&k| k == F32_ONE));
    m.instrs.iter().enumerate().any(|(q, op)| {
        let quotient = matches!(op, ir::Op::Alu(AluOp::Fmul, s) if s[1].val == rcp && one(s[0].val));
        quotient
            && m.instrs
                .iter()
                .enumerate()
                .any(|(u, user)| reads(user, ir::ValueId(q as u32)) && scalar_step(m, ir::ValueId(u as u32), 0))
    })
}
