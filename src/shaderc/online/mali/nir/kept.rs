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
//! Kept loops without jumps ([`KeptLoop`]) and their start
//! ([`vs_kept_begin`]).

use super::*;

/// The flag on a [`KeptLoop`] phi's lane: the phi is a 16-bit pair of
/// lanes, their code [`vs_pair_code`].
pub(super) const VS_PAIR: u8 = 0x80;
/// With [`VS_PAIR`]: the phi is one 16-bit half, a vec3's lone lane `c`.
pub(super) const VS_LONE: u8 = 0x40;

/// A vertex loop Mesa keeps ([`vs_kept_begin`]). Its two tables of
/// [`MAX_LOCALS`] entries are in the scratch arena, not in the struct: the
/// vertex walk holds two of these (`kept_loop`, `outer_kept`) and moves
/// them by value, and inline tables (19 KiB a loop) were a copy each in
/// the walk's frame (tests/mali_locals.rs bounds the stack of a compile).
pub(super) struct KeptLoop<'s> {
    pub(super) lp: u8,
    pub(super) pre: u8,
    pub(super) header: u8,
    /// The header's phis: (node, local, lane).
    pub(super) phis: &'s mut [(u16, u16, u8); MAX_LOCALS],
    pub(super) nphi: usize,
    /// The pass counter's phi and its next value, set by the head test
    /// ([`vs_kept_head`]).
    pub(super) cap_phi: u16,
    pub(super) next: Val,
    /// The head test's `break` block and the locals there, which the
    /// exit takes.
    pub(super) brk: u8,
    pub(super) brk_locals: &'s mut [[Val; 4]; MAX_LOCALS],
    /// The nodes of the loop start here ([`vs_kept_end`]).
    pub(super) first: usize,
    /// Per local carried as 16-bit pairs ([`VS_PAIR`]), at most
    /// [`VS_PAIR_LOCALS`]: the local, and the place in the order right
    /// after the body's last store to it, where its pairs' `vec2`s stand.
    pub(super) pair_at: [(u16, u16); VS_PAIR_LOCALS],
    pub(super) npair: usize,
}

/// The locals one kept vertex loop carries as 16-bit pairs.
pub(super) const VS_PAIR_LOCALS: usize = 4;

