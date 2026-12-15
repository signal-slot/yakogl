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
//! Flattened `if`s: their state and the join ([`vs_join`]).

use super::*;

/// A flattened vertex `if` the walk is in ([`vs_steps`]): its condition,
/// the state before it and its then side's, and the operations walked on
/// each side (`alu[0]` then, `alu[1]` else; a nested `if` adds the side
/// its folded condition picks, or both and its selects). A side over
/// [`PEEPHOLE_LIMIT`] when the condition does not fold is refused.
#[derive(Clone, Copy)]
pub(super) struct VsIf {
    pub(super) cond: Val,
    pub(super) pre: VsState,
    pub(super) then: Option<VsState>,
    pub(super) alu: [u32; 2],
}

/// What a side of a flattened vertex `if` writes: the locals and the
/// outputs.
#[derive(Clone, Copy)]
pub(super) struct VsState {
    pub(super) locals: [[Val; 4]; MAX_LOCALS],
    pub(super) position: Option<[Val; 4]>,
    pub(super) point_size: Option<Val>,
    pub(super) varyings: [Option<[Val; 4]>; MAX_VARYINGS],
}

/// The walk's live state ([`walk`]): its locals (in the scratch arena) and
/// its outputs. [`VsState`] is 16 kB at [`MAX_LOCALS`], so the walk saves
/// and restores it in place, through these, rather than in temporaries on
/// its own frame (clippy's `large_unopt_stack_frames`).
pub(super) struct VsLive<'a> {
    pub(super) locals: &'a mut [[Val; 4]; MAX_LOCALS],
    pub(super) position: &'a mut Option<[Val; 4]>,
    pub(super) point_size: &'a mut Option<Val>,
    pub(super) varyings: &'a mut [Option<[Val; 4]>; MAX_VARYINGS],
}

impl VsLive<'_> {
    /// Copies the live state into `s`.
    pub(super) fn save(&self, s: &mut VsState) {
        s.locals.copy_from_slice(&self.locals[..]);
        s.position = *self.position;
        s.point_size = *self.point_size;
        s.varyings.copy_from_slice(&self.varyings[..]);
    }

    /// Makes `s` the live state.
    pub(super) fn restore(&mut self, s: &VsState) {
        self.locals.copy_from_slice(&s.locals);
        *self.position = s.position;
        *self.point_size = s.point_size;
        self.varyings.copy_from_slice(&s.varyings);
    }
}

/// The [`VsIf`] of an `if` the walk enters, on condition `cond`, made in
/// its arena slot: no then side yet, no operations walked. Its `pre` is
/// for the caller to fill ([`VsLive::save`]).
pub(super) fn vs_if_slot(slot: &mut Option<VsIf>, cond: Val) -> &mut VsIf {
    let f = slot.get_or_insert_with(|| VsIf {
        cond,
        pre: VsState {
            locals: [[Val::Undef; 4]; MAX_LOCALS],
            position: None,
            point_size: None,
            varyings: [None; MAX_VARYINGS],
        },
        then: None,
        alu: [0; 2],
    });
    f.cond = cond;
    f.then = None;
    f.alu = [0; 2];
    f
}

/// The `if` step of the vertex [`walk`]: makes the [`VsIf`] of an `if` on
/// `cond` in `slot` and saves the live state as its `pre`. A function of
/// its own because every [`VsState`] copy is a frame slot in an unoptimised
/// build, and clippy's `large_unopt_stack_frames` counts them in `walk`.
pub(super) fn vs_if_begin(slot: &mut Option<VsIf>, cond: Val, live: &VsLive<'_>) {
    let f = vs_if_slot(slot, cond);
    live.save(&mut f.pre);
}

/// The `else` step of the vertex [`walk`]: the live state is the then side's
/// (kept in `f`), the else side starts from the state before the `if`.
pub(super) fn vs_if_else(f: &mut VsIf, mut live: VsLive<'_>) {
    live.save(vs_state_slot(&mut f.then));
    live.restore(&f.pre);
}

