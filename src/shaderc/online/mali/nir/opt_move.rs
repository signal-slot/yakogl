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
//! `nir_opt_move` and the moves of compares and fp16 members.

use super::*;

/// The 16-bit `vec2`s that rebuild one mediump matrix member's column
/// from its one-word narrowings (`group` names the column's load,
/// [`vs_member_lane16`]) stand together, in their order, right before the
/// first reader of any of them in their block: lower_precision's `f2fmp`
/// of the whole column is one 16-bit vector whose pairs the back end
/// cuts into `MKVEC.v2i16`s where the vector stood
/// (deqp_vsuniarr2_struct_mat4_arr: a column's two `MKVEC.v2i16` before
/// its two `FMAX.v2f16`).
pub(super) fn rebuild_together(vs: &mut Nir<'_>, group: &dyn Fn(&Nir<'_>, u16) -> Option<u16>) {
    let reads = |vs: &Nir<'_>, u: u16, id: u16| {
        let nd = vs.nodes[u as usize];
        nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n == id))
    };
    let pos = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let mut done = [u16::MAX; 64];
    let mut nd = 0;
    let mut k = 0;
    while k < vs.len {
        let Some(col) = group(vs, vs.order[k]) else {
            k += 1;
            continue;
        };
        if done[..nd].contains(&col) || nd == done.len() {
            k += 1;
            continue;
        }
        done[nd] = col;
        nd += 1;
        let block = vs.block[vs.order[k] as usize];
        /* a column's pairs: two for a mat4's, one for a mat2's */
        let mut members = [0u16; 4];
        let mut nm = 0;
        for j in k..vs.len {
            let id = vs.order[j];
            if group(vs, id) == Some(col) && vs.block[id as usize] == block && nm < members.len() {
                members[nm] = id;
                nm += 1;
            }
        }
        let members = &members[..nm];
        let first = (k + 1..vs.len)
            .find(|&j| group(vs, vs.order[j]) != Some(col) && members.iter().any(|&g| reads(vs, vs.order[j], g)));
        let Some(f) = first.filter(|&f| vs.block[vs.order[f] as usize] == block) else {
            k += 1;
            continue;
        };
        /* every member's sources stand before the reader */
        let ready = members.iter().all(|&g| {
            let nd = vs.nodes[g as usize];
            nd.src[..nd.arity()].iter().all(|v| match *v {
                Val::Lane(n, _) | Val::Pair(n, _) => pos(vs, n).is_none_or(|p| p < f),
                _ => true,
            })
        });
        if !ready {
            k += 1;
            continue;
        }
        /* each member, in order, taken out and put right before the reader */
        let reader = vs.order[f];
        for &g in members {
            let (Some(p), Some(_)) = (pos(vs, g), pos(vs, reader)) else { continue };
            vs.order.copy_within(p + 1..vs.len, p);
            let r = pos(vs, reader).unwrap_or(vs.len - 1);
            vs.order.copy_within(r..vs.len - 1, r + 1);
            vs.order[r] = g;
        }
        k += 1;
    }
}

