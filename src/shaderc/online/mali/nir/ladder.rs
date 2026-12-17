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
//! The loop being walked ([`VsLoop`]) and guarded unrolls ([`VsLadder`]).

use super::*;

/// The loop the vertex walk is in ([`Step::LoopBegin`]).
#[derive(Clone, Copy)]
pub(super) enum VsLoop {
    None,
    /// A counted loop, unrolled: its [`Step::LoopEnd`]'s index, the passes
    /// walked and the first node of the
    /// first pass (the cost bound, nir_opt_loop_unroll.c:924-925).
    Unroll {
        end: usize,
        pass: usize,
        first: usize,
        /// The trip count Mesa guesses from an array the counter
        /// subscripts (nir_fs.rs `guessed_trips`): the head test is taken
        /// while the counter is below it, its run-time bound dropped.
        guess: Option<u32>,
    },
    /// A loop Mesa keeps: its state is the walk's `kept` ([`KeptLoop`]).
    Kept,
}

/// The two 16-bit selects `v0` and `v1` of one lane write into a carried
/// pair (`bcsel(i == 0, x, p.x)`, `bcsel(i == 1, x, p.y)`: the front end's
/// run-time lane write, [`vs_kept_begin`]'s undefined pair) as one
/// two-lane select, as `nir_opt_vectorize` joins them (bi_vectorize_filter:
/// two lanes at 16 bits): the masks' `vec2` (`MKVEC.v2i16 r3, r3^.h0,
/// r4^.h0`), the value read in both lanes (`r0.h00`), the pair whole
/// (deqp_vsloop4_idx_vec2_dl_static: `MUX.v2i16 r1, r1^, r0.h00, r3^`). The
/// new nodes stand where the later select stood. Any other pair is returned
/// as it is.
pub(super) fn vs_pair_bcsel16(vs: &mut Nir<'_>, v0: Val, v1: Val) -> Result<(Val, Val), MaliError> {
    let sel = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Bcsel), src, bits: 16, width: 1 } => Some((n, src)),
            _ => None,
        },
        _ => None,
    };
    let (Some((n0, s0)), Some((n1, s1))) = (sel(vs, v0), sel(vs, v1)) else { return Ok((v0, v1)) };
    let (Val::Lane(p, 0), Val::Lane(q, 1)) = (s0[2], s1[2]) else { return Ok((v0, v1)) };
    if p != q || s0[1] != s1[1] || vs.nodes[p as usize].width != 2 || vs.nodes[p as usize].bits != 16 {
        return Ok((v0, v1));
    }
    let Val::Lane(x, c) = s0[1] else { return Ok((v0, v1)) };
    if !vs_is_icmp32(vs, s0[0]) || !vs_is_icmp32(vs, s1[0]) {
        return Ok((v0, v1));
    }
    let at = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let (Some(k0), Some(k1)) = (at(vs, n0), at(vs, n1)) else { return Err(MaliError::Defect(Defect::IrIndex)) };
    let k = k0.max(k1);
    let u = Val::Undef;
    let mask =
        vs.insert_before(k, NirNode { kind: Kind::Alu(Alu::Vec2), src: [s0[0], s1[0], u], bits: 16, width: 2 })?;
    let bc = vs.insert_before(
        k + 1,
        NirNode { kind: Kind::Alu(Alu::Vec2), src: [Val::Lane(x, c), Val::Lane(x, c), u], bits: 16, width: 2 },
    )?;
    let nd = NirNode {
        kind: Kind::Alu(Alu::Bcsel),
        src: [Val::Lane(mask, 0), Val::Lane(bc, 0), Val::Lane(p, 0)],
        bits: 16,
        width: 2,
    };
    let id = vs.insert_before(k + 2, nd)?;
    Ok((Val::Lane(id, 0), Val::Lane(id, 1)))
}

