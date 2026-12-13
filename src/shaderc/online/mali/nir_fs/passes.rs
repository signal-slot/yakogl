// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The passes over the walk's nodes before the layout.

use super::*;

/// `op(bcsel(a, #b, c), #d)` is `bcsel(a, op(b, d), op(c, d))` for `op` an
/// `fadd` or `fmul`, the operation's operands either way round (both
/// commute), the select read once (nir_opt_algebraic.py:3429-3433, the `1 +
/// mix(0, a - 1, cond)` rules): on the 16-bit selects of a mediump shader's
/// compare mask, a constant first and a computed fp16 lane second, which
/// the walk makes of
/// `refract`'s `k < 0.0 ? 0.0 : eta * I - ..` (builtin_call.rs). A chain
/// of such operations moves into the select one at a time:
/// gm2_nbshrf_6's `refract(..) * 0.5 + 0.5` is `bcsel(k < 0, 0.5, ffma(r,
/// 0.5, 0.5))`, `MUX.v2i16 r0, r0^, 0x38000000.h11, r2.h00` after the
/// multiply-add (gm2_nbshrf_6.expect.json; docs/notes/mali-fs-refract.md).
/// The select's node becomes the operation on its computed side and the
/// operation's node the select, so the order of the nodes holds; the
/// constant side is folded at fp16 ([`fold_const16`]), and a fold that
/// does not hold leaves the shape as it is.
pub(super) fn bcsel_const_ops(f: &mut Fs<'_>) {
    if f.prec.highp {
        return;
    }
    let mut moved = false;
    for k in 0..f.nir.n {
        if f.live[k / 64] >> (k % 64) & 1 == 0 {
            continue;
        }
        let NirNode { kind: Kind::Alu(op @ (Alu::Fadd | Alu::Fmul)), bits: 16, width: 1, src: [x, y, _] } =
            f.nir.nodes[k]
        else {
            continue;
        };
        let (sel, d, sel_first) = match (x, y) {
            (Val::Lane(j, 0), Val::Const(d)) => (j, d, true),
            (Val::Const(d), Val::Lane(j, 0)) => (j, d, false),
            _ => continue,
        };
        let NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, src: [c, t, e] } = f.nir.nodes[sel as usize]
        else {
            continue;
        };
        if !f.mask16(c) || !f.used_once(Val::Lane(sel, 0)) {
            continue;
        }
        /* the rule's constant is the select's first side only (`bcsel(a,
         * #b, c)`): `fmul(b2f(a), b)`'s `bcsel(a, b, 0.0)` stays */
        let (Val::Const(b), other @ Val::Lane(..)) = (t, e) else { continue };
        let a = if op == Alu::Fadd { AluOp::Fadd } else { AluOp::Fmul };
        let Ok(folded) = fold_const16(a, b, d) else { continue };
        let operands = if sel_first { [other, Val::Const(d), Val::Undef] } else { [Val::Const(d), other, Val::Undef] };
        f.nir.nodes[sel as usize].kind = Kind::Alu(op);
        f.nir.nodes[sel as usize].src = operands;
        let side = Val::Lane(sel, 0);
        f.nir.nodes[k].kind = Kind::Alu(Alu::Bcsel);
        f.nir.nodes[k].src = [c, Val::Const(folded), side];
        moved = true;
    }
    if moved {
        f.live.iter_mut().for_each(|w| *w = 0);
        f.mark_live();
    }
}