/// `nir_opt_move_block` (nir_opt_move.c:46-118) over the one block: walked
/// backwards, each movable instruction is inserted before its first user;
/// an instruction already just before that user stays and keeps its own
/// index, so a later one that shares the user goes after it.
/// The narrowings of a mediump matrix member's column ([`vs_is_member16`])
/// stand together right before the first reader of any of them in their
/// block: lower_precision puts one `f2fmp` of the column where the mediump
/// operation reads the member, not where the walk loads it, and
/// `nir_lower_alu_width` cuts it into its pairs in place
/// (deqp_vsuniarr_unused_mat2: a column's two `V2F32_TO_V2F16` before its
/// two `FADD_IMM.v2f16`, column 0 first).
pub(super) fn move_members16(vs: &mut Nir<'_>) {
    let column = |vs: &Nir<'_>, id: u16| match vs.nodes[id as usize].src[0] {
        Val::Lane(n, _) if vs_is_member16(vs, id) => Some(n),
        _ => None,
    };
    let reads = |vs: &Nir<'_>, u: u16, id: u16| {
        let nd = vs.nodes[u as usize];
        nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n == id))
    };
    /* each column once, in the order its first narrowing stands */
    let mut done = [u16::MAX; 64];
    let mut nd = 0;
    let mut k = 0;
    while k < vs.len {
        let Some(col) = column(vs, vs.order[k]) else {
            k += 1;
            continue;
        };
        if done[..nd].contains(&col) || nd == done.len() {
            k += 1;
            continue;
        }
        done[nd] = col;
        nd += 1;
        let group = |vs: &Nir<'_>, j: usize| column(vs, vs.order[j]) == Some(col);
        let block = vs.block[vs.order[k] as usize];
        /* the first reader of any narrowing of this column */
        let first = (k + 1..vs.len)
            .find(|&j| !group(vs, j) && (k..j).any(|g| group(vs, g) && reads(vs, vs.order[j], vs.order[g])));
        let Some(f) = first.filter(|&f| vs.block[vs.order[f] as usize] == block) else {
            k += 1;
            continue;
        };
        /* the group's members before `f`, kept in their order, then the
         * rest of the nodes before `f` */
        let mut moved = [0u16; 8];
        let mut nm = 0;
        let mut w = k;
        for j in k..f {
            let id = vs.order[j];
            if group(vs, j) && nm < moved.len() {
                moved[nm] = id;
                nm += 1;
            } else {
                vs.order[w] = id;
                w += 1;
            }
        }
        vs.order[w..f].copy_from_slice(&moved[..nm]);
        /* `k` holds the next node now (or this group, when nothing stood
         * between it and its reader) */
    }
}

pub(super) fn opt_move(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    move_before_users(vs, scratch, Kind::movable)
}

/// The comparisons and copies a vertex shader's `nir_opt_move` runs move
/// (`nir_move_comparisons`, `nir_move_copies`; `nir_alu_instr_is_comparison`,
/// nir.c:3292-3314, the `_pan` forms included).
fn vs_compare(k: Kind) -> bool {
    matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i | Alu::Vec2))
}

/// The first of the two `nir_opt_move` runs of a vertex shader: the
/// postprocess one (bifrost_nir.c:885-890, `bifrost_postprocess_nir`),
/// which moves `load_ubo`, comparisons and copies but no `load_input`.
/// [`move_all`] is the second: a flattened `if`'s compare and the
/// attribute load of its side share the select as their first user, this
/// run puts the compare right before it and that one the load between
/// them, so the compare stands first (dEQP-GLES2
/// attribute_location.bind_aliasing.cond_float,
/// deqp_misc3_bind_hp_cond_float: `FCMP_OR.f32.ne.m1`, then `LD_ATTR_IMM`,
/// then `CSEL.u32.eq`). Only the 32-bit compares and the one-lane 16-bit
/// ones of [`vs_scalar16`] take part here. The uniform loads do not: the walk's vectors are already cut
/// into lanes, so a uniform's first user here is not the one the run met
/// in Mesa's vector NIR, and one run of them gives Mesa's order
/// (sel_u_attr_fma: `b`'s `LD_ATTR_IMM` before `a`'s). The 16-bit pairs
/// do not either, nor a compare a 16-bit node reads: they and their
/// readers are `nir_opt_vectorize`'s (:352), made in the compile after
/// this run, which moved their scalar halves through other first users
/// (deqp_vs16ref_bcmp_eq_bvec3's `ICMP_OR.v2u16.eq.m1` pair before its
/// `LSHIFT_AND.v2i16`, deqp_vsloop4_idx_vec2_dl_static's two
/// `ICMP_OR.u32.eq.m1` before their `MKVEC.v2i16`, in the order one run
/// gives).
pub(super) fn vs_move_postprocess(vs: &mut Nir<'_>, scratch: &Arena<'_>) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| {
        let nd = vs.nodes[id as usize];
        vs_compare(nd.kind)
            && ((nd.bits == 32 && vs.uses(id).all(|(u, _)| vs.nodes[u as usize].bits == 32)) || vs_scalar16(vs, id))
            && !vs_by_cap(vs, id)
    })?;
    let mut k = 0;
    while k < vs.len {
        let top = vs.order[k];
        k += 1;
        vs_move_bvec_chain(vs, top);
    }
    Ok(())
}