/// A loop of [`vs_loop_shape`]'s form whose head test reads a run-time
/// value (an `int` uniform's word: gm2_cf_loop_uni_vs, glmark2 loop's vs
/// 3cb0): Mesa keeps it (no limiting terminator, nir_opt_loop_unroll.c:
/// 1112-1114) and `emit_loop` lays it out (bifrost_compile.c:3738-3770), as
/// the fragment walk's kept loop ([`super::super::nir_fs`] `walk_kept_loop`, whose
/// blocks and regions this makes the same): the header holds one phi per
/// local lane the body stores, in the reverse of the locals' registration
/// order ([`registration_order`]), each taking the value before the loop
/// and the body's last one, then the pass counter's phi. The counter is
/// the DELIBERATE deviation from Mesa of every kept loop of this back end
/// (docs/notes/mali-loop-board-failures.md: `LOOP_CAP` passes at most, so
/// a large bound cannot run a vertex job past the GPU's timeout). The body
/// stores no output (no reference).
///
/// The loop's state is made in `kept`, in place, and this is no part of the
/// walk's frame, which every statement of the shader is walked under
/// (tests/mali_locals.rs bounds the stack of a compile).
#[inline(never)]
pub(super) fn vs_kept_begin<'s>(
    vs: &mut Nir<'_>,
    scratch: &Arena<'s>,
    m: &Module<'_>,
    body: ir::Range,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    deep: bool,
    kept: &mut Option<KeptLoop<'s>>,
) -> Result<(), MaliError> {
    if vs.nloops >= MAX_LOOPS || vs.nifs >= MAX_IFS {
        return Err(MaliError::BlockTableFull);
    }
    let nodes = m.nodes_of(body);
    let mut masks = [0u8; MAX_LOCALS];
    let mut refused = None;
    /* `deep`: a loop with jumps ([`Step::JLoop`]) stores under its `if`s too */
    let mut store = |nd: &IrNode| {
        let IrNode::Instr(id) = *nd else { return };
        match m.instr(id) {
            Some(&IrOp::StoreLocal { local, index: None, write_mask, .. }) => match masks.get_mut(local.0 as usize) {
                Some(x) => *x |= write_mask,
                None => refused = refused.or(Some(MaliError::Defect(Defect::IrIndex))),
            },
            Some(IrOp::StoreLocal { .. }) => refused = refused.or(Some(MaliError::IndexedLocal)),
            Some(IrOp::StoreOutput { .. }) => refused = refused.or(Some(MaliError::LoopVertex)),
            _ => {}
        }
    };
    if deep {
        vs_visit_live(m, nodes, &mut store);
    } else {
        for nd in nodes {
            store(nd);
            /* a kept loop in this one ([`walk`]'s `outer_kept`): its stores
             * are this loop's too (deqp_loops2_vs_for_uni_nested's `res =
             * res.yzwx`, the outer phi's latch the inner exit's) */
            if let IrNode::Loop { body, .. } = *nd {
                vs_visit(m, m.nodes_of(body), None, &mut store);
            }
        }
    }
    if let Some(e) = refused {
        return Err(e);
    }
    /* a mediump float local the body stores, entering with a run-time
     * value (an attribute's): Mesa carries it at fp16 across the loop, each
     * aligned pair of lanes one 16-bit `vec2` phi (`V2F32_TO_V2F16` before
     * the loop, `MKVEC.v2i16` in the body; deqp_loops_vs_for_uni's `res =
     * res.yzwx`, `pair16` below). A loop that starts from constants meets
     * the link's refusals of its varyings first (deqp_varylink2_loop_*,
     * deqp_posvary_loop_phi_array); a mediump int is 32 bits and is
     * carried as it is */
    let mut pair16 = [false; MAX_LOCALS];
    let mut pair_form = [(4u8, false); MAX_LOCALS];
    for (l, &mask) in masks.iter().enumerate() {
        let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
        let runtime = (0..4).any(|c| mask & (1 << c) != 0 && matches!(locals[l][c], Val::Lane(..)));
        /* a mediump vector the body reads before it stores it, undefined
         * before the loop (dEQP's `mediump vecN tmp; for (..) tmp[i] = ..`,
         * the lane ladder of [`lower`]'s run-time lane write): Mesa carries
         * it as fp16 pairs from an undefined start, which is 0
         * (deqp_vsloop4_idx_vec2_dl_static: `IADD_IMM.i32 r1, 0x0, #0x0`) */
        let undef_read = (0..4).all(|c| mask & (1 << c) == 0 || locals[l][c] == Val::Undef)
            && (0..4).any(|c| mask & (1 << c) != 0 && !super::super::nir_fs::declared_in(m, nodes, l, c));
        let comps = m.locals.get(l).map_or(4, |d| d.ty.comps);
        if mask != 0 && float && (runtime || undef_read) && m.local_prec_of(ir::LocalId(l as u32)) == Prec::Medium {
            /* every aligned pair the body stores whole, each lane a 32-bit
             * value before the loop (or every lane undefined; a vec3's lone
             * third lane one 16-bit half), or the pairs an earlier kept loop
             * carried ([`vs_pair_groups`]): no other form has a reference */
            if vs_pair_groups(vs, &locals[l], mask, comps, undef_read).is_none() {
                return Err(MaliError::LoopVertex);
            }
            pair16[l] = true;
            pair_form[l] = (comps, undef_read);
        }
    }
    let init = |l: ir::LocalId, _float: bool| match locals.get(l.0 as usize).map(|v| v[0]) {
        Some(Val::Const(bits)) => Some(bits),
        _ => None,
    };
    let limit = crate::shaderc::online::loop_count::constant_loop_entries(m, body, &init)
        .unwrap_or(super::super::select::LOOP_CAP);
    let lp = vs.nloops as u8;
    vs.nloops += 1;
    let pre = vs.cur;
    let any_pair = pair16.iter().any(|&p| p);
    /* a mediump float local the body reads and does not store, holding an
     * attribute's lanes: narrowed before the loop, where lower_precision's
     * `f2fmp` of its assignment stands, not at the body's first 16-bit
     * reader (deqp_loops4_vs_wh_dyn_basic_mediump_float's `one = a_one`:
     * `FADD.f32 r0.h0, r0^, 0x0.neg` before the carried pairs' narrowing;
     * CSE'd with the reader's, [`vs_narrow_input`]; [`dce`] drops one no
     * 16-bit operation reads) */
    if any_pair {
        for (l, d) in m.locals.iter().enumerate().take(MAX_LOCALS) {
            if masks[l] != 0
                || d.ty.scalar != ir::ScalarType::F32
                || m.local_prec_of(ir::LocalId(l as u32)) != Prec::Medium
                || !reads_local(m, nodes, l)
            {
                continue;
            }
            for c in 0..usize::from(d.ty.comps.min(4)) {
                if let Val::Lane(n, k) = locals[l][c] {
                    if matches!(vs.nodes[n as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) {
                        vs_narrow_input(vs, n, k)?;
                    }
                }
            }
        }
    }
    /* a mediump vec2 local the body reads and does not store, the product
     * of an attribute's aligned pair of lanes and a constant vector, in a
     * loop that carries a mediump float from a constant (`tmp = coords.xy
     * * vec4(1.0, 0.5, 0.25, 0.125).xy` before `res += tmp[i]`,
     * deqp_varylink2_loop_bcast): lower_precision's `f2fmp` of the pair and
     * the product at 16 bits, the constants one word (`V2F32_TO_V2F16 r0,
     * r0^, r1^`, `FMA.v2f16 r0, r0^, u6.w0, 0x0.neg`, u6.w0 = 0x38003C00),
     * where the walk left 32-bit lanes (the lane times 1.0 the attribute's
     * own). The body then reads fp16 lanes and the sum is the 16-bit phi
     * below. Only the vec2 has a reference */
    let sum16 = masks.iter().enumerate().any(|(l, &mask)| {
        mask != 0
            && m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32)
            && m.local_prec_of(ir::LocalId(l as u32)) == Prec::Medium
            && (0..4).any(|c| mask & (1 << c) != 0 && matches!(locals[l][c], Val::Const(_)))
    });
    if sum16 && !any_pair {
        for (l, d) in m.locals.iter().enumerate().take(MAX_LOCALS) {
            /* an array's element is not taken: the body's run-time read
             * of the array selects among all its elements, and one left
             * 32 bits (`arr[0] = coords`) makes the sum a 32-bit value
             * the 16-bit phi below cannot carry
             * (indexing.tmp_array.vec2_static_write_dynamic_loop_read_vertex,
             * tests/mali_deqp_nir/mali_deqp_regress_tmparr.rs) */
            if masks[l] != 0
                || slot_of_run(m, l)
                || d.ty.scalar != ir::ScalarType::F32
                || d.ty.comps != 2
                || m.local_prec_of(ir::LocalId(l as u32)) != Prec::Medium
                || !reads_local(m, nodes, l)
            {
                continue;
            }
            let Some((n, k)) = vs_pair_product32(vs, locals[l][0], locals[l][1]) else { continue };
            let u = Val::Undef;
            let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(n, 0), Val::Lane(n, 1), u], 2)?;
            let p = vs_node16w(vs, Alu::Fmul, [Val::Lane(f, 0), k, u], 2)?;
            locals[l][0] = Val::Lane(p, 0);
            locals[l][1] = Val::Lane(p, 1);
        }
        /* the same local written at run-time lanes before the loop
         * (`tmp[ui_zero] = coords.x; tmp[ui_one] = coords.y * 0.5; ..`,
         * then `res += tmp[i]`): [`vs_ladder16`] */
        for (l, d) in m.locals.iter().enumerate().take(MAX_LOCALS) {
            if masks[l] != 0
                || d.ty.scalar != ir::ScalarType::F32
                || !(2..=4).contains(&d.ty.comps)
                || m.local_prec_of(ir::LocalId(l as u32)) != Prec::Medium
                || !reads_local(m, nodes, l)
            {
                continue;
            }
            if let Some(lanes) = vs_ladder16(vs, &locals[l], usize::from(d.ty.comps))? {
                locals[l] = lanes;
            }
        }
    }
    let header = vs.new_block(pre)?;
    vs.cur = header;
    let reg = registration_order(m);
    let mut order = [(0u16, 0u16); MAX_LOCALS];
    let mut nl = 0;
    for (l, &mask) in masks.iter().enumerate() {
        if mask != 0 {
            order[nl] = (u16::MAX - reg[l], l as u16);
            nl += 1;
        }
    }
    order[..nl].sort_unstable();
    let oom = |_| MaliError::OutOfScratch;
    let phis = scratch.alloc_filled(MAX_LOCALS, (0u16, 0u16, 0u8)).map_err(oom)?;
    let brk_locals = scratch.alloc_copy(&locals[..]).map_err(oom)?;
    let s = kept.insert(KeptLoop {
        lp,
        pre,
        header,
        phis: phis.try_into().map_err(|_| MaliError::Defect(Defect::IrIndex))?,
        nphi: 0,
        cap_phi: 0,
        next: Val::Undef,
        brk: 0,
        brk_locals: brk_locals.try_into().map_err(|_| MaliError::Defect(Defect::IrIndex))?,
        first: vs.n,
        pair_at: [(0, 0); VS_PAIR_LOCALS],
        npair: 0,
    });
    for &(_, l) in &order[..nl] {
        let l = usize::from(l);
        if pair16[l] {
            if s.npair == VS_PAIR_LOCALS {
                return Err(MaliError::LoopVertex);
            }
            s.pair_at[s.npair] = (l as u16, u16::MAX);
            s.npair += 1;
            /* the pairs' narrowing in the pre-header, then their phis; a
             * pair an earlier kept loop carried (a `sequence`'s second
             * loop) is its phi's entry as it is, no narrowing */
            let (comps, undef_read) = pair_form[l];
            let (groups, ng, carried) =
                vs_pair_groups(vs, &locals[l], masks[l], comps, undef_read).ok_or(MaliError::LoopVertex)?;
            for &(a, b) in &groups[..ng] {
                let (a, b) = (usize::from(a), usize::from(b));
                if s.nphi == s.phis.len() {
                    return Err(MaliError::LoopVertex);
                }
                let lone = a == b;
                let width = if lone { 1 } else { 2 };
                let entry = if carried {
                    let Val::Lane(n, _) = locals[l][a] else { return Err(MaliError::LoopVertex) };
                    Val::Lane(n, 0)
                } else if locals[l][a] == Val::Undef {
                    Val::Const(0)
                } else {
                    /* a vec3's lone lane: narrowed alone, the load cut at
                     * the lane ([`SCALAR_F2F16`]; deqp_vsloop4_idx_vec3_dl_direct's
                     * `LD_ATTR_IMM.v3`) */
                    let src = if lone {
                        [locals[l][a], Val::Undef, SCALAR_F2F16]
                    } else {
                        [locals[l][a], locals[l][b], Val::Undef]
                    };
                    let nd = NirNode { kind: Kind::Alu(Alu::F2f16), src, bits: 16, width };
                    /* the same lanes narrowed before a loop around this
                     * one (a nest whose outer body sets the pair from a
                     * local it does not store, deqp_loops2_vs_for_uni_nested_tricky_dataflow_1's
                     * `res = coords;`): `nir_opt_cse` reuses that `f2f16`,
                     * Mesa's `MOV.i32` copies of its pairs in the outer
                     * header, no second `V2F32_TO_V2F16` */
                    let outer = (0..vs.n).find(|&j| vs.nodes[j] == nd && vs.dominates(vs.block[j], pre));
                    let w = match outer {
                        Some(j) => j as u16,
                        None => {
                            let w = vs.push_node(nd)?;
                            vs.block[w as usize] = pre;
                            w
                        }
                    };
                    Val::Lane(w, 0)
                };
                let src = [entry, Val::Undef, Val::Undef];
                let id = vs.push_node(NirNode { kind: Kind::Phi, src, bits: 16, width })?;
                locals[l][a] = Val::Lane(id, 0);
                if lone {
                    s.phis[s.nphi] = (id, l as u16, a as u8 | VS_PAIR | VS_LONE);
                } else {
                    locals[l][b] = Val::Lane(id, 1);
                    s.phis[s.nphi] = (id, l as u16, vs_pair_code(a, b));
                }
                s.nphi += 1;
            }
            continue;
        }
        for c in 0..4 {
            if masks[l] & (1 << c) == 0 {
                continue;
            }
            let v = locals[l][c];
            /* a local the body sets before it reads it: no phi */
            if v == Val::Undef {
                if !super::super::nir_fs::declared_in(m, nodes, l, c) {
                    return Err(MaliError::LoopVertex);
                }
                continue;
            }
            let bits = match v {
                Val::Lane(n, _) => vs.nodes[n as usize].bits,
                _ => 32,
            };
            /* a 16-bit (mediump) carried lane has no vertex reference */
            if bits != 32 || s.nphi == s.phis.len() {
                return Err(MaliError::LoopVertex);
            }
            /* a lone mediump float lane carried from a constant: one 16-bit
             * phi of one lane, its start the constant's fp16 bits (the
             * `mediump float ndx = 0.05` counter of
             * deqp_loops4_vs_for_uni_basic_mediump_float, `IADD_IMM.i32
             * .reconverge r2, 0x0, #0x2A66`; the fragment walk's
             * `walk_kept_loop` form), in a loop that carries fp16 pairs: a
             * mediump scalar alone (deqp_varylink2_loop_bcast's `res +=
             * tmp[i]`) has no vertex reference of this form and keeps its
             * fp32 phi */
            let float = m.locals.get(l).is_some_and(|d| d.ty.scalar == ir::ScalarType::F32);
            /* or in a loop whose body reads a local that holds fp16 lanes
             * (an earlier kept loop's pairs, a narrowed product): the sum of
             * deqp_varylink2_loop_bcast's and deqp_vsloop4_idx_vec2_dl_dl's
             * second loop, `res += tmp[i]`, `IADD_IMM.i32 r1, 0x0, #0x0` and
             * `FADD.v2f16 r1, r1^.h00, r3^.h00` */
            let reads16 = (0..m.locals.len().min(MAX_LOCALS))
                .any(|l2| reads_local(m, nodes, l2) && locals[l2].iter().any(|&v| vs_is_f16(vs, v)));
            let (v, bits) = match v {
                Val::Const(k)
                    if (any_pair || reads16) && float && m.local_prec_of(ir::LocalId(l as u32)) == Prec::Medium =>
                {
                    (Val::Const(u32::from(crate::shaderc::online::mesa_fold::f32_to_f16(f32::from_bits(k)))), 16)
                }
                _ => (v, bits),
            };
            let id = vs.push_node(NirNode { kind: Kind::Phi, src: [v, Val::Undef, Val::Undef], bits, width: 1 })?;
            locals[l][c] = Val::Lane(id, 0);
            s.phis[s.nphi] = (id, l as u16, c as u8);
            s.nphi += 1;
        }
    }
    let nd = NirNode { kind: Kind::Phi, src: [Val::Const(limit), Val::Undef, Val::Undef], bits: 32, width: 1 };
    s.cap_phi = vs.push_node(nd)?;
    Ok(())
}