/// The `endif` step of the vertex [`walk`], with `nifs` the depth after the
/// `if` left (its slot stays; the next `if` at this depth remakes it,
/// [`vs_if_slot`]). Returns whether a kept `if` was joined and, for one
/// under another kept `if`, the node range of its selects. Its own function
/// for the frame size reason of [`vs_if_begin`].
pub(super) fn vs_if_end(
    vs: &mut Nir<'_>,
    ifs: &mut [Option<VsIf>],
    nifs: usize,
    mut live: VsLive<'_>,
    join: &mut Option<VsState>,
    phis: &mut u64,
    kept_loop: Option<&mut KeptLoop>,
) -> Result<(bool, Option<(u16, u16)>), MaliError> {
    /* the `if` left stays in its slot; those around it are `around` */
    let (around, rest) = ifs.split_at_mut(nifs);
    let f = rest.first_mut().and_then(Option::as_mut).ok_or(MaliError::Defect(Defect::IrIndex))?;
    let t = f.then.as_ref().ok_or(MaliError::Defect(Defect::IrIndex))?;
    let mut joined = false;
    let mut nested = None;
    /* the operations this `if` leaves in its parent's side */
    let left = match f.cond {
        /* a folded condition: the side it picks */
        Val::Const(c) => {
            /* Mesa removes this `if` (`nir_opt_dead_cf`): the locals its
             * dropped side computes and its kept side leaves constant are
             * noted ([`Nir::dead_cf_const`], refused in [`build`]) */
            let (kept, dropped) = if c != 0 { (&t.locals, &*live.locals) } else { (&*live.locals, &t.locals) };
            let to_const = |k: &Val, d: &Val| matches!(k, Val::Const(_)) && !matches!(d, Val::Const(_) | Val::Undef);
            for (i, (k, d)) in kept.iter().zip(dropped.iter()).enumerate() {
                if k.iter().zip(d).any(|(k, d)| to_const(k, d)) {
                    vs.dead_cf_const[i / 64] |= 1 << (i % 64);
                }
            }
            /* the live state is the else side's */
            if c != 0 {
                live.restore(t);
            }
            f.alu[usize::from(c == 0)]
        }
        _ => {
            /* a side over the peephole limit stays an `if` Mesa keeps, as
             * does one under another kept `if` (no reference flattens two) */
            if f.alu.iter().any(|&a| a > PEEPHOLE_LIMIT) {
                return Err(MaliError::ControlFlow);
            }
            /* one under another kept `if`: its selects are noted, and
             * refused at the end of the walk when an output reads one */
            let under = around.iter().flatten().any(|o| !matches!(o.cond, Val::Const(_)));
            let first = vs.n;
            let at = vs.len;
            let e = vs_state_slot(join);
            live.save(e);
            vs_join(vs, f.cond, &f.pre, t, e, phis)?;
            vs_cond_at_select(vs, f.cond, at);
            if under && vs.n > first {
                nested = Some((first as u16, vs.n as u16));
            }
            joined = true;
            /* a pair of a kept loop the `if` stored: its latch `vec2`
             * stands after the selects, not after the side's store
             * ([`vs_latch_vec16`]) */
            if let Some(kl) = kept_loop.filter(|kl| kl.next != Val::Undef) {
                let n = kl.npair;
                for q in kl.pair_at[..n].iter_mut() {
                    if e.locals[usize::from(q.0)] != f.pre.locals[usize::from(q.0)] {
                        q.1 = vs.len as u16;
                    }
                }
            }
            live.restore(e);
            f.alu[0] + f.alu[1] + 1
        }
    };
    if let Some(o) = around.last_mut().and_then(Option::as_mut) {
        o.alu[usize::from(o.then.is_some())] += left;
    }
    Ok((joined, nested))
}

/// The `i2i32` of a flattened `if`'s 16-bit mask `cond` ([`vs_widen`])
/// moved from the `if`'s place to right before the first select of its
/// join (the selects stand from `vs.order[at]` on): Mesa computes the
/// condition at its select, after the sides' work.
/// `pan_nir_lower_bool_to_bitsize` puts an `i2i32` before each `bcsel`
/// that reads the mask and `nir_opt_cse` keeps the first, after
/// `nir_move_comparisons` put the compare before that `bcsel`; the compare
/// then follows the `i2i32` ([`move_compares`]). Its constant is pushed
/// after the sides' (deqp_ctrlres_vs_side_over_limit: `FCMP_OR.v2f16.lt`
/// after the then side's `FMA.v2f16`, its 1.5 in `u6.w1`). An `i2i32`
/// something before the selects reads stays.
pub(super) fn vs_cond_at_select(vs: &mut Nir<'_>, cond: Val, at: usize) {
    let Val::Lane(k, 0) = cond else { return };
    if !matches!(vs.nodes[k as usize].kind, Kind::Alu(Alu::I2i32)) {
        return;
    }
    let reads = |vs: &Nir<'_>, u: u16| {
        let nd = vs.nodes[u as usize];
        nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n == k))
    };
    let Some(p) = vs.order[..at.min(vs.len)].iter().position(|&o| o == k) else { return };
    if vs.order[p + 1..at].iter().any(|&u| reads(vs, u)) {
        return;
    }
    let Some(q) = (at..vs.len).find(|&j| reads(vs, vs.order[j])) else { return };
    if vs.block[vs.order[q] as usize] != vs.block[k as usize] {
        return;
    }
    vs.order[p..q].rotate_left(1);
}

/// An empty [`VsState`], built in the arena slot it fills (never on the
/// walk's frame).
pub(super) fn vs_state_slot(slot: &mut Option<VsState>) -> &mut VsState {
    slot.get_or_insert_with(|| VsState {
        locals: [[Val::Undef; 4]; MAX_LOCALS],
        position: None,
        point_size: None,
        varyings: [None; MAX_VARYINGS],
    })
}