/// An item of [`vs_move_bvec_chain`]'s model: a node, or one lane of a
/// 16-bit compare pair (`HALF`).
#[derive(Clone, Copy, PartialEq, Eq)]
struct ChainItem {
    id: u16,
    lane: u8,
}

const WHOLE: u8 = u8::MAX;

/// The postprocess `nir_opt_move` run over a `bvecN == bvecN` /
/// `bvecN != bvecN` of two 16-bit float compares whose last merge is `top`
/// (`ball_iequal` / `bany_inequal`, cut last lane first by
/// `lower_reduction`, nir_lower_alu_width.c:96-126: `ieq` of lane n-1, of
/// lane n-2, their `iand`, `ieq` of lane n-3, its `iand`, ...).
///
/// At that run each side's compare is cut into two-lane chunks
/// (nir_lower_alu_width.c:393-432): a chunk whose two lanes read one
/// aligned source pair stays one 16-bit pair, any other is two scalar
/// compares (`alu_is_swizzled_in_bounds`), which `nir_opt_vectorize` joins
/// only after this run, where the earlier of the two stood
/// (nir_opt_vectorize.c:560, after `alu1`). The walk's pairs do not
/// record that: they are made by source pair already. So the run is
/// modelled on the items Mesa has, in its order (the first side's chunks,
/// the second's, then the chain), each pair put back where its earliest
/// item ends. deqp_vs16ref_bcmp_eq_bvec4 (Mesa 26.2.1's NIR with
/// `NIR_DEBUG=print_vs`): `a_in0.wzyx`'s chunks are the pairs of `zw` and
/// `xy`, `a_in1.yzwx`'s are four scalars; after the run and the vectorize
/// the order is `a_in1.zw`, `a_in0.xy`, `ieq` of lane 2, `a_in1.xy`, `ieq`
/// of lane 3, `iand`, `a_in0.zw`, ..., from which the compile's run
/// ([`move_all`]) gives `FCMP_OR.v2f16` of `a_in1.xy` before `a_in0.xy`'s.
/// A chain whose nodes are read from outside it, or whose sources stand
/// among its nodes, is left as it is.
fn vs_move_bvec_chain(vs: &mut Nir<'_>, top: u16) {
    let merge = |vs: &Nir<'_>, id: u16, op: Kind| {
        let nd = vs.nodes[id as usize];
        nd.kind == op && nd.bits == 16 && nd.width == 1
    };
    let op = vs.nodes[top as usize].kind;
    if !matches!(op, Kind::Alu(Alu::Iand | Alu::Ior)) || !merge(vs, top, op) {
        return;
    }
    if vs.uses(top).any(|(u, _)| merge(vs, u, op)) {
        return;
    }
    /* lanes[k]: the compare of lane k; merges[0] is `top`, the last */
    let mut lanes = [0u16; 4];
    let mut merges = [0u16; 3];
    let (mut n, mut nm) = (0usize, 0usize);
    let mut cur = top;
    loop {
        if nm == merges.len() || n + 2 > lanes.len() {
            return;
        }
        merges[nm] = cur;
        nm += 1;
        let nd = vs.nodes[cur as usize];
        let (Val::Lane(a, 0), Val::Lane(b, 0)) = (nd.src[0], nd.src[1]) else { return };
        lanes[n] = b;
        n += 1;
        if merge(vs, a, op) {
            cur = a;
        } else {
            lanes[n] = a;
            n += 1;
            break;
        }
    }
    let lanes = &lanes[..n];
    let merges = &merges[..nm];
    let block = vs.block[top as usize];
    /* each merge but the last is read once, by the next */
    if merges[1..].iter().any(|&m| vs.uses(m).count() != 1) {
        return;
    }
    let fcmp16 = |vs: &Nir<'_>, v: Val| match v {
        Val::Lane(p, h) => {
            let nd = vs.nodes[p as usize];
            matches!(nd.kind, Kind::Alu(Alu::Fcmp(_))) && nd.bits == 16 && h < nd.width
        }
        _ => false,
    };
    for &e in lanes {
        let nd = vs.nodes[e as usize];
        if !matches!(nd.kind, Kind::Alu(Alu::Icmp(Cmpf::Eq | Cmpf::Ne)))
            || nd.bits != 16
            || nd.width != 1
            || vs.uses(e).count() != 1
            || !fcmp16(vs, nd.src[0])
            || !fcmp16(vs, nd.src[1])
        {
            return;
        }
    }
    let half = |s: usize, k: usize| match vs.nodes[lanes[k] as usize].src[s] {
        Val::Lane(p, h) => ChainItem { id: p, lane: h },
        _ => ChainItem { id: u16::MAX, lane: 0 },
    };
    /* every lane of every compare is read once, by the chain */
    let mut halves = [ChainItem { id: 0, lane: 0 }; 8];
    for s in 0..2 {
        for k in 0..n {
            let h = half(s, k);
            if halves[..s * n + k].contains(&h) {
                return;
            }
            halves[s * n + k] = h;
        }
    }
    for h in &halves[..2 * n] {
        if vs.uses(h.id).any(|(u, _)| !lanes.contains(&u)) {
            return;
        }
    }
    /* Mesa's items in its order: each side's chunks, then the chain */
    let mut items = [ChainItem { id: 0, lane: 0 }; 16];
    let mut m = 0;
    for s in 0..2 {
        let mut c = 0;
        while c < n {
            let (a, b) = (half(s, c), if c + 1 < n { Some(half(s, c + 1)) } else { None });
            match b {
                Some(b) if b.id == a.id => {
                    items[m] = ChainItem { id: a.id, lane: WHOLE };
                    m += 1;
                }
                Some(b) => {
                    items[m] = a;
                    items[m + 1] = b;
                    m += 2;
                }
                None => {
                    items[m] = a;
                    m += 1;
                }
            }
            c += 2;
        }
    }
    items[m] = ChainItem { id: lanes[n - 1], lane: WHOLE };
    m += 1;
    for k in (0..n - 1).rev() {
        items[m] = ChainItem { id: lanes[k], lane: WHOLE };
        items[m + 1] = ChainItem { id: merges[k.min(n - 2)], lane: WHOLE };
        m += 2;
    }
    let items = &items[..m];
    /* the items an item's value is read by */
    let reads = |user: ChainItem, it: ChainItem| -> bool {
        if user.lane != WHOLE {
            return false;
        }
        let nd = vs.nodes[user.id as usize];
        nd.src[..nd.arity()].iter().any(|v| match *v {
            Val::Lane(p, h) => p == it.id && (it.lane == WHOLE || it.lane == h),
            _ => false,
        })
    };
    let movable = |it: ChainItem| !merges.contains(&it.id);
    /* `nir_opt_move_block` ([`move_before_users_by`]) over the items */
    let mut seq = [0u8; 16];
    for (i, s) in seq[..m].iter_mut().enumerate() {
        *s = i as u8;
    }
    let mut index = [0u32; 16];
    let mut next = 1u32;
    let mut pos = m;
    while pos > 0 {
        pos -= 1;
        let it = seq[pos] as usize;
        index[it] = next;
        next += 1;
        if !movable(items[it]) {
            continue;
        }
        let mut first: Option<usize> = None;
        for at in pos + 1..m {
            let u = seq[at] as usize;
            if reads(items[u], items[it]) && first.is_none_or(|f| index[u] > index[seq[f] as usize]) {
                first = Some(at);
            }
        }
        let Some(mut f) = first else { continue };
        let fi = index[seq[f] as usize];
        while f > 0 && index[seq[f - 1] as usize] == fi && seq[f - 1] as usize != it {
            f -= 1;
        }
        if f > 0 && seq[f - 1] as usize == it {
            continue;
        }
        seq.copy_within(pos + 1..f, pos);
        seq[f - 1] = it as u8;
        index[it] = fi;
    }
    /* each pair where its first item ends (`nir_opt_vectorize`) */
    let mut placed = [0u16; 16];
    let mut np = 0;
    for &s in &seq[..m] {
        let id = items[s as usize].id;
        if !placed[..np].contains(&id) {
            placed[np] = id;
            np += 1;
        }
    }
    let placed = &placed[..np];
    /* the slots the chain's nodes hold, one block, nothing between them
     * reading them and nothing they read standing after the first */
    let pos_of = |vs: &Nir<'_>, id: u16| vs.order[..vs.len].iter().position(|&o| o == id);
    let mut lo = usize::MAX;
    let mut hi = 0;
    for &id in placed {
        let Some(p) = pos_of(vs, id) else { return };
        if vs.block[id as usize] != block {
            return;
        }
        lo = lo.min(p);
        hi = hi.max(p);
    }
    for p in lo..=hi {
        let id = vs.order[p];
        if placed.contains(&id) {
            let nd = vs.nodes[id as usize];
            let late = nd.src[..nd.arity()].iter().any(|v| match *v {
                Val::Lane(x, _) | Val::Pair(x, _) => !placed.contains(&x) && pos_of(vs, x).is_none_or(|q| q >= lo),
                _ => false,
            });
            if late {
                return;
            }
        } else if placed.iter().any(|&r| vs.uses(r).any(|(u, _)| u == id)) {
            return;
        }
    }
    let mut j = 0;
    for p in lo..=hi {
        if placed.contains(&vs.order[p]) {
            vs.order[p] = placed[j];
            j += 1;
        }
    }
}