/// `fmul(a, -1.0)` of a 16-bit lane whose vector IR operation has no other
/// lane read: `nir_opt_shrink_vectors` leaves it scalar, and
/// nir_opt_algebraic.py:296 then makes it `fneg(a)`. A vector product whose
/// other lanes are read keeps its constant vector (the pair walk's
/// `Rule::Negate` holds for a pair whose lanes are all -1.0 only).
/// deqp_misc_constmat_mat2_mediump: `res[1] = in0[1] * v` with `in0[1] =
/// (-1.0, 0.4)`, its `y` read by the factored `res[0][1] + res[1][1]` alone,
/// so `res[1][0]` is `FADD.v2f16 r2, r0.neg.h00, 0x0.neg`. The same of a
/// highp shader's 32-bit lane (deqp_misc_constmat_mat2_highp: `FADD.f32
/// r0.h0, r0^.neg, 0x0.neg`, the fneg folded into the colour's narrowing).
pub(super) fn lone_negations(f: &mut Fs<'_>, m: &Module<'_>) {
    let bits = if f.prec.highp { 32 } else { 16 };
    for k in 0..f.nir.n {
        if f.live[k / 64] >> (k % 64) & 1 == 0 {
            continue;
        }
        let NirNode { kind: Kind::Alu(Alu::Fmul), bits: b, width: 1, src: [x, y, _], .. } = f.nir.nodes[k] else {
            continue;
        };
        if b != bits {
            continue;
        }
        let a = match (x, y) {
            (a, Val::Const(F32_MINUS_ONE)) | (Val::Const(F32_MINUS_ONE), a) if matches!(a, Val::Lane(..)) => a,
            _ => continue,
        };
        if matches!(f.alu_of(a), Some((Alu::Fneg, _))) {
            continue;
        }
        let o = f.origin[k] as usize;
        let Some(lanes) = f.ir_vals.get(o).copied() else { continue };
        let w = width_of(m, ir::ValueId(o as u32)).min(4);
        let me = Val::Lane(k as u16, 0);
        let other_read = lanes[..w].iter().any(|&l| l != me && matches!(l, Val::Lane(..)) && f.read(l));
        if w < 2 || !lanes[..w].contains(&me) || other_read {
            continue;
        }
        f.nir.nodes[k].kind = Kind::Alu(Alu::Fneg);
        f.nir.nodes[k].src = [a, Val::Undef, Val::Undef];
    }
}

/// `nir_opt_shrink_vectors` for the uniform loads of a highp shader: each
/// keeps the lanes up to the highest one read (the vertex stage's `shrink`,
/// nir.rs; a load the colour alone reads counts its stores, pushed before
/// this runs). It never takes off the lanes below the lowest one read
/// (`shrink_start` is false, bifrost_nir.c:286): which words Mesa pushes
/// is the layout's rule ([`super::super::select::UboLayout::load_of`]).
pub(super) fn shrink_uniforms(f: &mut Fs<'_>) {
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        let Kind::Uniform { dword, .. } = f.nir.nodes[id as usize].kind else { continue };
        let mut top = 0u8;
        for (u, s) in f.nir.uses(id) {
            if let Val::Lane(_, c) = f.nir.nodes[u as usize].src[s] {
                top = top.max(c + 1);
            }
        }
        f.nir.nodes[id as usize].kind = Kind::Uniform { dword, comps: top };
    }
}

/// The colour's lane `root` reads lane `e` (an input's or a texel) through
/// its tree.
pub(super) fn reaches(f: &Fs<'_>, root: Val, e: Val) -> bool {
    let mut stack = [Val::Undef; MAX_NODES];
    let mut sp = 1;
    stack[0] = root;
    let mut seen = [false; MAX_NODES];
    while sp > 0 {
        sp -= 1;
        let v = stack[sp];
        if v == e {
            return true;
        }
        let Val::Lane(n, _) = v else { continue };
        if seen[n as usize] {
            continue;
        }
        seen[n as usize] = true;
        if let Some((arity, src)) = f.srcs_of(v) {
            for y in &src[..arity] {
                if *y != Val::Undef && sp < stack.len() {
                    stack[sp] = *y;
                    sp += 1;
                }
            }
        }
    }
    false
}