/// The passes of a guarded unroll the vertex walk is in: a mediump loop
/// that reads a uniform array by its counter under a run-time bound
/// (nir_fs.rs `uniform_read_trips`; `for (int i = 0; i < ui_four; i++) res
/// += u_arr[i];` of `shaders.indexing.uniform_array.*_dynamic_loop_read_vertex`).
/// `find_array_access_via_induction` takes the array's length as the trip
/// guess (nir_loop_analyze.c:400-427), so `partial_unroll` makes that many
/// passes and one past the end, each behind an `if` on its test of the
/// bound (`complex_unroll`, nir_opt_loop_unroll.c:338), each `if` nested in
/// the one before; nothing of the loop is left after the last. The pass
/// past the end reads past the array, Mesa's undefined read, so the lanes
/// it stores are the fp16 NaN (nir_fs.rs `past_end_lanes`). The front end's
/// `nir_opt_peephole_select` then flattens the inner `if`s
/// ([`vs_ladder_flatten`]); the outer ones stay branches, their phis
/// paired as fp16 `vec2`s (deqp_res_runtime_index_vec2_dyn_vs).
pub(in super::super) struct VsLadder<'s> {
    /// The array's length: the passes it guards, the one past the end
    /// last.
    pub(super) trips: u32,
    /// The head tests walked so far.
    pub(super) pass: u32,
    /// Each open `if`: its condition, the block before it and its then
    /// side's first block; its locals at entry are row `i` of `rows`.
    pub(super) frames: [(Val, u8, u8); super::super::nir_fs::MAX_UNROLL_ITERATIONS + 1],
    pub(super) nframes: usize,
    pub(super) rows: &'s mut [[Val; 4]],
    pub(super) nl: usize,
    /// The IR instruction being walked, and the first node it may have
    /// made ([`vs_ladder_flatten`]'s groups).
    pub(super) last: Option<u16>,
    pub(super) marked: usize,
}

/// Every float local the body `nodes` of a [`VsLadder`] loop stores is
/// mediump: Mesa carries it at fp16 (the references' `FADD.v2f16`); a
/// highp one has no reference.
pub(super) fn vs_ladder_medium(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes.iter().all(|n| match *n {
        IrNode::Instr(id) => match m.instr(id) {
            Some(&IrOp::StoreLocal { local, .. }) => {
                m.locals.get(local.0 as usize).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32)
                    || m.local_prec_of(local) == Prec::Medium
            }
            _ => true,
        },
        _ => true,
    })
}

/// The uniform array the body `nodes` of a [`VsLadder`] loop reads is
/// read one component at a time (a `float` array).
pub(super) fn vs_ladder_scalar(m: &Module<'_>, nodes: &[IrNode]) -> bool {
    nodes
        .iter()
        .any(|n| matches!(*n, IrNode::Instr(id) if matches!(m.instr(id), Some(IrOp::LoadUniformIdx { comps: 1, .. }))))
}