/// Node `id` is a 16-bit float compare that stays one lane, read only by
/// one-lane 16-bit operations: `nir_opt_vectorize` pairs neither it nor
/// its readers, so the postprocess run moves it as it is, right before its
/// first user, as it moves a 32-bit one. Two such compares that share that
/// user swap at this run and swap back at [`move_all`]'s, so they keep the
/// source's order (deqp_vs16ref_xor_bool's `in0 ^^ in1`, Mesa 26.2.1's NIR
/// with `NIR_DEBUG=print_vs`: after the postprocess `nir_opt_move` the
/// `flt` of `a_in1.x` stands before the one of `a_in0.z`, after the
/// compile's run behind it again; `FCMP_OR.v2f16.lt.m1 r0` of `a_in0.z`,
/// then `r1` of `a_in1.x`, then `LSHIFT_XOR.v2i16`).
///
/// A compare made a pair is not one: the pairs of a `bvecN ==` chain stand
/// where the run left Mesa's chunks and scalar halves, which
/// [`vs_move_bvec_chain`] models.
fn vs_scalar16(vs: &Nir<'_>, id: u16) -> bool {
    let nd = vs.nodes[id as usize];
    matches!(nd.kind, Kind::Alu(Alu::Fcmp(_)))
        && nd.bits == 16
        && nd.width == 1
        && vs.uses(id).next().is_some()
        && vs.uses(id).all(|(u, _)| {
            let r = vs.nodes[u as usize];
            matches!(r.kind, Kind::Alu(_)) && r.bits == 16 && r.width == 1
        })
}

