// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Built-in calls and constant matrix chains the walk recognises.

use super::*;

/// Lane `i` of IR source `s` of a value whose lanes are `vals`, when it
/// is a zero or normal float constant.
pub(super) fn const_lane(vals: &[[Val; 4]], s: ir::Src, i: usize) -> Option<f32> {
    match vals.get(s.val.0 as usize)?[s.swizzle[i & 3] as usize & 3] {
        Val::Const(c) if nir::plain(c) => Some(f32::from_bits(c)),
        _ => None,
    }
}

/// Lane `i` of the highp IR operation `a` as the libm call the GLSL front
/// end folds when its arguments are constants: builtin_call.rs expands
/// `pow(x, y)` as `exp2(fmul(y, log2(x)))`, `exp(x)` as `exp2(fmul(x,
/// LOG2_E))` and `log(x)` as `fmul(log2(x), LN_2)`; `log2` and `exp2` are
/// their own. Mesa's folder computes the call once at fp32
/// (`mesa_fold::fold_glsl`, docs/notes/mali-libm-fold.md 1.1). Some((f, x,
/// y)) of the call and its operands; None when a source is no constant or
/// the operation no such call. The inner `log2` and `fmul` of an
/// expansion fold too: their constants are read by nothing else.
pub(in super::super) fn libm_call(
    m: &Module<'_>,
    a: AluOp,
    srcs: &[ir::Src; 3],
    vals: &[[Val; 4]],
    i: usize,
) -> Option<(mesa_fold::Libm, f32, f32)> {
    use mesa_fold::Libm;
    let def = |s: ir::Src| match m.def(s.val) {
        Some(ir::Op::Alu(op, ss)) => Some((*op, *ss)),
        _ => None,
    };
    /* the lane of an inner operation's source read through the outer
     * source's swizzle */
    let inner = |s: ir::Src, t: ir::Src| const_lane(vals, t, s.swizzle[i & 3] as usize);
    let is = |x: Option<f32>, k: f32| x.is_some_and(|x| x.to_bits() == k.to_bits());
    match a {
        AluOp::Flog2 => Some((Libm::Log2, const_lane(vals, srcs[0], i)?, 0.0)),
        AluOp::Fexp2 => match def(srcs[0]) {
            Some((AluOp::Fmul, [p, q, _])) => {
                if let Some((AluOp::Flog2, [x, ..])) = def(q) {
                    let xl = const_lane(vals, x, q.swizzle[srcs[0].swizzle[i & 3] as usize & 3] as usize)?;
                    return Some((Libm::Pow, xl, inner(srcs[0], p)?));
                }
                if is(inner(srcs[0], q), core::f32::consts::LOG2_E) {
                    return Some((Libm::Exp, inner(srcs[0], p)?, 0.0));
                }
                Some((Libm::Exp2, const_lane(vals, srcs[0], i)?, 0.0))
            }
            _ => Some((Libm::Exp2, const_lane(vals, srcs[0], i)?, 0.0)),
        },
        AluOp::Fmul => {
            let (AluOp::Flog2, [x, ..]) = def(srcs[0])? else { return None };
            if !is(const_lane(vals, srcs[1], i), core::f32::consts::LN_2) {
                return None;
            }
            let xl = const_lane(vals, x, srcs[0].swizzle[i & 3] as usize)?;
            Some((Libm::Log, xl, 0.0))
        }
        _ => None,
    }
}