/// Local `l` is one slot of a variable of several (an array's element, a
/// matrix's column): the front end gives each slot a local of its own,
/// consecutive, under the declaration's own name slice (lower.rs
/// `alloc_var`; glsl.rs `same_run`).
fn slot_of_run(m: &Module<'_>, l: usize) -> bool {
    let same = |a: usize, b: usize| match (m.locals.get(a), m.locals.get(b)) {
        (Some(x), Some(y)) => !x.name.is_empty() && core::ptr::eq(x.name, y.name),
        _ => false,
    };
    (l > 0 && same(l - 1, l)) || same(l, l + 1)
}

/// The lanes `a`, `b` of a vec2 as a product of the first two lanes of one
/// 32-bit attribute load and constants, at least one of them a 32-bit
/// product (the other may be the attribute's lane itself, times 1.0): the
/// load and the constants as a 16-bit two-lane product's source (one half
/// for both lanes, or the two halves in lane order; [`half`] of each is
/// exact and the high one is not 0, as [`vs_alu16`]'s pairs).
fn vs_pair_product32(vs: &Nir<'_>, a: Val, b: Val) -> Option<(u16, Val)> {
    let part = |v: Val| match v {
        Val::Lane(n, c) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Input { .. }, bits: 32, .. } => Some((n, c, F32_ONE, false)),
            NirNode {
                kind: Kind::Alu(Alu::Fmul),
                src: [Val::Lane(x, c), Val::Const(k), _] | [Val::Const(k), Val::Lane(x, c), _],
                bits: 32,
                width: 1,
            } if matches!(vs.nodes[x as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. }) => {
                Some((x, c, k, true))
            }
            _ => None,
        },
        _ => None,
    };
    let ((n, 0, ka, pa), (n2, 1, kb, pb)) = (part(a)?, part(b)?) else { return None };
    if n != n2 || !(pa || pb) {
        return None;
    }
    let (ha, hb) = (half(ka).ok()?, half(kb).ok()?);
    match (ha == hb, hb) {
        (true, _) => Some((n, Val::Const(ha))),
        (false, 0) => None,
        (false, _) => Some((n, Val::Const(ha | (hb << 16)))),
    }
}