/// Node `id` is a kept loop's pass-counter node ([`Nir::cap_nodes`],
/// [`Nir::cap_head`]) or read beside one: the `ior` of the loop's own
/// compare and the counter's is the cap's, which Mesa has not (its loop
/// tests its compare alone), so the two compares keep the order one run
/// gives them (deqp_loops_vs_float_uni with the loop cap: `ICMP_OR.s32.lt.m1`
/// of the counter, then the loop's `FCMP_OR.f32.ge.m1`).
fn vs_by_cap(vs: &Nir<'_>, id: u16) -> bool {
    let caps = || vs.cap_nodes[..vs.ncap as usize].iter().chain(&vs.cap_head[..vs.ncap_head as usize]);
    let is_cap = |n: u16| caps().any(|&c| c == n);
    is_cap(id)
        || vs.uses(id).any(|(u, _)| {
            let r = vs.nodes[u as usize];
            r.src[..r.arity()].iter().any(|v| matches!(*v, Val::Lane(n, _) | Val::Pair(n, _) if n != id && is_cap(n)))
        })
}

/// [`opt_move`] of the comparisons (`nir_move_comparisons`,
/// bifrost_nir.c:375-381; nir_opt_sink.c:94-95) over a mediump shader's
/// flattened ladder, one block (nir_fs.rs `guarded16`): each compare stands
/// right before the first select that reads it, so the passes' compares
/// come innermost first (cflow_71_deadloop.expect.json: `FCMP_OR.v2f16.ge`
/// of pass 7 before its `MUX.v2i16`, the constants pushed in that order,
/// `u3.w0` = (7.0, 7.0), `u3.w1` = (6.0, 6.0), `u4.w0` = (4.0, 5.0)).
/// An integer compare moves the same way (`nir_alu_instr_is_comparison`,
/// nir.c:3292-3314: `ilt`, `ult`, `ige`, `uge`, `ieq`, `ine` beside the
/// float ones): deqp_intval_reslib_bvec_fs's `bvec3 == bvec3`, each
/// `ICMP_OR.v2u16` right before the `LSHIFT_AND.v2i16` that reads it, and
/// the `FCMP_OR.v2f16` of the pair before the first of those.
/// A `b2i32` is a copy to the pass (nir_opt_sink.c:72, `nir_move_copies`)
/// and moves the same way (deqp_intval_reslib_mixed_fs's `CSEL.u32.eq` right
/// before the compare that reads it); so is a `vec2` of fp16 halves, moved
/// with `copies` (deqp_intval_opfs_sub_assign_ivec2_lowp's `MKVEC.v2i16`
/// right before the `FMA.v2f16` that reads it).
///
/// Mesa runs the pass twice on a fragment shader: at the link
/// (bifrost_nir.c:889-890, on the linker's NIR) and at the compile (:380-381,
/// after the bool lowering). Two compares that share a first user swap at
/// each run (the later one is already in place and keeps its index, the
/// earlier lands between), so the final order is the original one
/// (deqp_intval_opfs_logical_xor's two `FCMP_OR.v2f16` before the
/// `LSHIFT_XOR`, measured on Mesa 26.2.1's per-pass NIR with
/// `NIR_DEBUG=print_fs`); a caller that models both runs calls this twice.
pub(in super::super) fn move_compares(vs: &mut Nir<'_>, scratch: &Arena<'_>, copies: bool) -> Result<(), MaliError> {
    /* `uge_pan` / `ult_pan` are comparisons too (nir.c:3292-3314):
     * `nir_lower_idiv`'s two `ICMP_OR.u32.ge` each right before the `CSEL`
     * that reads it (deqp_intval_opvs_div_ivec2_highp) */
    if copies {
        move_before_users(vs, scratch, |k| {
            matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i | Alu::Vec2))
        })
    } else {
        move_before_users(vs, scratch, |k| {
            matches!(k, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i))
        })
    }
}