/// Every node that reads input node `node` is an fp32 compare of one lane:
/// a scalar one, or `step`'s (the inverse of an IR compare a `Bnot`
/// reads, [`Fs::inverse_compare`]: GLSL's builtin compares
/// lane by lane, builtin_functions.cpp `_step`, where this front end makes
/// one vector `b2f(!(x < edge))`); not a lane of a vector compare
/// ([`Fs::is_vector_node`]: `greaterThan` keeps the varying whole,
/// deqp_mixprec4_gt_vec2). Its mask
/// only `b2f`s read ([`varying_cmp_b2f`]): `f2fmp(b2f32(c))` is `b2f16(c)`
/// (nir_opt_algebraic.py:1980), so no vector conversion of the highp
/// varying is left at the link and it keeps the lanes read
/// (deqp_intval3_opfs_step_vec3_highp's `step(v_in0.zxy, v_in1.yzx)`: the
/// vertex shader stores `.v3` of each, the fragment shader loads `.v4`
/// and `.v2` of the packed six lanes).
pub(super) fn hp_compares_only(f: &Fs<'_>, m: &Module<'_>, node: u16) -> bool {
    let order = &f.nir.order[..f.nir.len];
    let reads = |nd: &NirNode, v: &dyn Fn(Val) -> bool| match nd.kind {
        Kind::Alu(op) => nd.src[..op.arity()].iter().any(|&s| v(s)),
        Kind::Phi => nd.src[..2].iter().any(|&s| v(s)),
        Kind::Tex => nd.src.iter().any(|&s| v(s)),
        _ => false,
    };
    let mut any = false;
    for &id in order {
        let nd = f.nir.nodes[id as usize];
        if !reads(&nd, &|s| matches!(s, Val::Lane(n, _) if n == node)) {
            continue;
        }
        any = true;
        /* `step`'s: its IR compare read by a `Bnot` */
        let at = f.origin[id as usize] as u32;
        let stepped = m.instrs.iter().any(|op| matches!(op, ir::Op::Alu(AluOp::Bnot, s) if s[0].val.0 == at));
        let lane_wise = !f.is_vector_node(id) || stepped;
        if !matches!(nd, NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, .. }) || !lane_wise {
            return false;
        }
        let mask = Val::Lane(id, 0);
        let b2f_only = order.iter().all(|&j| {
            let r = f.nir.nodes[j as usize];
            !reads(&r, &|s| s == mask) || varying_cmp_b2f(f, Val::Lane(j, 0))
        });
        if !b2f_only {
            return false;
        }
    }
    any
}

/// Where every varying input node is read only by fp32 compares whose
/// masks only `b2f`s read ([`hp_compares_only`]): each slot's rank in the
/// order the compares read their operands' slots (each compare's first
/// operand, then its second). Mesa's `nir_opt_move` puts each load before
/// its first reader, so of two slots whose variables are first read by the
/// same statement, the slot the first compare reads first is loaded first
/// (deqp_intval3_opfs_step_vec3_highp: slot 1's `v_in1.y` of `v_in1.y >=
/// v_in0.z`, `LD_VAR_BUF_IMM ... .v2 ... index:0x10` before slot 0's
/// `.v4`). None otherwise: the slots in their own order.
pub(super) fn compare_slot_rank(f: &Fs<'_>, m: &Module<'_>) -> Option<[u8; MAX_VARYINGS]> {
    let order = &f.nir.order[..f.nir.len];
    let mut any = false;
    for &id in order {
        if matches!(f.nir.nodes[id as usize].kind, Kind::Input { loc, .. } if (loc as usize) < MAX_VARYINGS) {
            if !hp_compares_only(f, m, id) {
                return None;
            }
            any = true;
        }
    }
    if !any {
        return None;
    }
    let mut rank = [u8::MAX; MAX_VARYINGS];
    let mut next = 0u8;
    for &id in order {
        let nd = f.nir.nodes[id as usize];
        if !matches!(nd, NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, .. }) {
            continue;
        }
        for s in &nd.src[..2] {
            let Some((loc, c)) = f.input_lane(*s) else { continue };
            let Some(Some((slot, _))) = f.lane_of.get(loc as usize).map(|l| l[c as usize & 3]) else { continue };
            if let Some(r) = rank.get_mut(slot as usize).filter(|r| **r == u8::MAX) {
                *r = next;
                next += 1;
            }
        }
    }
    Some(rank)
}