/// The sources `t` and `x` of atan's `fabs(t) * fsign(x)`, `t` the
/// `ffma(fabs(u), res, bcsel(..))` of builtin_call.rs `atan`.
pub(in super::super) fn atan_sign(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> Option<(ir::Src, ir::Src)> {
    let alu = |s: ir::Src| match m.def(s.val) {
        Some(ir::Op::Alu(op, ss)) => Some((*op, *ss)),
        _ => None,
    };
    if a != AluOp::Fmul {
        return None;
    }
    let (AluOp::Fabs, [t, ..]) = alu(srcs[0])? else { return None };
    let (AluOp::Fsign, [x, ..]) = alu(srcs[1])? else { return None };
    let (AluOp::Ffma, [u, _, bias]) = alu(t)? else { return None };
    let shape = matches!(alu(u), Some((AluOp::Fabs, _))) && matches!(alu(bias), Some((AluOp::Bcsel, _)));
    shape.then_some((t, x))
}

/// The sources `x` and `y` of atan2's `ffma(b2f(flip), pi/2, a)` (the IR
/// operation `a` over `srcs`), `flip` the `fle(x, 0.0)` and the instruction
/// after it `bcsel(flip, fabs(x), y)` (builtin_call.rs `atan2`). Lane `j` of
/// `flip` reads lane `j` of both (through their own swizzles).
pub(super) fn atan2_arc(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3]) -> Option<(ir::Src, ir::Src)> {
    let alu = |v: ir::ValueId| match m.def(v) {
        Some(ir::Op::Alu(op, ss)) => Some((*op, *ss)),
        _ => None,
    };
    if a != AluOp::Ffma {
        return None;
    }
    let (AluOp::B2f, [flip, ..]) = alu(srcs[0].val)? else { return None };
    let (AluOp::Fle, [x, ..]) = alu(flip.val)? else { return None };
    let ident = |s: ir::Src| s.swizzle == [0, 1, 2, 3];
    if !ident(flip) {
        return None;
    }
    let (AluOp::Bcsel, [c, ax, y]) = alu(ir::ValueId(flip.val.0 + 1))? else { return None };
    let (AluOp::Fabs, [ax_src, ..]) = alu(ax.val)? else { return None };
    (c.val == flip.val && ident(c) && ax_src.val == x.val).then_some((x, y))
}

/// The `fneg(arc)` (its value, and `arc`) of atan2's select whose test is
/// `flt(fmin, 0.0)` of the `fmin` instruction `id` (builtin_call.rs
/// `atan2`: the `fmin`, the `flt`, the `fneg`, the `bcsel`, in that order).
pub(super) fn atan2_fneg(m: &Module<'_>, a: AluOp, id: usize) -> Option<(ir::ValueId, ir::Src)> {
    if a != AluOp::Fmin {
        return None;
    }
    let flt = id + 1;
    let (neg, sel) = (id + 2, id + 3);
    match (m.instrs.get(flt)?, m.instrs.get(neg)?, m.instrs.get(sel)?) {
        (ir::Op::Alu(AluOp::Flt, f), ir::Op::Alu(AluOp::Fneg, [arc, ..]), ir::Op::Alu(AluOp::Bcsel, [c, t, e]))
            if f[0].val.0 as usize == id
                && c.val.0 as usize == flt
                && t.val.0 as usize == neg
                && e.val == arc.val
                && e.swizzle == arc.swizzle =>
        {
            Some((ir::ValueId(neg as u32), *arc))
        }
        _ => None,
    }
}

/// IR value `v` is a built-in's step whose lanes all hold one scalar: the
/// front end's lane table records 0 for it (ir.rs `Module::lanes`), and
/// every source it reads is a splat, a constant of one value in every lane
/// read, or such a step (`refract`'s `k = 1.0 - eta * eta * (1.0 - d * d)`
/// of the splat `d = dot(N, I)`, builtin_call.rs). A matrix product's
/// steps record 0 too, but read the columns lane by lane: they are not.
pub(super) fn scalar_step(m: &Module<'_>, v: ir::ValueId, depth: u8) -> bool {
    let i = v.0 as usize;
    if depth > 16 || m.lanes.len() != m.instrs.len() || m.lanes.get(i) != Some(&0) {
        return false;
    }
    let Some(ir::Op::Alu(a, srcs)) = m.def(v) else { return false };
    srcs[..ir_arity(*a)].iter().all(|s| {
        let splat = s.swizzle.iter().all(|&c| c == s.swizzle[0]);
        let one_value = match m.def(s.val) {
            Some(ir::Op::ConstF32(c)) => s.swizzle.iter().all(|&k| c[k as usize & 3] == c[s.swizzle[0] as usize & 3]),
            _ => false,
        };
        splat || one_value || scalar_step(m, s.val, depth + 1)
    })
}