/// [`move_compares`]'s second run, the compile's (bifrost_nir.c:380-381),
/// after `pan_nir_lower_bool_to_bitsize`: a 32-bit compare that a 16-bit
/// mask operation reads second is read through the `i2i16` that pass puts
/// right before the operation (`make_sources_canonical`, the first
/// source's width), not a comparison, so the compare's first user is no
/// comparison's and it keeps its place, while the 16-bit compares sink to
/// the operation (deqp_fsintres_vcomb_int_bool_bvec2: `ICMP_OR.u32.eq.m1`
/// of `bvec2(int, ..).x`, then `FCMP_OR.v2f16.ne.m1` and `ICMP_OR.v2u16.eq
/// .m1` of `.y`, then `LSHIFT_AND.v2i16`).
pub(in super::super) fn move_compares_late(
    vs: &mut Nir<'_>,
    scratch: &Arena<'_>,
    copies: bool,
) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| {
        let nd = vs.nodes[id as usize];
        let kind = match nd.kind {
            Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_) | Alu::B2i) => true,
            Kind::Alu(Alu::Vec2) => copies,
            _ => false,
        };
        let narrowed = nd.bits == 32
            && matches!(nd.kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ucmp(_)))
            && vs.uses(id).next().is_some()
            && vs.uses(id).all(|(u, _)| {
                let r = vs.nodes[u as usize];
                matches!(r.kind, Kind::Alu(Alu::Iand | Alu::Ior | Alu::Ixor))
                    && r.bits == 16
                    && r.src[1] == Val::Lane(id, 0)
                    && r.src[0] != Val::Lane(id, 0)
            });
        kind && !narrowed
    })
}