/// The end of a [`VsLadder`]: each open `if` closes, the innermost first.
/// The float lanes the pass past the array's end stored are the fp16 NaN
/// ([`super::super::select::PAST_END_NAN`]); the then side ends where the walk
/// is, an empty else side and the join follow, and each local lane the
/// `if` changed gets a phi of its then and else values there (`group_of`
/// and `pass_of`: the phi's own group). The phis of an aligned pair of
/// fp16 lanes are one `vec2` phi ([`vs_ladder_phi`]).
pub(super) fn vs_ladder_close(
    m: &Module<'_>,
    vs: &mut Nir<'_>,
    ld: &mut VsLadder<'_>,
    locals: &mut [[Val; 4]; MAX_LOCALS],
    group_of: &mut [u16],
    pass_of: &mut [u8],
) -> Result<(), MaliError> {
    let nl = ld.nl;
    while let Some(i) = ld.nframes.checked_sub(1) {
        ld.nframes = i;
        let (cond, before, then_first) = ld.frames[i];
        let entry = &ld.rows[i * nl..(i + 1) * nl];
        if i as u32 == ld.trips {
            for (l, lanes) in locals.iter_mut().enumerate().take(nl) {
                if m.locals.get(l).is_none_or(|d| d.ty.scalar != ir::ScalarType::F32) {
                    continue;
                }
                for (c, v) in lanes.iter_mut().enumerate() {
                    if *v != entry[l][c] {
                        *v = Val::Const(super::super::select::PAST_END_NAN);
                    }
                }
            }
        }
        let then_last = vs.cur;
        let else_first = vs.new_block(before)?;
        let after = vs.new_block(before)?;
        vs.cur = after;
        let first = vs.n;
        for l in 0..nl {
            let mut c = 0;
            while c < 4 {
                let (t, e) = (locals[l][c], entry[l][c]);
                if t == e {
                    c += 1;
                    continue;
                }
                let pair = c % 2 == 0 && c + 1 < 4 && locals[l][c + 1] != entry[l][c + 1];
                let made = if pair { vs_ladder_phi(vs, [t, locals[l][c + 1]], [e, entry[l][c + 1]])? } else { None };
                match made {
                    Some(id) => {
                        locals[l][c] = Val::Lane(id, 0);
                        locals[l][c + 1] = Val::Lane(id, 1);
                        c += 2;
                    }
                    None => {
                        let bits = [t, e].iter().find_map(|v| match *v {
                            Val::Lane(n, _) => Some(vs.nodes[n as usize]),
                            _ => None,
                        });
                        /* one lane of a pair's node: a phi of one lane
                         * reads its register whole, no reference */
                        let (bits, wide) = bits.map_or((32, false), |nd| (nd.bits, nd.width == 2));
                        if bits == 16 && wide {
                            return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
                        }
                        let src = [vs_ladder_const(t, bits)?, vs_ladder_const(e, bits)?, Val::Undef];
                        let id = vs.push_node(NirNode { kind: Kind::Phi, src, bits, width: 1 })?;
                        locals[l][c] = Val::Lane(id, 0);
                        c += 1;
                    }
                }
            }
        }
        for n in first..vs.n {
            group_of[n] = 0xF000 | i as u16;
            pass_of[n] = i as u8;
        }
        let seq = vs.nseq;
        vs.nseq += 1;
        if vs.nifs == MAX_IFS {
            return Err({ std::eprintln!("CFTRACE LoopVertex {}:{}", file!(), line!()); MaliError::LoopVertex });
        }
        vs.ifs[vs.nifs] = IfRegion {
            cond,
            before,
            then_first,
            then_last,
            else_first,
            else_last: else_first,
            after,
            live: true,
            guard: false,
            brk: None,
            seq,
            single: false,
            inot: false,
        };
        vs.nifs += 1;
    }
    Ok(())
}

/// A walk constant as a phi of `bits` takes it: an fp16 phi's constant is
/// its half (the NaN of the pass past the end, `0x7E00`).
pub(super) fn vs_ladder_const(v: Val, bits: u8) -> Result<Val, MaliError> {
    match v {
        Val::Const(c) if bits == 16 => {
            select::f16_exact(c).map(|h| Val::Const(u32::from(h))).ok_or(MaliError::Fp16Inexact)
        }
        v => Ok(v),
    }
}

/// The `vec2` phi of two fp16 lanes whose then values `t` and else values
/// `e` are each the low and high half of one value (a two-lane node, an
/// fp16 uniform's word) or two constants, or None.
pub(super) fn vs_ladder_phi(vs: &mut Nir<'_>, t: [Val; 2], e: [Val; 2]) -> Result<Option<u16>, MaliError> {
    let word = |vs: &Nir<'_>, v: [Val; 2]| -> Result<Option<Val>, MaliError> {
        Ok(match v {
            [Val::Const(a), Val::Const(b)] => {
                let h = |c| select::f16_exact(c).map(u32::from).ok_or(MaliError::Fp16Inexact);
                Some(Val::Const(h(a)? | h(b)? << 16))
            }
            /* a two-lane node's lanes, or an fp16 uniform's two lanes of
             * one word (an array element's first two) */
            [Val::Lane(n, c), Val::Lane(m, d)] if n == m && c % 2 == 0 && d == c + 1 => match vs.nodes[n as usize] {
                NirNode { kind: Kind::Alu(_) | Kind::Phi, bits: 16, width: 2, .. } if c == 0 => Some(Val::Lane(n, 0)),
                NirNode { kind: Kind::Uniform { .. }, bits: 16, .. } => Some(Val::Lane(n, c)),
                _ => None,
            },
            _ => None,
        })
    };
    let (Some(a), Some(b)) = (word(vs, t)?, word(vs, e)?) else { return Ok(None) };
    Ok(Some(vs.push_node(NirNode { kind: Kind::Phi, src: [a, b, Val::Undef], bits: 16, width: 2 })?))
}

