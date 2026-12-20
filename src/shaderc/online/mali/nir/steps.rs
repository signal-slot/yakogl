// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The steps of a program ([`vs_steps`]): kept and flattened `if`s.

use super::*;

/// How deep the vertex walk nests `if`s ([`vs_side`]): ideas vs 51b2's
/// inlined `unitvec` is three.
pub(super) const VS_IF_DEPTH: usize = 4;

/// The value of an `if`'s condition that is a boolean constant: GLSL's
/// `if (false)` and `if (true)`, which Mesa's GLSL optimizer removes
/// before NIR (`opt_if_simplification.cpp`: the taken side replaces the
/// `if`), so `nir_opt_peephole_select` never sees it
/// (deqp_ctrlflow_vs_nested's `if (false)` under an `if` of a compare,
/// byte-equal).
pub(super) fn vs_const_cond(m: &Module<'_>, cond: ir::Src) -> Option<bool> {
    ir_const_lane(m, cond.val, usize::from(cond.swizzle[0] & 3), 0).map(|c| c != 0)
}

/// Lane `l` of IR value `v` when it is a constant expression of ints,
/// bools and fp32 sums and products: a constant, a `ball` / `bany` of
/// constant lanes, or an operation [`fold_f32`] or [`fold_int`] folds on
/// constant lanes
/// (deqp_constrnd_int_bits_vs's `const bool l = int(1) * 1 ==
/// int(int(1.0))`, which Mesa's GLSL front end makes a constant). `None`
/// for anything else.
pub(in super::super) fn ir_const_lane(m: &Module<'_>, v: ir::ValueId, l: usize, depth: u32) -> Option<u32> {
    match m.def(v)? {
        IrOp::ConstF32(c) => c.get(l).copied(),
        IrOp::ConstI32(c) => c.get(l).map(|&x| x as u32),
        IrOp::ConstBool(c) => c.get(l).map(|&b| if b { u32::MAX } else { 0 }),
        /* a local whose lane is stored once in the stage (a global
         * `const`, which the front end stores at the top of `main`, and a
         * constructor's temporary, one store per lane: .37's `vec2(3.0,
         * l)`): the stored lane */
        &IrOp::LoadLocal { local, index: None, .. } if depth < 16 => {
            let mut stores = m.instrs.iter().filter_map(|op| match op {
                IrOp::StoreLocal { local: s, index, src, write_mask }
                    if *s == local && (index.is_some() || write_mask & (1 << l) != 0) =>
                {
                    Some((*index, *src, *write_mask))
                }
                _ => None,
            });
            match (stores.next(), stores.next()) {
                (Some((None, src, mask)), None) if mask & (1 << l) != 0 => {
                    ir_const_lane(m, src.val, usize::from(src.swizzle[l] & 3), depth + 1)
                }
                _ => None,
            }
        }
        /* GLSL's vector `==` / `!=` and `all` / `any`: the reduction of
         * all four lanes of its source, the spare ones repeating the last
         * real lane (lower.rs `compare_vector`); conditionals.fragment.37's
         * `const bool e = vec3(..).zx == vec2(3.0, l) - vec2(-0.75, 6)` */
        &IrOp::Alu(a @ (AluOp::Ball | AluOp::Bany), s) if depth < 16 => {
            let all = a == AluOp::Ball;
            let mut acc = all;
            for k in 0..4 {
                let b = ir_const_lane(m, s[0].val, usize::from(s[0].swizzle[k] & 3), depth + 1)? != 0;
                acc = if all { acc && b } else { acc || b };
            }
            Some(if acc { u32::MAX } else { 0 })
        }
        &IrOp::Alu(a, s) if depth < 16 => {
            let n = super::super::nir_fs::ir_arity(a);
            if n > 2 {
                return None;
            }
            let mut x = [Val::Undef; 2];
            for (i, xi) in x.iter_mut().enumerate().take(n) {
                let lane = usize::from(s[i].swizzle[l] & 3);
                *xi = Val::Const(ir_const_lane(m, s[i].val, lane, depth + 1)?);
            }
            /* GLSL folds an expression whose operands are whole constants
             * (`ir_constant_expression.cpp`), not a lane of a vector that
             * is not one: route_if_condition's `(vec4(w.x, 2.0, 1.0, 1.0)
             * * vec4(2.0, 3.0, 1.0, 1.0)).y > 6.5` stays an `if` at Mesa's
             * link, `w` stored */
            if matches!(a, AluOp::Fadd | AluOp::Fmul | AluOp::Fneg | AluOp::Fne) {
                return if ir_const_whole(m, v, depth) { fold_f32(a, x[0], x[1]) } else { None };
            }
            match fold_int(a, x[0], x[1])? {
                Val::Const(c) => Some(c),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The fp32 `fadd`, `fmul`, `fneg` and `fne` of the constant lanes `x` and `y`
/// (the IR has no `fsub`: GLSL's `a - b` is `fadd(a, fneg(b))`), rounded to
/// nearest even as IEEE 754 single precision. GLSL's front end folds a
/// constant expression so (`ir_constant_expression.cpp`, C `float`
/// arithmetic, whatever the declared precision), before NIR and before the
/// link: conditionals.fragment.37's and .75's `const bool i =
/// float(-1.25) * float(-1.75) <= float(-1) - float(-3) + 0.001` is the
/// constant `false`, its `if (i)` is gone and the varyings only its side
/// reads are dead (issue #11309). Only of whole constants
/// ([`ir_const_whole`]). `None` for any other operation or operand.
pub(super) fn fold_f32(a: AluOp, x: Val, y: Val) -> Option<u32> {
    let (Val::Const(p), q) = (x, y) else { return None };
    let f = f32::from_bits;
    match (a, q) {
        (AluOp::Fneg, _) => Some(p ^ 0x8000_0000),
        (AluOp::Fadd, Val::Const(q)) => Some((f(p) + f(q)).to_bits()),
        (AluOp::Fmul, Val::Const(q)) => Some((f(p) * f(q)).to_bits()),
        /* the compare `fold_int` leaves out (`Flt`, `Fle` and `Feq` are
         * its own) */
        (AluOp::Fne, Val::Const(q)) => Some(if f(p) != f(q) { u32::MAX } else { 0 }),
        _ => None,
    }
}

/// Whether every lane of IR value `v` is a constant GLSL's front end makes
/// (`ir_constant_expression.cpp`): a constant, an operation of such
/// values, or a local each of whose read lanes is stored once, by such a
/// value (a `const` global, a constructor's temporary). The gate of
/// [`fold_f32`] in [`ir_const_lane`].
pub(super) fn ir_const_whole(m: &Module<'_>, v: ir::ValueId, depth: u32) -> bool {
    if depth >= 16 {
        return false;
    }
    match m.def(v) {
        Some(IrOp::ConstF32(_) | IrOp::ConstI32(_) | IrOp::ConstBool(_)) => true,
        Some(&IrOp::LoadLocal { local, index: None, comps }) => {
            let want = (1u8 << comps.min(4)) - 1;
            let mut seen = 0u8;
            for op in m.instrs {
                if let &IrOp::StoreLocal { local: s, index, src, write_mask } = op {
                    if s != local {
                        continue;
                    }
                    if index.is_some() || write_mask & seen & want != 0 {
                        return false;
                    }
                    if write_mask & want != 0 && !ir_const_whole(m, src.val, depth + 1) {
                        return false;
                    }
                    seen |= write_mask;
                }
            }
            seen & want == want
        }
        Some(&IrOp::Alu(a, s)) => {
            let n = super::super::nir_fs::ir_arity(a);
            n <= 3 && s[..n].iter().all(|x| ir_const_whole(m, x.val, depth + 1))
        }
        _ => false,
    }
}

/// Whether side `r` holds an `if` whose condition is not a constant
/// ([`vs_const_cond`]), also under the taken side of a constant one.
pub(super) fn vs_kept_if(m: &Module<'_>, r: ir::Range) -> bool {
    m.nodes_of(r).iter().any(|nd| match *nd {
        IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
            Some(t) => vs_kept_if(m, if t { then_ } else { else_ }),
            None => true,
        },
        _ => false,
    })
}

/// The steps of one side of a flattened vertex `if` ([`vs_steps`]), or
/// its refusal. A side of straight code holds at most [`PEEPHOLE_LIMIT`]
/// operations, counted as the IR's ALU instructions: a side the GL front
/// end's call ([`PEEPHOLE_LIMIT_GL`]) keeps is flattened by bifrost's
/// second `nir_opt_peephole_select` (bifrost_nir.c:234;
/// deqp_ctrlres_vs_side_over_limit, conditionals.combined.30). A side
/// holding an `if` (the early returns of an inlined function, ideas vs
/// 51b2's `unitvec`:
/// docs/notes/mali-control-flow.md) is counted by the walk instead, on the
/// sides its folded conditions leave ([`VsIf`]); its `if`s nest at most
/// [`VS_IF_DEPTH`] deep. An `if` of a constant condition is its taken
/// side ([`vs_const_cond`]).
pub(super) fn vs_side(m: &Module<'_>, r: ir::Range, depth: usize) -> Result<usize, MaliError> {
    let kept = vs_kept_if(m, r);
    if kept && depth >= VS_IF_DEPTH {
        return Err(MaliError::ControlFlow);
    }
    vs_side_at(m, r, &mut 0, Some((!kept, depth)))
}

/// Whether vertex shader `m` holds a shape whose fold outside control flow
/// differs from Mesa's, so that a side over [`PEEPHOLE_LIMIT_GL`]
/// ([`vs_if_over_gl`]) stays refused, as before bifrost's limit was taken
/// ([`build`]): flattened, such a program compiles with other words than
/// Mesa's (route.sh compare rule 2). Each shape comes off with the fold it
/// waits for. `log2(exp2(x))` and the compare of `(x + c0) + c1` with a
/// constant are Mesa's now ([`vs_fold_exp_log`], [`vs_fold_cmp`]); the
/// programs they refused that still differ do so at the next shape, each
/// measured on its reference:
///
/// - `frcp` of an `fexp2` lane (`atan`'s `1 / |y|` of `vec4(.., exp2(f *
///   e), ..)`), which Mesa makes `fexp2(fneg(a))` (nir_opt_algebraic.py:1890,
///   two `FMA_RSCALE`) and the walk a `FRCP.f32` of the `FEXP`
///   (all_features.vertex.13, deqp_negzero_mainbuiltin_vs): read through a
///   local or an `fabs`; an `frcp` of the `fexp2` value itself is Mesa's
///   ([`vs_fold_rcp_exp`], all_features.vertex.55's `atan(exp2(..))`);
/// - `fsqrt` of a vector of two or more computed lanes, which Mesa lowers on
///   the vector (`lower_fsqrt` before `nir_lower_alu_width`: every lane's
///   `FRSQ`, then every lane's `FRCP`) and the walk lane by lane
///   (all_features.vertex.45's `sqrt(sqrt(log2(exp(a))))`);
/// - a product with a constant of a folded `log2`/`exp2` pair whose
///   operand is a product with a constant of a vector with constant and
///   computed lanes: Mesa reassociates the constants on the vector
///   (`fmul(fmul(a, #b), #c)`), so a constant lane is `x * (b * c)`, where
///   the walk folds it `(x * b) * c` (all_features.vertex.76's `log(exp2(..))`
///   of `log(vec4(12.875, z, y, x))`: 0x3F5F0AA7, the walk's 0x3F5F0AA8);
/// - a float compare of `(x + c0) + c1` with a constant: the compare is
///   Mesa's, but the one program with it that is refused here,
///   all_features.vertex.90, then differs in the order of its flattened
///   side (the vector constructors of `vec4(t + e, ..) * vec4(.., t -
///   log(s), ..)`, `s` assigned before: Mesa computes `t + e` first). Its
///   arm stays until that order is Mesa's; all_features.vertex.7, with the
///   same compare, waits on it too.
pub(super) fn vs_fold_differs(m: &Module<'_>) -> bool {
    /* the operand `x` of a sum `x + c` with one constant operand */
    let sum_of_const = |v: ir::ValueId| match m.def(v) {
        Some(&IrOp::Alu(AluOp::Fadd, s)) => match (ir_const_whole(m, s[0].val, 0), ir_const_whole(m, s[1].val, 0)) {
            (true, false) => Some(s[1].val),
            (false, true) => Some(s[0].val),
            _ => None,
        },
        _ => None,
    };
    let twice = |v: ir::ValueId| sum_of_const(v).and_then(sum_of_const).is_some();
    /* lane `l` of `v` read through a local stored once (a constructor's
     * temporary, [`ir_const_lane`]'s rule) and an `fabs` */
    fn traced(m: &Module<'_>, v: ir::ValueId, l: usize, depth: u32) -> (ir::ValueId, usize) {
        match m.def(v) {
            Some(&IrOp::LoadLocal { local, index: None, .. }) if depth < 16 => {
                let mut stores = m.instrs.iter().filter_map(|op| match op {
                    IrOp::StoreLocal { local: s, index, src, write_mask }
                        if *s == local && (index.is_some() || write_mask & (1 << l) != 0) =>
                    {
                        Some((*index, *src, *write_mask))
                    }
                    _ => None,
                });
                match (stores.next(), stores.next()) {
                    (Some((None, src, mask)), None) if mask & (1 << l) != 0 => {
                        traced(m, src.val, usize::from(src.swizzle[l] & 3), depth + 1)
                    }
                    _ => (v, l),
                }
            }
            Some(&IrOp::Alu(AluOp::Fabs, s)) if depth < 16 => {
                traced(m, s[0].val, usize::from(s[0].swizzle[l] & 3), depth + 1)
            }
            _ => (v, l),
        }
    }
    let comps = |v: ir::ValueId| usize::from(m.comps_of(v)).clamp(1, 4);
    /* the operand of a folded `log2`/`exp2` pair, or `v` */
    let unfolded = |v: ir::ValueId| match m.def(v) {
        Some(&IrOp::Alu(AluOp::Flog2, s)) => match m.def(s[0].val) {
            Some(&IrOp::Alu(AluOp::Fexp2, e)) => Some(e[0].val),
            _ => None,
        },
        Some(&IrOp::Alu(AluOp::Fexp2, s)) => match m.def(s[0].val) {
            Some(&IrOp::Alu(AluOp::Flog2, e)) => Some(e[0].val),
            _ => None,
        },
        _ => None,
    };
    let const_product = |v: ir::ValueId| match m.def(v) {
        Some(&IrOp::Alu(AluOp::Fmul, s)) => match (ir_const_whole(m, s[0].val, 0), ir_const_whole(m, s[1].val, 0)) {
            (true, false) => Some(s[1]),
            (false, true) => Some(s[0]),
            _ => None,
        },
        _ => None,
    };
    /* lane `l` of `v` is a constant, or a one-operand operation of one
     * (the walk folds it per lane: `log(vec4(12.875, z, y, x))`) */
    fn from_const(m: &Module<'_>, v: ir::ValueId, l: usize, depth: u32) -> bool {
        if ir_const_lane(m, v, l, 0).is_some() {
            return true;
        }
        match m.def(v) {
            Some(&IrOp::Alu(a, s)) if depth < 16 && super::super::nir_fs::ir_arity(a) == 1 => {
                from_const(m, s[0].val, usize::from(s[0].swizzle[l] & 3), depth + 1)
            }
            _ => false,
        }
    }
    let mixed = |x: ir::Src| {
        let n = comps(x.val);
        let k = (0..n).filter(|&i| from_const(m, x.val, usize::from(x.swizzle[i] & 3), 0)).count();
        k > 0 && k < n
    };
    m.instrs.iter().enumerate().any(|(id, op)| match *op {
        IrOp::Alu(AluOp::Flt | AluOp::Fle, s) => {
            (twice(s[0].val) && ir_const_whole(m, s[1].val, 0)) || (twice(s[1].val) && ir_const_whole(m, s[0].val, 0))
        }
        IrOp::Alu(AluOp::Frcp, s) => {
            rcp_of_exp(m, ir::ValueId(id as u32), s[0]).is_none()
                && (0..comps(s[0].val)).any(|i| {
                    let (v, _) = traced(m, s[0].val, usize::from(s[0].swizzle[i] & 3), 0);
                    matches!(m.def(v), Some(IrOp::Alu(AluOp::Fexp2, _)))
                })
        }
        IrOp::Alu(AluOp::Fsqrt, s) => {
            /* of a folded pair, or of an `fsqrt` of one, of two or more
             * computed components (the walk's width of the site, walk.rs) */
            let x = match m.def(s[0].val) {
                Some(&IrOp::Alu(AluOp::Fsqrt, e)) => e[0],
                _ => s[0],
            };
            let n = comps(ir::ValueId(id as u32));
            unfolded(x.val).is_some() && {
                let mut seen = 0u8;
                for i in 0..n {
                    let c = x.swizzle[i] & 3;
                    if ir_const_lane(m, x.val, usize::from(c), 0).is_none() {
                        seen |= 1 << c;
                    }
                }
                seen.count_ones() > 1
            }
        }
        IrOp::Alu(AluOp::Fmul, s) => {
            let inner = match (ir_const_whole(m, s[0].val, 0), ir_const_whole(m, s[1].val, 0)) {
                (true, false) => s[1].val,
                (false, true) => s[0].val,
                _ => return false,
            };
            unfolded(inner).and_then(const_product).is_some_and(mixed)
        }
        _ => false,
    })
}

/// Mesa's exponential identities, nir_opt_algebraic.py:1867-1868:
/// `flog2(fexp2(a))` and `fexp2(flog2(a))` are `fcanonicalize(a)`, which
/// is `a` for bifrost (no fp32 denormal flush, :162). The site's lanes are
/// the inner operand's, read through both swizzles; the inner operation's
/// own lanes are then read by nothing else in this site and go with the
/// walk's dead code. Ok(false): not such a pair, the walk builds the site.
/// GLSL's `log2(exp(a))` is `flog2(fexp2(a * log2 e))`, so the fold leaves
/// the product (all_features.vertex.45).
pub(super) fn vs_fold_exp_log(m: &Module<'_>, w: &Walk<'_>, at: &AluSite, out: &mut [Val; 4]) -> bool {
    let inner = match (at.a, m.def(at.s[0].val)) {
        (AluOp::Flog2, Some(&IrOp::Alu(AluOp::Fexp2, e))) | (AluOp::Fexp2, Some(&IrOp::Alu(AluOp::Flog2, e))) => e[0],
        _ => return false,
    };
    for (i, o) in out.iter_mut().enumerate().take(at.width.max(1)) {
        let c = inner.swizzle[at.s[0].swizzle[i] as usize & 3];
        *o = lane(w, ir::Src { val: inner.val, swizzle: [c; 4] }, 0);
    }
    true
}

/// The operand `a` of `frcp(fexp2(a))`, the `frcp` value `id` of source
/// `s`, where [`vs_fold_rcp_exp`] takes it: the `fexp2` is the source
/// itself (no local or `fabs` between) and both are highp (a mediump one is
/// lower_precision's 16-bit pair, which this fp32 form does not build).
fn rcp_of_exp(m: &Module<'_>, id: ir::ValueId, s: ir::Src) -> Option<ir::Src> {
    match m.def(s.val) {
        Some(&IrOp::Alu(AluOp::Fexp2, e)) if m.prec_of(id) == Prec::High && m.prec_of(s.val) == Prec::High => {
            Some(e[0])
        }
        _ => None,
    }
}

/// Mesa's `('frcp(contract)', ('fexp2', a))` is `('fexp2', ('fneg', a))`
/// (nir_opt_algebraic.py:1890): each lane is the `fexp2` of the negated
/// lane of `a` (`atan`'s `frcp` of its operand, all_features.vertex.55's
/// `atan(exp2(..))`: `FMA_RSCALE.f32 r, a.neg, ..` beside the `fexp2`'s
/// own, no `FRCP`). Not in an invariant output's exact tree (the rule is
/// `contract`). Ok(false): not such an `frcp` ([`rcp_of_exp`]), the walk
/// builds the site.
pub(super) fn vs_fold_rcp_exp(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    at: &AluSite,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    if at.a != AluOp::Frcp || vs.exact_build {
        return Ok(false);
    }
    let Some(inner) = rcp_of_exp(m, at.id, at.s[0]) else { return Ok(false) };
    for (i, o) in out.iter_mut().enumerate().take(at.width.max(1)) {
        let c = inner.swizzle[at.s[0].swizzle[i] as usize & 3];
        let x = lane(w, ir::Src { val: inner.val, swizzle: [c; 4] }, 0);
        if x == Val::Undef {
            *o = Val::Undef;
            continue;
        }
        /* a constant lane is NIR's fold of `fexp2(-c)` (the vector is not
         * constant, so the rule comes first; vertex.55's `d`; NIR's `exp2`
         * fold is the GLSL folder's, `mesa_fold::fold_nir`); a result
         * that is not zero or a normal float has no reference, as in
         * the walk's own fold of a constant `exp2` */
        if let Val::Const(c) = x {
            let r = crate::shaderc::online::mesa_fold::fold_glsl(
                crate::shaderc::online::mesa_fold::Libm::Exp2,
                -f32::from_bits(c),
                0.0,
            )
            .to_bits();
            if !plain(r) {
                return Err(MaliError::ConstantFold);
            }
            vs.note_user(Prod::Folded);
            *o = Val::Const(r);
            continue;
        }
        let x = vs_widen(vs, x)?;
        let n = vs.alu(Alu::Fneg, x, Val::Undef, Val::Undef)?;
        *o = vs.alu(Alu::Fexp2, n, Val::Undef, Val::Undef)?;
    }
    Ok(true)
}

/// Mesa's compare of a sum with a constant, nir_opt_algebraic.py:866-871:
/// `flt`, `fge`, `feq`, `fneu` of `~fadd(is_used_once)(a, #b)` and a
/// constant `#c` (either side, both finite) is the compare of `a` with `c +
/// -b`, folded. The rule runs again on its own result, so `(x + c0) + c1`
/// against `c2` compares `x` with `(c2 - c1) - c0` (all_features.vertex.90:
/// `(5.25 - b) + 0.001 >= -2.25` is `b <= 7.501`, `FCMP_OR.f32.ge` of the
/// one FAU constant). The sums are IR values read by this compare alone
/// and of whole constants ([`ir_const_whole`]), so every lane peels the
/// same sums; not in an invariant output's exact tree (the rule is
/// inexact), nor of a mediump operand (lower_precision makes the sum fp16,
/// which this fp32 form does not build). The compare lanes are those the
/// walk builds for the IR's compare (alu32/int.rs): GLSL's `<=` is `fge`
/// with its sources swapped. Ok(false): no sum peeled, the walk builds the
/// site.
pub(super) fn vs_fold_cmp(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    at: &AluSite,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let cmp = match at.a {
        AluOp::Flt => Cmpf::Lt,
        AluOp::Fle => Cmpf::Ge,
        AluOp::Feq => Cmpf::Eq,
        AluOp::Fne => Cmpf::Ne,
        _ => return Ok(false),
    };
    if vs.exact_build {
        return Ok(false);
    }
    /* the side of the sum and that of the constant */
    let (k, mut x) = match (ir_const_whole(m, at.s[0].val, 0), ir_const_whole(m, at.s[1].val, 0)) {
        (false, true) => (1, at.s[0]),
        (true, false) => (0, at.s[1]),
        _ => return Ok(false),
    };
    let once = |v: ir::ValueId| {
        let mut n = 0;
        for op in m.instrs.iter() {
            op.for_each_src(|s| n += usize::from(s.val == v));
        }
        n == 1
    };
    let finite = |c: u32| f32::from_bits(c).is_finite();
    let medium = |v: ir::ValueId| vs_class_of(vs, m, v).map(|p| p == Prec::Medium);
    if medium(at.s[0].val)? || medium(at.s[1].val)? {
        return Ok(false);
    }
    let lanes = at.width.max(1);
    let mut c = [0u32; 4];
    for (i, ci) in c.iter_mut().enumerate().take(lanes) {
        let s = at.s[k];
        match ir_const_lane(m, s.val, usize::from(s.swizzle[i] & 3), 0) {
            Some(v) if finite(v) => *ci = v,
            _ => return Ok(false),
        }
    }
    let mut peeled = false;
    /* each lane's component of `x` */
    let mut comp = [0u8; 4];
    for (i, ci) in comp.iter_mut().enumerate().take(lanes) {
        *ci = x.swizzle[i] & 3;
    }
    while let Some(&IrOp::Alu(AluOp::Fadd, e)) = m.def(x.val) {
        if !once(x.val) || medium(x.val)? {
            break;
        }
        let j = match (ir_const_whole(m, e[0].val, 0), ir_const_whole(m, e[1].val, 0)) {
            (true, false) => 0,
            (false, true) => 1,
            _ => break,
        };
        let mut next = c;
        let mut ok = true;
        for i in 0..lanes {
            let b = ir_const_lane(m, e[j].val, usize::from(e[j].swizzle[comp[i] as usize] & 3), 0);
            match b
                .filter(|&b| finite(b))
                .and_then(|b| fold_f32(AluOp::Fadd, Val::Const(c[i]), Val::Const(b ^ F32_NEG_ZERO)))
            {
                Some(r) => next[i] = r,
                _ => ok = false,
            }
        }
        if !ok {
            break;
        }
        c = next;
        for ci in comp.iter_mut().take(lanes) {
            *ci = e[1 - j].swizzle[*ci as usize] & 3;
        }
        x = ir::Src { val: e[1 - j].val, swizzle: x.swizzle };
        peeled = true;
    }
    if !peeled {
        return Ok(false);
    }
    /* then the compare of an `fneg` with a constant is that of the value
     * with the negated constant, the sides swapped (:765-770; vertex.90's
     * `5.25 - b` is `fadd(5.25, fneg(b))`) */
    let mut k = k;
    if let Some(&IrOp::Alu(AluOp::Fneg, e)) = m.def(x.val) {
        if !medium(x.val)? {
            for i in 0..lanes {
                c[i] ^= F32_NEG_ZERO;
                comp[i] = e[0].swizzle[comp[i] as usize] & 3;
            }
            x = ir::Src { val: e[0].val, swizzle: x.swizzle };
            k = 1 - k;
        }
    }
    for i in 0..lanes {
        let v = lane(w, ir::Src { val: x.val, swizzle: [comp[i]; 4] }, 0);
        if v == Val::Undef {
            out[i] = Val::Undef;
            continue;
        }
        let v = vs_widen(vs, v)?;
        let (p, q) = if k == 1 { (v, Val::Const(c[i])) } else { (Val::Const(c[i]), v) };
        out[i] = match at.a {
            AluOp::Fle => vs.alu(Alu::Fcmp(cmp), q, p, Val::Undef)?,
            _ => vs.alu(Alu::Fcmp(cmp), p, q, Val::Undef)?,
        };
    }
    Ok(true)
}

/// The ALU instructions of side `r`, those of its `if`s' taken sides
/// ([`vs_const_cond`]) or both sides included.
fn vs_side_alu(m: &Module<'_>, r: ir::Range) -> u32 {
    m.nodes_of(r)
        .iter()
        .map(|nd| match *nd {
            IrNode::Instr(id) => u32::from(matches!(m.instr(id), Some(IrOp::Alu(..)))),
            IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
                Some(t) => vs_side_alu(m, if t { then_ } else { else_ }),
                None => vs_side_alu(m, then_) + vs_side_alu(m, else_),
            },
            IrNode::Loop { body, .. } => vs_side_alu(m, body),
            _ => 0,
        })
        .sum()
}

/// Whether range `r` holds an `if` of a condition that is no IR constant
/// with a side of more than [`PEEPHOLE_LIMIT_GL`] ALU instructions, one
/// the front end's `nir_opt_peephole_select` keeps and bifrost's flattens
/// ([`vs_side_at`]), or which the walk folds: [`build`]'s refusals of
/// [`vs_fold_differs`] and [`Nir::dead_cf_const`].
pub(super) fn vs_if_over_gl(m: &Module<'_>, r: ir::Range) -> bool {
    m.nodes_of(r).iter().any(|nd| match *nd {
        IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
            Some(t) => vs_if_over_gl(m, if t { then_ } else { else_ }),
            None => {
                vs_side_alu(m, then_) > PEEPHOLE_LIMIT_GL
                    || vs_side_alu(m, else_) > PEEPHOLE_LIMIT_GL
                    || vs_if_over_gl(m, then_)
                    || vs_if_over_gl(m, else_)
            }
        },
        IrNode::Loop { body, .. } => vs_if_over_gl(m, body),
        _ => false,
    })
}

/// The steps of side `r` ([`vs_side`]). `side` is `Some((cap, depth))`
/// for a side of a flattened `if` at `depth`: a look-up refuses, and with
/// `cap` so do more than [`PEEPHOLE_LIMIT`] ALU instructions (counted
/// in `alu`), as `nir_opt_peephole_select` keeps such an `if`. `None` is
/// the taken side of a top-level `if` of a constant condition, which is
/// no `if` in Mesa's NIR: only control flow refuses there.
pub(super) fn vs_side_at(
    m: &Module<'_>,
    r: ir::Range,
    alu: &mut u32,
    side: Option<(bool, usize)>,
) -> Result<usize, MaliError> {
    let mut n = 0;
    for nd in m.nodes_of(r) {
        match *nd {
            IrNode::Instr(id) => {
                match (m.instr(id), side) {
                    (Some(IrOp::Tex { .. } | IrOp::TexSize { .. } | IrOp::LoadUniformIdx { .. }), Some(_)) => {
                        return Err(MaliError::ControlFlow)
                    }
                    (Some(IrOp::Alu(..)), Some((true, _))) if *alu == PEEPHOLE_LIMIT => {
                        return Err(MaliError::ControlFlow)
                    }
                    (Some(IrOp::Alu(..)), _) => *alu += 1,
                    _ => {}
                }
                n += 1;
            }
            IrNode::If { cond, then_, else_ } => match (vs_const_cond(m, cond), side) {
                (Some(t), _) => n += vs_side_at(m, if t { then_ } else { else_ }, alu, side)?,
                (None, Some((_, depth))) => n += vs_side(m, then_, depth + 1)? + vs_side(m, else_, depth + 1)? + 3,
                (None, None) => return Err(MaliError::ControlFlow),
            },
            IrNode::Loop { .. } => return Err(MaliError::LoopVertex),
            _ => return Err(MaliError::ControlFlow),
        }
    }
    Ok(n)
}

/// The steps of a side [`vs_side`] took, put at `steps[*k..]`: the taken
/// side of an `if` of a constant condition inline, another `if` as its
/// [`Step::If`], [`Step::Else`] and [`Step::EndIf`].
pub(super) fn vs_put_side(m: &Module<'_>, r: ir::Range, steps: &mut [Step], k: &mut usize) {
    for nd in m.nodes_of(r) {
        match *nd {
            IrNode::Instr(id) => {
                steps[*k] = Step::Instr(id);
                *k += 1;
            }
            IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
                Some(t) => vs_put_side(m, if t { then_ } else { else_ }, steps, k),
                None => {
                    steps[*k] = Step::If(cond);
                    *k += 1;
                    vs_put_side(m, then_, steps, k);
                    steps[*k] = Step::Else;
                    *k += 1;
                    vs_put_side(m, else_, steps, k);
                    steps[*k] = Step::EndIf;
                    *k += 1;
                }
            },
            _ => {}
        }
    }
}