/// The join of a flattened `if` (`nir_opt_peephole_select`): a value both
/// sides leave equal is kept, another is `bcsel(c, then, else)`, the
/// `CSEL.u32.eq` of va_lower_isel (vsarith_188_predif: one per differing
/// lane, in the output's lane order). A varying lane written under the `if`
/// is a phi when Mesa's link runs (nir_opt_varyings before the select is
/// made): `phis` gets its (location, lane), a constant there stays stored
/// (`IADD_IMM.i32 r2, 0x0, #0x3F800000`, the 1.0 both sides store). A
/// value one side leaves undefined (`vsarith_partial_varying`, item 6 of
/// docs/notes/mali-vs-alu-ops.md) and a point size the sides set apart
/// (`vsarith_psiz_if`) are refused.
pub(super) fn vs_join(
    vs: &mut Nir<'_>,
    c: Val,
    pre: &VsState,
    t: &VsState,
    e: &mut VsState,
    phis: &mut u64,
) -> Result<(), MaliError> {
    let sel = |vs: &mut Nir<'_>, a: Val, b: Val| -> Result<Val, MaliError> {
        if a == b {
            return Ok(a);
        }
        if a == Val::Undef || b == Val::Undef {
            return Err(MaliError::ControlFlow);
        }
        /* a negation on both sides is one negation of the select, which
         * its readers then take (gm2_cf_earlyret_vs, ideas vs 51b2's
         * `-v1` and `0.0 - v1.xyz / v1.w`: `CSEL.u32.eq r2, r0, 0x0, r2^,
         * r7^` of the operands, the negation after `normalize`'s
         * product, `FADD.f32 r0, r0^.neg, 0x0.neg` at the store) */
        let neg = |vs: &Nir<'_>, v: Val| match v {
            Val::Lane(id, 0) if vs.is_alu(v, Alu::Fneg) => Some(vs.nodes[id as usize].src[0]),
            _ => None,
        };
        if let (Some(x), Some(y)) = (neg(vs, a), neg(vs, b)) {
            let s = vs.alu(Alu::Bcsel, c, x, y)?;
            return vs.alu(Alu::Fneg, s, Val::Undef, Val::Undef);
        }
        /* two fp16 halves (the pairs a kept loop carries, [`vs_kept_begin`]):
         * the select is one of 16 bits, on the mask's low half
         * (deqp_loops2_vs_for_uni_conditional_body's `if (i < 2) res =
         * res.yzwx;`: `MUX.v2i16 .., c.h00`) */
        if vs_is_f16(vs, a) && vs_is_f16(vs, b) && vs_is_icmp32(vs, c) {
            let nd = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, a, b], bits: 16, width: 1 };
            return Ok(Val::Lane(vs.push_node(nd)?, 0));
        }
        vs.alu(Alu::Bcsel, c, a, b)
    };
    for loc in 0..MAX_VARYINGS {
        let (a, b) = match (t.varyings[loc], e.varyings[loc]) {
            (Some(a), Some(b)) => (a, b),
            (None, None) => continue,
            /* a varying one side sets and nothing set before: the other
             * side's value is an undef, and nir_opt_remove_phis drops an
             * undef source, so the join is the one side's value, with no
             * phi (linkage.varying_7's `if (u_false) var = 1.0;`, whose
             * 1.0 the link folds into the fragment shader) */
            (Some(a), None) | (None, Some(a)) if pre.varyings[loc].is_none() => {
                e.varyings[loc] = Some(a);
                continue;
            }
            _ => return Err(MaliError::ControlFlow),
        };
        let mut out = [Val::Undef; 4];
        for i in 0..4 {
            out[i] = sel(vs, a[i], b[i])?;
            if pre.varyings[loc].is_none_or(|p| p[i] != out[i]) && loc * 4 + i < 64 {
                *phis |= 1 << (loc * 4 + i);
            }
        }
        e.varyings[loc] = Some(out);
    }
    e.position = match (t.position, e.position) {
        (Some(a), Some(b)) => {
            let mut out = [Val::Undef; 4];
            for i in 0..4 {
                out[i] = sel(vs, a[i], b[i])?;
            }
            Some(out)
        }
        (None, None) => None,
        _ => return Err(MaliError::ControlFlow),
    };
    /* a point size the sides set apart: vsarith_psiz_if orders its loads
     * and stores in a way this walk does not make yet */
    if t.point_size != e.point_size {
        return Err(MaliError::ControlFlow);
    }
    /* the last local first: `nir_lower_vars_to_ssa` puts each variable's
     * phi at the head of the merge block, so the one of the variable it
     * takes last stands first, and the selects are made in the phis' order
     * (deqp_vsunif_local_cond_assign's struct `{a; b; c}`: the `CSEL.u32.eq`
     * of `c`, then `b`'s lanes, then `a`) */
    for l in (0..MAX_LOCALS).rev() {
        for i in 0..4 {
            let (a, b) = (t.locals[l][i], e.locals[l][i]);
            /* a local one side does not define is dead after the `if`
             * unless read: undefined, as NIR's phi of an undef folds */
            e.locals[l][i] = if a == Val::Undef || b == Val::Undef { Val::Undef } else { sel(vs, a, b)? };
        }
    }
    Ok(())
}