/// The GL front end's `nir_opt_peephole_select` over a [`VsLadder`]'s
/// `if`s (gl_nir_linker.c:94-99, [`PEEPHOLE_LIMIT_GL`], uniform reads
/// allowed), counting a vector operation once a pair of fp16 lanes
/// (`group_of` and `pass_of`, as the fragment walk's `uni_vec16`), then
/// bifrost's, which takes no uniform read. Measured: the vec2 ladder of
/// deqp_res_runtime_index_vec2_dyn_vs flattens its last two passes and
/// the one past the end; the first two keep their branches. A `float`
/// array's ladder (`scalar`) takes no uniform read in the front end's call
/// either, as the fragment walk's `uni_read16`: only the pass past the end
/// flattens, in bifrost's (deqp_res_runtime_index_float_loopdyn_vs).
pub(super) fn vs_ladder_flatten(vs: &mut Nir<'_>, group_of: &[u16], pass_of: &[u8], scalar: bool) {
    /* the walk's dead nodes (each fp16 element's `f2f32`) are gone by
     * then (`nir_opt_dce` in the same loop, gl_nir_linker.c:81) */
    dce(vs, None);
    vs.peephole_select(PEEPHOLE_LIMIT_GL, !scalar, &[false; MAX_IFS], Some((group_of, pass_of)));
    vs.peephole_select(PEEPHOLE_LIMIT, false, &[false; MAX_IFS], None);
}

/// The halves `v0` and `v1` as the pair a kept loop's phi takes from the
/// latch ([`vs_kept_end`]): the two-lane node they are, else their `vec2`
/// put at `at` in the order (the place after the body's last store to
/// their local, before the counter's step: deqp_loops_vs_for_uni's
/// `MKVEC.v2i16` pair before `IADD_IMM.i32 r2, r2^, #0x1`), or at the end
/// when the body stores no other way.
pub(super) fn vs_latch_vec16(vs: &mut Nir<'_>, v0: Val, v1: Val, at: usize) -> Result<Val, MaliError> {
    if let (Val::Lane(n, 0), Val::Lane(m, 1)) = (v0, v1) {
        if n == m && vs.nodes[n as usize].width == 2 && vs.nodes[n as usize].bits == 16 {
            return Ok(v0);
        }
    }
    let nd = NirNode { kind: Kind::Alu(Alu::Vec2), src: [v0, v1, Val::Undef], bits: 16, width: 2 };
    let id = if at < vs.len { vs.insert_before(at, nd)? } else { vs.push_node(nd)? };
    Ok(Val::Lane(id, 0))
}

/// The operands of a mediump `a < b` in a kept loop whose lanes are 16-bit
/// values ([`vs_lane16`]: the fp16 counter's phi or its step, an fp16
/// uniform's lane): Mesa's 16-bit compare of the fp16 counter
/// (`FCMP_OR.v2f16.ge.m1 r1, r2.h00, u6.w0.h00`, the head's inverse,
/// deqp_loops4_vs_for_uni_basic_mediump_float; the do-while's, of the
/// stepped counter, deqp_loops4_vs_do_uni_basic_lowp_float).
/// None for any other compare, which keeps the fp32 walk.
pub(super) fn vs_kept_cmp16(vs: &Nir<'_>, w: &Walk<'_>, s: &[ir::Src; 3]) -> Option<[Val; 2]> {
    let x = vs_lane16(vs, lane(w, s[0], 0), false)?;
    let y = vs_lane16(vs, lane(w, s[1], 0), false)?;
    (vs_is_f16(vs, x) && vs_is_f16(vs, y)).then_some([x, y])
}

/// Node list `nodes` (a loop body) loads local `l` somewhere.
pub(super) fn reads_local(m: &Module<'_>, nodes: &[IrNode], l: usize) -> bool {
    nodes.iter().any(|nd| match *nd {
        IrNode::Instr(id) => matches!(m.instr(id), Some(IrOp::LoadLocal { local, .. }) if local.0 as usize == l),
        IrNode::If { then_, else_, .. } => reads_local(m, m.nodes_of(then_), l) || reads_local(m, m.nodes_of(else_), l),
        IrNode::Loop { body, .. } => reads_local(m, m.nodes_of(body), l),
        _ => false,
    })
}