/// The vertex shader's body as [`Step`]s. An `if` is flattened when each
/// side is straight code without a look-up, or holds `if`s of the same
/// kind ([`vs_side`]): `nir_opt_peephole_select` turns it into selects,
/// vsarith_188_predif: docs/notes/mali-vs-abs-if.md; one whose condition
/// folds in the walk is the side it picks (`nir_opt_dead_cf`), and one of
/// a constant condition is its taken side, inline ([`vs_const_cond`]). A
/// loop, a jump, a look-up or more than [`PEEPHOLE_LIMIT`] operations
/// under it stays refused, at the `if`'s place in the walk (an earlier
/// refusal comes first).
pub(super) fn vs_steps<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s mut [Step], MaliError> {
    let nodes = m.nodes_of(m.body);
    let flat = |then_: ir::Range, else_: ir::Range| -> Result<usize, MaliError> {
        Ok(vs_side(m, then_, 1)? + vs_side(m, else_, 1)?)
    };
    /* the taken side of a top-level `if` of a constant condition */
    let taken = |cond: ir::Src, then_: ir::Range, else_: ir::Range| {
        vs_const_cond(m, cond).map(|t| if t { then_ } else { else_ })
    };
    let mut n = 0;
    for (j, nd) in nodes.iter().enumerate() {
        n += match *nd {
            IrNode::If { cond, then_, else_ } if taken(cond, then_, else_).is_some() => {
                let r = taken(cond, then_, else_).unwrap_or(then_);
                vs_side_at(m, r, &mut 0, None).map_or(1, |k| k.max(1))
            }
            IrNode::If { then_, else_, .. } => flat(then_, else_).map_or(1, |k| k + 3),
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => 0,
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                vs_loop_steps(m, vs_shape_body(m, body).unwrap_or(body))
            }
            IrNode::Loop { body, .. } => {
                let mut c = 0;
                vs_put_jloop(m, &nodes[..j], body, &mut [], &mut c);
                c
            }
            _ => 1,
        };
    }
    let steps = scratch.alloc_filled(n, Step::Else).map_err(|_| MaliError::OutOfScratch)?;
    let mut k = 0;
    macro_rules! put {
        ($s:expr) => {{
            steps[k] = $s;
            k += 1;
        }};
    }
    for (j, nd) in nodes.iter().enumerate() {
        match *nd {
            IrNode::Instr(id) => put!(Step::Instr(id)),
            IrNode::Return if j + 1 == nodes.len() => {}
            /* a counted or uniform-bounded `for` ([`vs_loop_shape`]) */
            /* a loop with no effect is removed ([`vs_dead_loop`]) */
            IrNode::Loop { body, .. } if vs_dead_loop(m, body) => {}
            IrNode::Loop { body, .. } if vs_shape_body(m, body).is_some() => {
                put_loop(m, vs_shape_body(m, body).unwrap_or(body), steps, &mut k)
            }
            /* any other loop is unrolled with its jumps ([`vs_put_jloop`]);
             * one Mesa keeps is refused there or in the walk
             * (intloop_loop_nested_vs: Mesa keeps the loops as blocks) */
            IrNode::Loop { body, .. } => vs_put_jloop(m, &nodes[..j], body, steps, &mut k),
            /* an `if` of a constant condition is its taken side, inline
             * ([`vs_const_cond`]): no select and no peephole limit */
            IrNode::If { cond, then_, else_ } if taken(cond, then_, else_).is_some() => {
                let r = taken(cond, then_, else_).unwrap_or(then_);
                match vs_side_at(m, r, &mut 0, None) {
                    Ok(_) => vs_put_side(m, r, steps, &mut k),
                    Err(e) => put!(Step::Refuse(e)),
                }
            }
            IrNode::If { then_, else_, .. } if flat(then_, else_).is_err() => {
                put!(Step::Refuse(flat(then_, else_).err().unwrap_or(MaliError::ControlFlow)))
            }
            IrNode::If { cond, then_, else_ } => {
                put!(Step::If(cond));
                vs_put_side(m, then_, steps, &mut k);
                put!(Step::Else);
                vs_put_side(m, else_, steps, &mut k);
                put!(Step::EndIf);
            }
            _ => put!(Step::Refuse(MaliError::ControlFlow)),
        }
    }
    Ok(&mut steps[..k])
}