/// `nir_opt_move_block` of the instructions `movable` takes ([`opt_move`]).
pub(super) fn move_before_users(
    vs: &mut Nir<'_>,
    scratch: &Arena<'_>,
    movable: fn(Kind) -> bool,
) -> Result<(), MaliError> {
    move_before_users_by(vs, scratch, &|vs, id| movable(vs.nodes[id as usize].kind))
}

/// [`move_before_users`] of the nodes `movable` takes by more than their
/// kind.
pub(super) fn move_before_users_by(
    vs: &mut Nir<'_>,
    scratch: &Arena<'_>,
    movable: &dyn Fn(&Nir<'_>, u16) -> bool,
) -> Result<(), MaliError> {
    let index = scratch.alloc_filled(MAX_NODES, 0u32).map_err(|_| MaliError::OutOfScratch)?;
    let mut next = 1u32;
    let mut pos = vs.len;
    while pos > 0 {
        pos -= 1;
        let id = vs.order[pos];
        index[id as usize] = next;
        next += 1;
        if !movable(vs, id) {
            continue;
        }
        /* the first user: the user with the largest index. A loop
         * header's phi is no user here: it stands before the latch value
         * it reads (`nir_opt_move` moves within a block, and skips a phi;
         * deqp_loops_vs_for_uni's `MKVEC.v2i16` of the latch) */
        let mut first: Option<usize> = None;
        for (u, _) in vs.uses(id) {
            if vs.nodes[u as usize].kind == Kind::Phi {
                continue;
            }
            let at = vs.order[..vs.len].iter().position(|&x| x == u).ok_or(MaliError::Defect(Defect::IrIndex))?;
            if first.is_none_or(|f| index[u as usize] > index[vs.order[f] as usize]) {
                first = Some(at);
            }
        }
        let Some(mut f) = first else { continue };
        let fi = index[vs.order[f] as usize];
        while f > 0 && index[vs.order[f - 1] as usize] == fi && vs.order[f - 1] != id {
            f -= 1;
        }
        if f > 0 && vs.order[f - 1] == id {
            /* already before its user: it keeps its own index
             * (nir_opt_move.c:91-92, `continue` before the index is taken),
             * so an earlier instruction with the same user lands between it
             * and the user */
            continue;
        }
        /* remove from `pos`, insert before `f` (f > pos) */
        vs.order.copy_within(pos + 1..f, pos);
        vs.order[f - 1] = id;
        index[id as usize] = fi;
        if matches!(vs.nodes[id as usize].kind, Kind::Input { .. }) {
            let k = f - 1;
            if k > 0 && matches!(vs.nodes[vs.order[k - 1] as usize].kind, Kind::Input { .. }) {
                vs.note(Prod::SharedFirstUse);
            }
        }
    }
    Ok(())
}

/// The `load_const`s node `id` reads that [`move_all`] places, one key each
/// (the constant's width and bits): the ones a lowering pass makes right
/// where the node stands, the 32-bit zero every `load_input` reads as its
/// offset and `b2f32`'s 1.0 and 0.0. A literal of the source is not one:
/// glsl_to_nir emits it where its operand is evaluated, which the order
/// does not record (the builtin population's `ffma(a, 0.25, b)` keeps its
/// two loads in Mesa's order only without it).
fn const_keys(vs: &Nir<'_>, id: u16, out: &mut [u64; 2]) -> usize {
    let nd = vs.nodes[id as usize];
    let mut n = 0;
    let mut push = |k: u64, n: &mut usize| {
        if *n < out.len() && !out[..*n].contains(&k) {
            out[*n] = k;
            *n += 1;
        }
    };
    let key = |bits: u8, v: u32| (u64::from(bits) << 32) | u64::from(v);
    match nd.kind {
        /* `load_input`'s offset, the 32-bit zero */
        Kind::Input { .. } => push(key(32, 0), &mut n),
        /* `b2f32` is `bcsel_pan(c, 1.0, 0.0)` after
         * `pan_nir_lower_bool_to_bitsize` */
        Kind::Alu(Alu::B2f) if nd.bits == 32 => {
            push(key(32, 0x3f80_0000), &mut n);
            push(key(32, 0), &mut n);
        }
        _ => {}
    }
    n
}

/// `nir_opt_move` with `move_all` (bifrost_nir.c:375-381; nir_opt_move.c,
/// as [`move_before_users_by`]) over the order: the nodes `movable` takes
/// and the `load_const`s of [`const_keys`], each of which stands right
/// before the first node that reads it (where the lowering and `nir_opt_cse`
/// leave it) and moves like the others. The constants make no node here;
/// they decide which node is already right before its user
/// (deqp_vs16ref_cmp_eq_mediump_vec3: `b2f`'s 1.0 between the first `feq`
/// and its `bcsel_pan`, so the `feq` moves, takes its user's index, and the
/// two loads before it keep their order).
pub(super) fn move_all(
    vs: &mut Nir<'_>,
    scratch: &Arena<'_>,
    movable: &dyn Fn(&Nir<'_>, u16) -> bool,
) -> Result<(), MaliError> {
    const NONE: u16 = u16::MAX;
    let n = vs.len;
    /* ext: the order with the constants, a constant as MAX_NODES + k */
    let ext = scratch.alloc_filled(2 * MAX_NODES, NONE).map_err(|_| MaliError::OutOfScratch)?;
    let keys = scratch.alloc_filled(MAX_NODES, 0u64).map_err(|_| MaliError::OutOfScratch)?;
    let mut nkeys = 0usize;
    let mut len = 0usize;
    for k in 0..n {
        let id = vs.order[k];
        let mut ks = [0u64; 2];
        let c = const_keys(vs, id, &mut ks);
        for &key in &ks[..c] {
            if !keys[..nkeys].contains(&key) {
                if nkeys == MAX_NODES || len == ext.len() {
                    return Err(MaliError::OutOfScratch);
                }
                keys[nkeys] = key;
                ext[len] = (MAX_NODES + nkeys) as u16;
                nkeys += 1;
                len += 1;
            }
        }
        if len == ext.len() {
            return Err(MaliError::OutOfScratch);
        }
        ext[len] = id;
        len += 1;
    }
    let reads = |vs: &Nir<'_>, u: u16, x: u16| -> bool {
        if (x as usize) < MAX_NODES {
            let nd = vs.nodes[u as usize];
            nd.src[..nd.arity()].iter().any(|v| matches!(*v, Val::Lane(m, _) | Val::Pair(m, _) if m == x))
        } else {
            let mut ks = [0u64; 2];
            let c = const_keys(vs, u, &mut ks);
            ks[..c].contains(&keys[x as usize - MAX_NODES])
        }
    };
    let index = scratch.alloc_filled(2 * MAX_NODES, 0u32).map_err(|_| MaliError::OutOfScratch)?;
    let mut next = 1u32;
    let mut pos = len;
    while pos > 0 {
        pos -= 1;
        let id = ext[pos];
        index[id as usize] = next;
        next += 1;
        if (id as usize) < MAX_NODES && !movable(vs, id) {
            continue;
        }
        /* the first user: the one with the largest index; a phi is none */
        let mut first: Option<usize> = None;
        for (at, &u) in ext[..len].iter().enumerate() {
            if (u as usize) >= MAX_NODES || u == id || !reads(vs, u, id) || vs.nodes[u as usize].kind == Kind::Phi {
                continue;
            }
            if first.is_none_or(|f| index[u as usize] > index[ext[f] as usize]) {
                first = Some(at);
            }
        }
        let Some(mut f) = first else { continue };
        let fi = index[ext[f] as usize];
        while f > 0 && index[ext[f - 1] as usize] == fi && ext[f - 1] != id {
            f -= 1;
        }
        if f > 0 && ext[f - 1] == id {
            continue;
        }
        if f <= pos {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        ext.copy_within(pos + 1..f, pos);
        ext[f - 1] = id;
        index[id as usize] = fi;
        let input = |x: u16| (x as usize) < MAX_NODES && matches!(vs.nodes[x as usize].kind, Kind::Input { .. });
        if input(id) && f > 1 && input(ext[f - 2]) {
            vs.note(Prod::SharedFirstUse);
        }
    }
    let mut k = 0;
    for &id in &ext[..len] {
        if (id as usize) < MAX_NODES {
            vs.order[k] = id;
            k += 1;
        }
    }
    Ok(())
}