/// The lanes `lanes[..comps]` of a mediump vector local a kept loop reads
/// and does not store, written before the loop at run-time lanes from one
/// 32-bit attribute load (dEQP's `tmp[ui_zero] = coords.x; tmp[ui_one] =
/// coords.y * 0.5; ..` before `for (..) res += tmp[i]`: the front end's
/// lane ladder, `bcsel(ui_k == c, v_k, ..)` per lane on the first write's
/// value, which `nir_opt_undef` keeps for every lane), rebuilt as Mesa's
/// NIR has them after lower_precision and `nir_opt_vectorize`
/// (deqp_vlx_vec_vec{2,4}_dynsubw_dlr, deqp_loops2_vs_idx_vec3_dynsubw_dlr):
/// the load narrowed per aligned pair (`V2F32_TO_V2F16`), each product at
/// 16 bits (the two products of one pair one two-lane `FMA.v2f16`, their
/// constants one word), and per aligned pair of the local a two-lane
/// select per write on the compares' `vec2` (`MKVEC.v2i16` of the two
/// `ICMP_OR.u32.eq`, `MUX.v2i16 p, v.h00, mask`), a vec3's third lane
/// a one-lane select. The body's run-time read is then
/// [`vs_bisect16`]'s and the sum a 16-bit phi. None for any other form.
fn vs_ladder16(vs: &mut Nir<'_>, lanes: &[Val; 4], comps: usize) -> Result<Option<[Val; 4]>, MaliError> {
    const MAX_WRITES: usize = 4;
    let u = Val::Undef;
    /* an atom: the load's lane, times a constant or not */
    let atom = |vs: &Nir<'_>, v: Val| -> Option<(u16, u8, Option<u32>)> {
        let Val::Lane(n, c) = v else { return None };
        let input = |x: u16| matches!(vs.nodes[x as usize], NirNode { kind: Kind::Input { .. }, bits: 32, .. });
        match vs.nodes[n as usize] {
            NirNode { kind: Kind::Input { .. }, bits: 32, .. } => Some((n, c, None)),
            NirNode {
                kind: Kind::Alu(Alu::Fmul),
                src: [Val::Lane(x, k), Val::Const(q), _] | [Val::Const(q), Val::Lane(x, k), _],
                bits: 32,
                width: 1,
            } if c == 0 && input(x) => Some((x, k, Some(q))),
            _ => None,
        }
    };
    /* each lane's writes, the first one's value the base */
    let mut base = u;
    let mut writes = [(u, u); MAX_WRITES];
    let mut nw = usize::MAX;
    for (c, &lane) in lanes.iter().enumerate().take(comps) {
        let mut chain = [(u, u); MAX_WRITES];
        let mut k = 0;
        let mut v = lane;
        while let Val::Lane(n, 0) = v {
            let NirNode { kind: Kind::Alu(Alu::Bcsel), src: [cnd, t, e], bits: 32, width: 1 } = vs.nodes[n as usize]
            else {
                break;
            };
            let Val::Lane(q, 0) = cnd else { return Ok(None) };
            let NirNode {
                kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                src: [i, Val::Const(kc), Val::Undef],
                bits: 32,
                width: 1,
            } = vs.nodes[q as usize]
            else {
                return Ok(None);
            };
            if kc as usize != c || k == MAX_WRITES || matches!(i, Val::Const(_)) {
                return Ok(None);
            }
            chain[k] = (i, t);
            k += 1;
            v = e;
        }
        chain[..k].reverse();
        if nw == usize::MAX {
            (base, writes, nw) = (v, chain, k);
        } else if v != base || k != nw || chain[..k] != writes[..k] {
            return Ok(None);
        }
    }
    if nw == 0 || nw == usize::MAX {
        return Ok(None);
    }
    /* every value an atom of one load */
    let mut atoms = [(0u16, 0u8, None); MAX_WRITES + 1];
    for (j, v) in core::iter::once(base).chain(writes[..nw].iter().map(|w| w.1)).enumerate() {
        let Some(a) = atom(vs, v) else { return Ok(None) };
        if a.0 != atoms[0].0 && j > 0 {
            return Ok(None);
        }
        if a.2.is_some_and(|q| half(q).is_err()) {
            return Ok(None);
        }
        atoms[j] = a;
    }
    let load = atoms[0].0;
    /* the load narrowed per aligned pair any value reads, in pair order;
     * a lane whose mate no value reads alone, the load cut at it
     * ([`SCALAR_F2F16`]; deqp_loops2_vs_idx_vec3_dynsubw_dlr's
     * `LD_ATTR_IMM.v3` and `FADD.f32 r1.h0, r2^, 0x0.neg`) */
    let read = |c: u8| atoms[..=nw].iter().any(|a| a.1 == c);
    let mut narrow = [(0u16, false); 2];
    for p in 0..2u8 {
        let (lo, hi) = (read(2 * p), read(2 * p + 1));
        if lo && hi {
            let src = [Val::Lane(load, 2 * p), Val::Lane(load, 2 * p + 1), u];
            narrow[usize::from(p)] = (vs_node16w(vs, Alu::F2f16, src, 2)?, true);
        } else if lo || hi {
            let c = if lo { 2 * p } else { 2 * p + 1 };
            let f = vs_node16w(vs, Alu::F2f16, [Val::Lane(load, c), u, SCALAR_F2F16], 1)?;
            narrow[usize::from(p)] = (f, false);
        }
    }
    let lane16 = |a: (u16, u8, Option<u32>)| match narrow[usize::from(a.1 / 2)] {
        (f, true) => Val::Lane(f, a.1 % 2),
        (f, false) => Val::Lane(f, 0),
    };
    /* the products, the two of one pair one two-lane product, each made
     * right before the write that first stores it (Mesa's `z * 0.25` and
     * `w * 0.125`, one `FMA.v2f16 r1, r1^, u7.w1`, after the first write's
     * selects; deqp_vlx_vec_vec4_dynsubw_dlr) */
    let mut vals = [u; MAX_WRITES + 1];
    let product = |vs: &mut Nir<'_>, vals: &mut [Val; MAX_WRITES + 1], j: usize| -> Result<(), MaliError> {
        let a = atoms[j];
        if vals[j] != u {
            return Ok(());
        }
        let Some(q) = a.2 else {
            vals[j] = lane16(a);
            return Ok(());
        };
        let (f, whole) = narrow[usize::from(a.1 / 2)];
        let mate = (j + 1..=nw).find(|&i| atoms[i].2.is_some() && atoms[i].1 == a.1 ^ 1 && vals[i] == u);
        match mate.filter(|_| whole) {
            Some(i) => {
                let (lo, hi) = if a.1 % 2 == 0 { (j, i) } else { (i, j) };
                let (hl, hh) = (half(atoms[lo].2.unwrap_or(0))?, half(atoms[hi].2.unwrap_or(0))?);
                let k = if hl == hh { hl } else { hl | (hh << 16) };
                let p = vs_node16w(vs, Alu::Fmul, [Val::Lane(f, 0), Val::Const(k), u], 2)?;
                vals[lo] = Val::Lane(p, 0);
                vals[hi] = Val::Lane(p, 1);
            }
            None => {
                let p = vs_node16w(vs, Alu::Fmul, [lane16(a), Val::Const(half(q)?), u], 1)?;
                vals[j] = Val::Lane(p, 0);
            }
        }
        Ok(())
    };
    product(vs, &mut vals, 0)?;
    /* the selects, per write, per aligned pair of the local (a vec3's third
     * lane alone), as the front end's writes stand */
    let splat = |vs: &mut Nir<'_>, v: Val| vs_node16w(vs, Alu::Vec2, [v, v, u], 2);
    let np = comps.div_ceil(2);
    let mut cur = [u; 2];
    for (j, c) in cur.iter_mut().enumerate().take(np) {
        *c = if 2 * j + 1 < comps { Val::Lane(splat(vs, vals[0])?, 0) } else { vals[0] };
    }
    for (w, &(i, _)) in writes[..nw].iter().enumerate() {
        product(vs, &mut vals, w + 1)?;
        for (j, c) in cur.iter_mut().enumerate().take(np) {
            let (c0, c1) = (2 * j, 2 * j + 1);
            let e0 = vs.alu(Alu::Icmp(Cmpf::Eq), i, Val::Const(c0 as u32), u)?;
            let nd = if c1 < comps {
                let e1 = vs.alu(Alu::Icmp(Cmpf::Eq), i, Val::Const(c1 as u32), u)?;
                let mask = vs_node16w(vs, Alu::Vec2, [e0, e1, u], 2)?;
                let t = splat(vs, vals[w + 1])?;
                NirNode {
                    kind: Kind::Alu(Alu::Bcsel),
                    src: [Val::Lane(mask, 0), Val::Lane(t, 0), *c],
                    bits: 16,
                    width: 2,
                }
            } else {
                NirNode { kind: Kind::Alu(Alu::Bcsel), src: [e0, vals[w + 1], *c], bits: 16, width: 1 }
            };
            *c = Val::Lane(vs.push_node(nd)?, 0);
        }
    }
    let mut out = [u; 4];
    for (j, &c) in cur.iter().enumerate().take(np) {
        out[2 * j] = c;
        if 2 * j + 1 < comps {
            let Val::Lane(n, 0) = c else { return Ok(None) };
            out[2 * j + 1] = Val::Lane(n, 1);
        }
    }
    Ok(Some(out))
}

/// [`vs_visit`] without the side of an `if` whose condition folds
/// ([`vs_const_cond`]) to the other one: the side [`vs_put_jnodes`] drops,
/// whose stores the loop does not carry (deqp_loops2_vs_ret_dynamic_loop_never's
/// `if (false) return coords;`, the inlined call's result slot and its
/// flag stored there only).
fn vs_visit_live(m: &Module<'_>, nodes: &[IrNode], f: &mut dyn FnMut(&IrNode)) {
    for nd in nodes {
        f(nd);
        match *nd {
            IrNode::If { cond, then_, else_ } => match vs_const_cond(m, cond) {
                Some(t) => vs_visit_live(m, m.nodes_of(if t { then_ } else { else_ }), f),
                None => {
                    vs_visit_live(m, m.nodes_of(then_), f);
                    vs_visit_live(m, m.nodes_of(else_), f);
                }
            },
            IrNode::Loop { body, .. } => vs_visit_live(m, m.nodes_of(body), f),
            _ => {}
        }
    }
}