/// IR source `s` is a built-in's scalar step ([`scalar_step`]) that
/// multiplies two constants: `refract`'s `eta * eta` (builtin_call.rs),
/// which Mesa's GLSL builtin leaves nested in `eta * (eta * b)`.
pub(super) fn const_square_step(m: &Module<'_>, s: ir::Src) -> bool {
    let konst = |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(_)));
    /* or the square of one value the caller found constant (a `const
     * float` ratio, or `1.0 / k` of one: gm2_refrtex_3's `u4.w0`) */
    scalar_step(m, s.val, 0)
        && matches!(m.def(s.val), Some(ir::Op::Alu(AluOp::Fmul, x))
            if (konst(x[0].val) && konst(x[1].val)) || (x[0].val == x[1].val && x[0].swizzle == x[1].swizzle))
}

/// `ffma(fneg(t), N, fmul(eta, I))` with `t` a built-in's scalar step
/// ([`scalar_step`]): the front end's `refract` (builtin_call.rs), `eta * I
/// - t * N`.
pub(in super::super) fn refract_ffma(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    scalar_step(m, s[0].val, 0)
        && matches!(m.def(s[0].val), Some(ir::Op::Alu(AluOp::Fneg, _)))
        && matches!(m.def(s[2].val), Some(ir::Op::Alu(AluOp::Fmul, _)))
}

/// The reads of IR value `v` (an `If`'s condition is a bool, never a sum's).
pub(in super::super) fn ir_uses(m: &Module<'_>, v: ir::ValueId) -> usize {
    let mut n = 0;
    for op in m.instrs.iter() {
        op.for_each_src(|s| n += usize::from(s.val == v));
    }
    n
}

/// `nir::is_mat_term` for a highp fragment shader: the column a uniform
/// load of a mat4's column or of a vec4 array's element (`mat3(frag[0].xyz,
/// frag[1].xyz, frag[2].xyz)`, whose columns the front end reads as the
/// elements' loads), the scale a splat lane, the accumulator a product.
pub(super) fn is_mat_term_fs(m: &Module<'_>, srcs: &[ir::Src; 3]) -> bool {
    let col = match m.def(srcs[0].val) {
        Some(ir::Op::LoadUniform { dword_off, comps: 4 }) => *dword_off,
        _ => return false,
    };
    let is_col = uniform_extent(m, col)
        .is_ok_and(|(u, _)| u.gl_type as u32 == crate::gl::consts::GL_FLOAT_MAT4 || u.array_len > 1);
    let splat = srcs[1].swizzle.iter().all(|&s| s == srcs[1].swizzle[0]);
    let acc = matches!(m.def(srcs[2].val), Some(ir::Op::Alu(AluOp::Fmul | AluOp::Ffma, _)));
    is_col && splat && acc
}

/// Where an IR value stands in the front end's chain of `m * v` by a
/// constant `v` ([`const_mat_chain`]).
pub(super) enum ChainAt {
    None,
    /// A term the chain's last `ffma` reads (made there, not here).
    Inner,
    /// The chain's last `ffma`: its terms in the columns' order, each the
    /// column and its constant scale, and their number.
    Top([(ir::Src, u32); 4], usize),
}

/// The front end's `m * v` (lower.rs `mat_times_column`, Mesa's GLSL
/// order: `fmul(m1, v.y)`, then `ffma(m0, v.x, ..)`, `ffma(m2, v.z, ..)`,
/// `ffma(m3, v.w, ..)`, every scale a splat lane of one value) whose scales
/// are all constants other than 0.0 and -1.0, each term but the last read
/// once: GLSL's `lower_mat_op_to_vec` makes it `((m0 * v.x + m1 * v.y) +
/// m2 * v.z) + m3 * v.w` (lower_mat_op_to_vec.cpp:157-183), a term by 1.0
/// the column itself (opt_algebraic.cpp's `is_vec_one`), and NIR's rules
/// meet the scalar sums before the late fusion ([`MatSum`]).
pub(super) fn const_mat_chain(m: &Module<'_>, vals: &[[Val; 4]], id: usize) -> ChainAt {
    let scale_of = |v: usize| match m.def(ir::ValueId(v as u32)) {
        Some(ir::Op::Alu(AluOp::Fmul | AluOp::Ffma, s)) => Some(s[1]),
        _ => None,
    };
    /* the next term's `ffma`, when `v` is its accumulator */
    let link_user = |v: usize| -> Option<usize> {
        let scale = scale_of(v)?;
        if ir_uses(m, ir::ValueId(v as u32)) != 1 {
            return None;
        }
        m.instrs.iter().position(|op| {
            matches!(op, ir::Op::Alu(AluOp::Ffma, s) if s[2].val.0 as usize == v
                && s[0].val.0 as usize != v && s[1].val == scale.val)
        })
    };
    let mut top = id;
    while let Some(u) = link_user(top) {
        top = u;
    }
    let mut terms = [(ir::Src::id(ir::ValueId(0)), 0u32); 4];
    let mut seen = [false; 4];
    let mut comps = [0u8; 4];
    let mut n = 0;
    let mut cur = top;
    let mut has_id = false;
    let vec = match scale_of(top) {
        Some(s) => s.val,
        None => return ChainAt::None,
    };
    loop {
        has_id |= cur == id;
        let (op, s) = match m.def(ir::ValueId(cur as u32)) {
            Some(ir::Op::Alu(op @ (AluOp::Fmul | AluOp::Ffma), s)) => (*op, *s),
            _ => return ChainAt::None,
        };
        let c = s[1].swizzle[0];
        if n == 4 || s[1].val != vec || s[1].swizzle.iter().any(|&x| x != c) || c > 3 || seen[c as usize] {
            return ChainAt::None;
        }
        let k = match vals.get(vec.0 as usize).map(|v| v[c as usize]) {
            Some(Val::Const(k)) if nir::plain(k) && k & !F32_NEG_ZERO != 0 && k != F32_MINUS_ONE => k,
            _ => return ChainAt::None,
        };
        seen[c as usize] = true;
        terms[c as usize] = (s[0], k);
        comps[n] = c;
        n += 1;
        if op == AluOp::Fmul {
            break;
        }
        cur = s[2].val.0 as usize;
    }
    /* innermost first: v.y, v.x, then v.z and v.w */
    const ORDER: [u8; 4] = [1, 0, 2, 3];
    if n < 2 || !(0..n).all(|k| comps[n - 1 - k] == ORDER[k]) {
        return ChainAt::None;
    }
    match (has_id, top == id) {
        (_, true) => ChainAt::Top(terms, n),
        (true, false) => ChainAt::Inner,
        (false, false) => ChainAt::None,
    }
}

/// [`const_mat_chain`] of a constant matrix: every column's lanes are
/// constants and the scales are lanes of one value that are not; each
/// term is the column and the scale's lane as a [`Val::Lane`] packed in a
/// `u32` (node in the low half, lane above).
pub(super) fn const_col_chain(m: &Module<'_>, vals: &[[Val; 4]], id: usize) -> ChainAt {
    let scale_of = |v: usize| match m.def(ir::ValueId(v as u32)) {
        Some(ir::Op::Alu(AluOp::Fmul | AluOp::Ffma, s)) => Some(s[1]),
        _ => None,
    };
    let link_user = |v: usize| -> Option<usize> {
        let scale = scale_of(v)?;
        if ir_uses(m, ir::ValueId(v as u32)) != 1 {
            return None;
        }
        m.instrs.iter().position(|op| {
            matches!(op, ir::Op::Alu(AluOp::Ffma, s) if s[2].val.0 as usize == v
                && s[0].val.0 as usize != v && s[1].val == scale.val)
        })
    };
    let mut top = id;
    while let Some(u) = link_user(top) {
        top = u;
    }
    let mut terms = [(ir::Src::id(ir::ValueId(0)), 0u32); 4];
    let mut seen = [false; 4];
    let mut comps = [0u8; 4];
    let mut n = 0;
    let mut cur = top;
    let mut has_id = false;
    let vec = match scale_of(top) {
        Some(s) => s.val,
        None => return ChainAt::None,
    };
    let konst = |col: ir::Src| {
        let w = width_of(m, col.val).min(4);
        vals.get(col.val.0 as usize).is_some_and(|v| {
            (0..w)
                .all(|i| matches!(v[col.swizzle[i] as usize & 3], Val::Const(k) if nir::plain(k) && k != F32_MINUS_ONE))
        })
    };
    loop {
        has_id |= cur == id;
        let (op, s) = match m.def(ir::ValueId(cur as u32)) {
            Some(ir::Op::Alu(op @ (AluOp::Fmul | AluOp::Ffma), s)) => (*op, *s),
            _ => return ChainAt::None,
        };
        let c = s[1].swizzle[0];
        if n == 4 || s[1].val != vec || s[1].swizzle.iter().any(|&x| x != c) || c > 3 || seen[c as usize] {
            return ChainAt::None;
        }
        let x = match vals.get(vec.0 as usize).map(|v| v[c as usize]) {
            Some(Val::Lane(node, lane)) => u32::from(node) | u32::from(lane) << 16,
            _ => return ChainAt::None,
        };
        if !konst(s[0]) {
            return ChainAt::None;
        }
        seen[c as usize] = true;
        terms[c as usize] = (s[0], x);
        comps[n] = c;
        n += 1;
        if op == AluOp::Fmul {
            break;
        }
        cur = s[2].val.0 as usize;
    }
    const ORDER: [u8; 4] = [1, 0, 2, 3];
    if n < 2 || !(0..n).all(|k| comps[n - 1 - k] == ORDER[k]) {
        return ChainAt::None;
    }
    match (has_id, top == id) {
        (_, true) => ChainAt::Top(terms, n),
        (true, false) => ChainAt::Inner,
        (false, false) => ChainAt::None,
    }
}

/// The front end's float `reflect(I, N)` (builtin_call.rs: `ffma(fmul(
/// fmul(N, I), -2.0), N, I)`, every value one lane and the products read
/// once): the lanes of `N` and `I`.
pub(super) fn float_reflect(m: &Module<'_>, a: AluOp, srcs: &[ir::Src; 3], vals: &[[Val; 4]]) -> Option<(Val, Val)> {
    let lane = |s: ir::Src| vals.get(s.val.0 as usize).map(|v| v[s.swizzle[0] as usize & 3]);
    if a != AluOp::Ffma || width_of(m, srcs[0].val) != 1 || ir_uses(m, srcs[0].val) != 1 {
        return None;
    }
    let Some(ir::Op::Alu(AluOp::Fmul, [d, k, _])) = m.def(srcs[0].val) else { return None };
    let two = matches!(m.def(k.val), Some(ir::Op::ConstF32(c)) if c.iter().all(|&b| b == F32_MINUS_TWO));
    if !two || width_of(m, d.val) != 1 || ir_uses(m, d.val) != 1 {
        return None;
    }
    let Some(ir::Op::Alu(AluOp::Fmul, [nd, id, _])) = m.def(d.val) else { return None };
    let (n, i) = (lane(srcs[1])?, lane(srcs[2])?);
    let ok = |v: Val| matches!(v, Val::Lane(..));
    (ok(n) && ok(i) && lane(*nd)? == n && lane(*id)? == i).then_some((n, i))
}

/// IR value `id` is one of the two products a [`float_reflect`] reads
/// (`N * I` or its `* -2.0`): made there, in Mesa's order, not here.
pub(super) fn reflect_inner(m: &Module<'_>, a: AluOp, id: usize, vals: &[[Val; 4]]) -> bool {
    let user = |v: usize| {
        m.instrs.iter().enumerate().find_map(|(u, op)| match op {
            ir::Op::Alu(b, s) if s[..b.arity()].iter().any(|x| x.val.0 as usize == v) => Some((u, *b, *s)),
            _ => None,
        })
    };
    if a != AluOp::Fmul {
        return false;
    }
    let mut at = id;
    for _ in 0..2 {
        match user(at) {
            Some((_, AluOp::Ffma, s)) if s[0].val.0 as usize == at => {
                return float_reflect(m, AluOp::Ffma, &s, vals).is_some();
            }
            Some((u, AluOp::Fmul, _)) => at = u,
            _ => return false,
        }
    }
    false
}
