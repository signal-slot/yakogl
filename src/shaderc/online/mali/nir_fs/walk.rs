// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The walk's entry ([`walk`]) and the liveness it starts from.

use super::*;

/// Walk the body: loads of varyings, uniforms and constants, local copies,
/// `+`, `*`, an fneg, an fabs and the colour's store. Anything else is
/// refused by name. `prec` is the shader's float precision: a highp
/// shader's arithmetic is built as fp32 nodes ([`Fs::op32`]).
/// The IR instructions of module `m` Mesa's `nir_opt_dce` keeps before the
/// back end: the output stores, the discards and the `if` conditions, and
/// to a fixed point what they read, through values and locals
/// ([`super::super::mark_reads`]). The liveness is flow-insensitive (a store that
/// a later one overwrites stays live), so it keeps at least what Mesa
/// keeps; what it drops no output depends on (deqp_mixcol_f2i_seq's
/// `in0 + vec4(in1)`, the sequence's first operand; deqp_mixcol_f2i_dead's
/// `int d = int(e) - int(i)`, never read). A colour store or a whole store
/// of a local, of `main`'s own statement list, that a later one replaces
/// before anything reads what it stored ([`replaced_stores`]) is none:
/// Mesa's `nir_lower_vars_to_ssa` leaves it no use and `nir_opt_dce` drops
/// what only it read (deqp_mixprec2_rnd_sconv36's `gl_FragColor = (s) *
/// (r)` and the two stores after it: the program is the last store's
/// alone). A load only a replaced store read is no read, so the two are
/// found to a fixed point.
pub(super) fn ir_live<'s>(m: &Module<'_>, scratch: &Arena<'s>) -> Result<&'s [bool], MaliError> {
    live_values(m, scratch, true, |_| false).ok_or(MaliError::OutOfScratch)
}

/// The liveness of [`ir_live`], one flag per value of module `m`, `None`
/// when `scratch` is full: seeded by the output stores, the `if`
/// conditions and (`discards`) the discards; a live value that `folded` is
/// true of reads none of its sources. The link's reads
/// ([`super::super::live_varying_loads`]) are found with the same replaced
/// stores, so the vertex shader stores no varying only a replaced store
/// loads (deqp_mixprec2_rnd_sconv36: `o` and `j`, two of four).
pub(in super::super) fn live_values<'s>(
    m: &Module<'_>,
    scratch: &Arena<'s>,
    discards: bool,
    folded: impl Fn(usize) -> bool,
) -> Option<&'s [bool]> {
    let live = scratch.alloc_filled(m.instrs.len(), false).ok()?;
    let live_local = scratch.alloc_filled(m.locals.len(), false).ok()?;
    /* seeded with the stores a later one overwrites whole (mod.rs
     * `overwritten_stores`: any output slot, an output's own local) */
    let replaced = scratch.alloc_filled(m.instrs.len(), false).ok()?;
    replaced.copy_from_slice(super::super::overwritten_stores(m, scratch).ok()?);
    let pending = scratch.alloc_filled(m.locals.len(), None::<u32>).ok()?;
    /* the lanes of each local that anything reads: a load's lanes through
     * the swizzle of the store that takes it, every lane for any other
     * reader. A store of lanes nothing reads is no store and reads nothing
     * (deqp_varyload_swz41's `vec3(c, b, a).b`: the constructor's `c` and
     * `b` lanes; copy propagation leaves the constant `a`, `nir_opt_dce`
     * drops the load of `b` and the link gives the varying no slot) */
    let read = scratch.alloc_filled(m.locals.len(), 0u8).ok()?;
    let load_of = |v: ir::ValueId| match m.def(v) {
        Some(&ir::Op::LoadLocal { local, .. }) => Some(local.0 as usize),
        _ => None,
    };
    for op in m.instrs {
        match *op {
            ir::Op::StoreLocal { index, src, write_mask, .. } => {
                if let Some(l) = load_of(src.val) {
                    let lanes =
                        (0..4).filter(|&c| write_mask & 1 << c != 0).fold(0u8, |r, c| r | 1 << (src.swizzle[c] & 3));
                    if let Some(r) = read.get_mut(l) {
                        *r |= lanes;
                    }
                }
                if let Some(l) = index.and_then(|i| load_of(i.val)) {
                    if let Some(r) = read.get_mut(l) {
                        *r = 0xf;
                    }
                }
            }
            _ => op.for_each_src(|s| {
                if let Some(r) = load_of(s.val).and_then(|l| read.get_mut(l)) {
                    *r = 0xf;
                }
            }),
        }
    }
    /* an indexed load reads every lane; a local never loaded keeps its
     * stores as they were (nothing marks them) */
    for op in m.instrs {
        if let ir::Op::LoadLocal { local, index: Some(_), .. } = *op {
            if let Some(r) = read.get_mut(local.0 as usize) {
                *r = 0xf;
            }
        }
    }
    /* a store after every load of its local in program order, in no loop
     * (`nir_lower_vars_to_ssa` gives it no use; deqp_fsint3_rnd_cond76's
     * `a = g - ..` after `gl_FragColor = (a)`) */
    let late = scratch.alloc_filled(m.instrs.len(), false).ok()?;
    late_stores(m, scratch, late)?;
    let unread = |i: usize| {
        late.get(i).copied().unwrap_or(false)
            || match m.instrs.get(i) {
                Some(&ir::Op::StoreLocal { local, index: None, write_mask, .. }) => {
                    read.get(local.0 as usize).is_some_and(|&r| r != 0 && r & write_mask == 0)
                }
                _ => false,
            }
    };
    /* each round but the last finds one replaced store or more */
    for _ in 0..=m.instrs.len() {
        for ((l, op), r) in live.iter_mut().zip(m.instrs).zip(replaced.iter()) {
            *l = !*r && (matches!(op, ir::Op::StoreOutput { .. }) || (discards && matches!(op, ir::Op::Discard)));
        }
        /* an `if` seeds its condition only when something in it is live
         * or it holds a jump or a discard (`nir_opt_dead_cf` removes it
         * otherwise: deqp_fsint3_rnd_cond76's `vec2(q, float(p)) ==
         * vec2(l, o)`), to a fixed point */
        live_local.fill(false);
        loop {
            super::super::mark_reads(m, live, live_local, |i| replaced[i] || folded(i) || unread(i));
            let mut grew = false;
            for n in m.nodes {
                if let Node::If { cond, then_, else_ } = *n {
                    let keep = |r: ir::Range| if_keeps(m, m.nodes_of(r), live, replaced, &unread);
                    if live.get(cond.val.0 as usize) == Some(&false) && (keep(then_) || keep(else_)) {
                        live[cond.val.0 as usize] = true;
                        grew = true;
                    }
                }
            }
            if !grew {
                break;
            }
        }
        /* a replaced store is marked with its local's other stores and
         * read nothing (the `folded` closure above): it is no store */
        for (l, r) in live.iter_mut().zip(replaced.iter()) {
            *l &= !*r;
        }
        for (i, l) in live.iter_mut().enumerate() {
            *l &= !unread(i);
        }
        if !replaced_stores(m, live, pending, replaced) {
            break;
        }
    }
    Some(live)
}

/// Whether `nodes` (an `if`'s side) hold a live instruction, a jump, a
/// discard or a loop: such an `if` stays after `nir_opt_dead_cf`.
pub(super) fn if_keeps(
    m: &Module<'_>,
    nodes: &[Node],
    live: &[bool],
    replaced: &[bool],
    unread: &dyn Fn(usize) -> bool,
) -> bool {
    nodes.iter().any(|n| match *n {
        Node::Instr(id) => {
            let i = id.0 as usize;
            matches!(m.instr(id), Some(ir::Op::Discard))
                || (live.get(i) == Some(&true) && !replaced.get(i).copied().unwrap_or(false) && !unread(i))
        }
        Node::If { then_, else_, .. } => {
            if_keeps(m, m.nodes_of(then_), live, replaced, unread)
                || if_keeps(m, m.nodes_of(else_), live, replaced, unread)
        }
        Node::Loop { .. } | Node::Break | Node::Continue | Node::Return => true,
    })
}

/// Marks in `late` each `StoreLocal` of module `m` (no indexed one) that
/// stands after every load of its local in program order and in no loop:
/// nothing reads what it stores. `None` when `scratch` is full.
pub(super) fn late_stores(m: &Module<'_>, scratch: &Arena<'_>, late: &mut [bool]) -> Option<()> {
    /* each instruction's place in program order, (as a store, as a load):
     * an instruction in a loop is at its outermost loop's start as a store
     * and at its end as a load */
    let place = scratch.alloc_filled(m.instrs.len(), (0u32, 0u32)).ok()?;
    fn count(m: &Module<'_>, nodes: &[Node]) -> u32 {
        nodes
            .iter()
            .map(|n| match *n {
                Node::Instr(_) => 1,
                Node::If { then_, else_, .. } => count(m, m.nodes_of(then_)) + count(m, m.nodes_of(else_)),
                Node::Loop { body, .. } => count(m, m.nodes_of(body)),
                _ => 0,
            })
            .sum()
    }
    fn walk(m: &Module<'_>, nodes: &[Node], at: &mut u32, lp: Option<(u32, u32)>, place: &mut [(u32, u32)]) {
        for n in nodes {
            match *n {
                Node::Instr(id) => {
                    *at += 1;
                    if let Some(p) = place.get_mut(id.0 as usize) {
                        *p = lp.unwrap_or((*at, *at));
                    }
                }
                Node::If { then_, else_, .. } => {
                    walk(m, m.nodes_of(then_), at, lp, place);
                    walk(m, m.nodes_of(else_), at, lp, place);
                }
                Node::Loop { body, .. } => {
                    let span = (*at + 1, *at + count(m, m.nodes_of(body)));
                    walk(m, m.nodes_of(body), at, lp.or(Some(span)), place);
                }
                _ => {}
            }
        }
    }
    let mut at = 0;
    walk(m, m.nodes_of(m.body), &mut at, None, place);
    let last = scratch.alloc_filled(m.locals.len(), None::<u32>).ok()?;
    for (i, op) in m.instrs.iter().enumerate() {
        if let ir::Op::LoadLocal { local, .. } = *op {
            if let Some(l) = last.get_mut(local.0 as usize) {
                *l = Some(l.unwrap_or(0).max(place[i].1));
            }
        }
    }
    for (i, op) in m.instrs.iter().enumerate() {
        if let ir::Op::StoreLocal { local, index: None, .. } = *op {
            /* a local never loaded keeps its stores as they were */
            if let Some(Some(l)) = last.get(local.0 as usize) {
                if place[i].0 > *l {
                    late[i] = true;
                }
            }
        }
    }
    Some(())
}

/// Marks in `replaced` each store among `main`'s own statements (module
/// `m`'s body list, no nested list) that a later one of them replaces
/// before anything reads what it stored, and says whether it marked one.
/// Such a store is a `StoreOutput` of a colour slot, or a store of every
/// lane of a local: the local that holds `gl_FragColor` when the shader
/// reads it back (the front end then stores the output once), or any
/// other (deqp_mixprec2_seq_side's `highp float in0 = v_in0.z` before
/// `in0 = float(in1)`: Mesa's program loads no `v_in0`, and the link gives
/// it no slot). A read is a load of the local that is `live`. An `if`, a
/// loop, a jump and a discard end every pending store, and a store of some
/// lanes ends its local's: only what runs unconditionally and whole
/// replaces. `pending` is scratch, one entry per local.
pub(in super::super) fn replaced_stores(
    m: &Module<'_>,
    live: &[bool],
    pending: &mut [Option<u32>],
    replaced: &mut [bool],
) -> bool {
    let mut out = [None::<u32>; MAX_TARGETS];
    let mut grew = false;
    let mut replace = |at: &mut Option<u32>, by: Option<u32>| {
        if let (Some(s), Some(_)) = (*at, by) {
            if let Some(r) = replaced.get_mut(s as usize).filter(|r| !**r) {
                *r = true;
                grew = true;
            }
        }
        *at = by;
    };
    pending.fill(None);
    for n in m.nodes_of(m.body) {
        let Node::Instr(id) = *n else {
            pending.fill(None);
            out = [None; MAX_TARGETS];
            continue;
        };
        if live.get(id.0 as usize) != Some(&true) {
            continue;
        }
        match m.instr(id) {
            Some(&ir::Op::StoreOutput { slot: IoSlot::FragColor(t), .. }) if (t as usize) < MAX_TARGETS => {
                replace(&mut out[t as usize], Some(id.0));
            }
            Some(&ir::Op::LoadLocal { local, .. }) => {
                if let Some(p) = pending.get_mut(local.0 as usize) {
                    *p = None;
                }
            }
            Some(&ir::Op::StoreLocal { local, index, write_mask, .. }) => {
                let whole = m.locals.get(local.0 as usize).is_some_and(|d| {
                    let all = (1u8 << d.ty.comps.min(4)) - 1;
                    index.is_none() && d.array_len == 1 && write_mask & all == all
                });
                if let Some(p) = pending.get_mut(local.0 as usize) {
                    replace(p, whole.then_some(id.0));
                }
            }
            Some(&ir::Op::Discard) => {
                pending.fill(None);
                out = [None; MAX_TARGETS];
            }
            _ => {}
        }
    }
    grew
}

/// A table of every local's lanes ([`MAX_LOCALS`] of them, all
/// [`Val::Undef`]) in the scratch arena rather than on the stack (both
/// walks' tables, `nir.rs` `Walk::locals` too).
pub(in super::super) fn local_table<'s>(scratch: &Arena<'s>) -> Result<&'s mut [[Val; 4]; MAX_LOCALS], MaliError> {
    let t = scratch.alloc_filled(MAX_LOCALS, [Val::Undef; 4]).map_err(|_| MaliError::OutOfScratch)?;
    t.try_into().map_err(|_| MaliError::OutOfScratch)
}

/// The place of each widening of a mediump local an island of a highp
/// local read ([`Fs::hp_reads`]): before the statement that read it, the
/// first store whose expression holds the reading operation, wherever
/// that statement's value was grafted afterwards. Its own frame, entered
/// for such a shader alone ([`walk`]'s is on every compile's deepest path).
#[inline(never)]
fn hp_read_keys(f: &mut Fs<'_>, m: &Module<'_>) {
    let n = m.instrs.len().min(MAX_VALUES);
    for k in 0..usize::from(f.n_hp_reads) {
        let (ld, o) = f.hp_reads[k];
        let mut holds = [0u64; MAX_VALUES / 64];
        let held = |h: &[u64; MAX_VALUES / 64], v: u32| h.get(v as usize / 64).is_some_and(|w| w >> (v % 64) & 1 != 0);
        holds[o as usize / 64] |= 1 << (o % 64);
        let mut stmt = None;
        for j in o as usize + 1..n {
            match m.instrs[j] {
                ir::Op::Alu(a, s) if s.iter().take(a.arity()).any(|x| held(&holds, x.val.0)) => {
                    holds[j / 64] |= 1 << (j % 64);
                }
                ir::Op::StoreLocal { src, .. } | ir::Op::StoreOutput { src, .. } if held(&holds, src.val.0) => {
                    stmt = Some(j);
                    break;
                }
                _ => {}
            }
        }
        if let Some(j) = stmt {
            f.keys[ld as usize] = (j as u32) << 16;
        }
    }
}

/// A table of `N` entries `v` in the scratch arena ([`Fs`]'s tables).
fn table<'s, T: Copy, const N: usize>(scratch: &Arena<'s>, v: T) -> Result<&'s mut [T; N], MaliError> {
    let t = scratch.alloc_filled(N, v).map_err(|_| MaliError::OutOfScratch)?;
    t.try_into().map_err(|_| MaliError::OutOfScratch)
}

pub fn walk<'s>(m: &Module<'_>, scratch: &Arena<'s>, prec: FsPrecision) -> Result<Fs<'s>, MaliError> {
    if m.instrs.len() > MAX_VALUES {
        return Err(MaliError::TooManyValues);
    }
    if m.locals.len() > MAX_LOCALS {
        return Err(MaliError::TooManyLocals);
    }
    let oom = |_| MaliError::OutOfScratch;
    let mut f = Fs {
        nir: Nir::new(scratch)?,
        prec,
        /* a precision statement or declaration the walk does not see */
        mixed: prec.mixed,
        hp_root: 0,
        inputs16: false,
        sel16: false,
        neg_dots: [(0, 0); MAX_NEG_DOTS],
        n_neg_dots: 0,
        dot_read: false,
        past_end: false,
        /* a mediump loop reading a local array by its counter under a
         * run-time bound ([`read_trips`]), which [`kept_loop`] unrolls */
        read16: !prec.highp
            && m.nodes.iter().any(|n| {
                matches!(*n, Node::Loop { body, .. } if read_trips(m, m.nodes_of(body)).is_some()
                && !constant_bound(m, m.nodes_of(body)))
            }),
        uni_read16: !prec.highp
            && m.nodes.iter().any(|n| {
                matches!(*n, Node::Loop { body, .. } if read_trips(m, m.nodes_of(body)).is_some()
                && !constant_bound(m, m.nodes_of(body))
                && m.nodes_of(body).iter().any(|b| matches!(*b, Node::Instr(id)
                    if matches!(m.instr(id), Some(ir::Op::LoadUniformIdx { comps: 1, .. })))))
            }),
        uni_vec16: !prec.highp
            && m.nodes.iter().any(|n| {
                matches!(*n, Node::Loop { body, .. } if read_trips(m, m.nodes_of(body)).is_some()
                && !constant_bound(m, m.nodes_of(body))
                && m.nodes_of(body).iter().any(|b| matches!(*b, Node::Instr(id)
                    if matches!(m.instr(id), Some(&ir::Op::LoadUniformIdx { comps, .. }) if comps > 1))))
            }),
        cap_nodes: [0; 3 * nir::MAX_LOOPS],
        ncap: 0,
        origin: scratch.alloc_filled(MAX_NODES, 0u16).map_err(oom)?,
        pass: scratch.alloc_filled(MAX_NODES, 0u8).map_err(oom)?,
        loop_lane: scratch.alloc_filled(MAX_NODES, (u16::MAX, 0u8)).map_err(oom)?,
        keys: scratch.alloc_filled(MAX_VALUES, u32::MAX).map_err(oom)?,
        ir_comps: scratch.alloc_filled(MAX_VALUES, 0u8).map_err(oom)?,
        ir_vals: &[],
        ir_live: ir_live(m, scratch)?,
        live: [0; MAX_NODES / 64],
        colour: None,
        targets: [None; MAX_TARGETS - 1],
        fragcolor: m.outputs.iter().any(|d| matches!(d.kind, IoKind::Colour) && d.name == "gl_FragColor"),
        moved: [Moved::NONE; MAX_MOVED],
        nmoved: 0,
        var_key: [u32::MAX; MAX_VARYINGS],
        var_live_key: [u32::MAX; MAX_VARYINGS],
        var_to_global: 0,
        lanes_read_twice: 0,
        var_comps: [0; MAX_VARYINGS],
        folded: [0; MAX_VARYINGS],
        zero_kept: [0; MAX_VARYINGS],
        split: [Val::Undef; 8],
        nsplit: 0,
        unfused: [Val::Undef; 8],
        nunfused: 0,
        int_hi: [0; MAX_NODES / 64],
        hp_local: [0; 6],
        n_hp_local: 0,
        hp_reads: [(0, 0); 4],
        n_hp_reads: 0,
        vsel: [Val::Undef; 8],
        nvsel: 0,
        retsel: [0; MAX_RET_SELECTS],
        nretsel: 0,
        pcoord_key: u32::MAX,
        fz_key: u32::MAX,
        inputs: [None; MAX_VARYINGS],
        pcoord: None,
        fz: None,
        varyings: [FsVarying::NONE; MAX_VARYINGS],
        nvar: 0,
        reads: [FsRead { location: 0, mask: 0, offset: 0 }; MAX_VARYINGS],
        nreads: 0,
        lane_of: [[None; 4]; MAX_VARYINGS],
        mat_col: 0,
        arr_el: 0,
        compacted: false,
        alpha: None,
        ubo_idx: [0; MAX_UBO_READS],
        ubo: &mut scratch.alloc_filled(1, UboLayout::NONE).map_err(oom)?[0],
        nubo: 0,
        cmp_chain: table(scratch, (Val::Undef, Val::Undef, Val::Undef))?,
        ncmp_chain: 0,
        cmp_level: [0; MAX_CMP_CHAIN],
        sel_chain: [(Val::Undef, [Val::Undef; MAX_SEL_LEAVES], 0); MAX_SEL_CHAIN],
        nsel_chain: 0,
        link_one: false,
        bool_chain: table(scratch, (Val::Undef, Val::Undef, Val::Undef))?,
        nbool_chain: 0,
        mix_chain: [(Val::Undef, Val::Undef, [Val::Undef; MAX_MIX_LEAVES], 0); MAX_MIX_CHAIN],
        mix_at: [[0; MAX_MIX_LEAVES]; MAX_MIX_CHAIN],
        nmix_chain: 0,
        bool_words_apart: false,
        packed: table(scratch, (0, 0, 0))?,
        npacked: 0,
        prods: 0,
        look_ups: table(scratch, TexLookup::NONE)?,
        nlook: 0,
        sizes: [SizeQuery::NONE; MAX_SIZE_QUERIES],
        nsizes: 0,
        rows: 0,
        npairs: 0,
        frag_xy: None,
        frag_zw: None,
        frag16: None,
        fc_copy: false,
        rank: table(scratch, u32::MAX)?,
        colour_rank: u32::MAX,
        next_rank: 0,
        discards: 0,
        loops: 0,
        guard: u32::MAX,
        kept: None,
        kept_body: (0, 0),
        cap: None,
        breaks: [BreakEdge::NONE; MAX_BREAKS],
        nbreaks: 0,
        nl: m.locals.len(),
        pool: scratch.alloc_filled((MAX_BREAKS + POOL_IF_TABLES) * m.locals.len(), [Val::Undef; 4]).map_err(oom)?,
        ptop: MAX_BREAKS,
        reg: {
            let t = table(scratch, 0u16)?;
            *t = nir::registration_order(m);
            t
        },
        grafted: {
            let g = grafted_locals(m, m.instrs.len().min(MAX_VALUES), false);
            let t = scratch.alloc_filled(MAX_LOCALS, None).map_err(oom)?;
            t.copy_from_slice(&g);
            t
        },
    };
    f.lanes_read_twice = fs_bool::lanes_read_twice(m, f.ir_live);
    let vals = scratch.alloc_filled(MAX_VALUES, [Val::Undef; 4]).map_err(oom)?;
    /* every local's lanes, in the scratch arena: at [`MAX_LOCALS`] the
     * table would add to the stack of the walk's deepest nesting */
    let locals = local_table(scratch)?;
    /* an `if` that ends `main` joins at the end of the program */
    let end = m.instrs.len().min(MAX_VALUES - 1);
    if walk_nodes(&mut f, m, m.nodes_of(m.body), vals, locals, prec, true, end, None)? != Flow::Next {
        return Err(MaliError::ControlFlow);
    }
    /* the highp locals copy gl_FragCoord alone; a read beside the copy
     * that the walk narrowed ([`Fs::frag_coord16`]) may meet the fp32 copy
     * in a highp tree, where Mesa reads it at fp32: no reference */
    /* or an integer's conversion and the fp32 arithmetic on it
     * ([`Fs::fp32_lane`]), fp32 in Mesa's program whatever takes it
     * (deqp_mixprec2_seq_side's `in0 = float(in1)`); or the `b2f` of an
     * fp32 compare of varyings' lanes ([`varying_cmp_b2f`]), a select of
     * constants with no precision (deqp_intval3_opfs_step_vec3_highp's
     * `highp vec3 res = step(in0, in1)`) */
    /* or an fp16 sum the store widened ([`Fs::hp_local`]) */
    let widened = |v: Val| f.hp_locals() && f.is_f16(v) && matches!(f.alu_of(v), Some((Alu::Fadd, _)));
    let copies = highp_locals_copy(m, &prec, vals, f.ir_live, &|v| {
        f.hp32(v, 0) || f.fp32_lane(v) || varying_cmp_b2f(&f, v) || widened(v)
    })?;
    /* or a kernel's result narrowed where Mesa narrows it ([`mixprec`]) */
    let island =
        |v: Val| f.hp32(v, 0) || f.fp32_lane(v) || varying_cmp_b2f(&f, v) || widened(v) || f.narrowed_kernel(v);
    let copies =
        copies || (highp_locals_copy(m, &prec, vals, f.ir_live, &island)? && mixprec::narrowed_stores(&f, m, vals)?);
    f.mixed |= !copies || (f.fc_copy && f.frag16.is_some());
    /* a global highp `const` whose highp operations GLSL folds whole */
    f.mixed |= prec.highp_consts && !highp_consts_fold(m);
    f.ir_vals = vals;
    f.mark_live();
    bcsel_const_ops(&mut f);
    lone_negations(&mut f, m);
    /* a highp `log2` read by anything but a `pow` ([`Fs::lane32`]'s
     * `Flog2`, made for the `pow` that reads it): no reference */
    let lone_log = (0..f.nir.n).any(|k| {
        f.live[k / 64] >> (k % 64) & 1 != 0
            && matches!(f.nir.nodes[k], NirNode { kind: Kind::Alu(Alu::Flog2), bits: 32, .. })
            && !f.transc32_lane(Val::Lane(k as u16, 0))
            /* the island's `log2` is narrowed where a mediump variable
             * takes it (deqp_highpfs_hp_log2_vec3) */
            && !f.hp32(Val::Lane(k as u16, 0), 0)
    });
    if lone_log {
        return Err(MaliError::Arithmetic);
    }
    /* an output past location 0 is stored where its value is the last
     * store's: the joins and the loops carry the colour alone */
    let branches = f.nir.nifs != 0 || f.nir.nloops != 0 || f.discards != 0 || f.nlook != 0;
    if f.targets.iter().any(Option::is_some) && branches {
        return Err(MaliError::FragOutput);
    }
    /* fp16 texel products read by anything but fp16 arithmetic and the
     * highp output's conversions ([`Fs::texel16_product`]): no reference */
    for id in 0..f.nir.n {
        let nd = f.nir.nodes[id];
        let arity = match nd.kind {
            Kind::Alu(Alu::F2f32) => 0,
            Kind::Alu(_) if nd.bits == 16 => 0,
            Kind::Alu(op) => op.arity(),
            Kind::Phi => 2,
            Kind::Tex => 3,
            Kind::Discard => 1,
            _ => 0,
        };
        if nd.src[..arity].iter().any(|&v| f.texel16_product(v, 0)) {
            f.mixed = true;
        }
    }
    order_keys(m, f.keys, f.hp_locals());
    /* a 32-bit operation CSE'd with one of a later IR instruction whose
     * place comes first ([`swapped_compares`]): `nir_opt_cse` keeps the
     * first in program order, so it stands at its first reader's place
     * (deqp_constop_ce_asin_fs: `abs(b)` of `eps * abs(b) + eps`, made by
     * the `abs(a - b)` of `a` 0.0 that the compare emits after it). Users
     * first, so an operand follows a user that moved. A one-lane fp16
     * operation likewise (deqp_irindex_val16_abs_fold, the same `isOk` in
     * a mediump shader: `FADD.v2f16 r0, u2.w0.abs.h00, 0x0.neg` before the
     * `FMA.v2f16` that reads it; left at the compare's place the sum read
     * a value not yet made, `Defect(IrIndex)`) */
    for c in (0..f.nir.n).rev() {
        if !matches!(
            f.nir.nodes[c],
            NirNode { kind: Kind::Alu(_), bits: 32, .. } | NirNode { kind: Kind::Alu(_), bits: 16, width: 1, .. }
        ) {
            continue;
        }
        let first = f.nir.uses(c as u16).map(|(u, _)| f.origin[u as usize]).min_by_key(|&o| f.keys[o as usize]);
        if let Some(o) = first.filter(|&o| f.keys[o as usize] < f.keys[f.origin[c] as usize]) {
            f.origin[c] = o;
        }
    }
    /* a mediump local's widening for a highp local's island stands before
     * the statement that read it ([`Fs::hp_reads`]) */
    if f.n_hp_reads > 0 {
        hp_read_keys(&mut f, m);
    }
    /* a store makes no vector: an unrolled loop's nodes take the loop's
     * last instruction for their origin ([`walk_loop`]), often the
     * counter's store, which is no operation of several lanes
     * ([`Fs::wide`]; gm2_fcoord16_6's `d = fract(d * 1.7)` passes, one
     * lane each) */
    /* nor does a built-in's step whose lanes all hold one scalar (the
     * front end's lane table records 0 for it, ir.rs `Module::lanes`:
     * `refract`'s `k` and `eta * dot(N, I) + sqrt(k)`), which Mesa's GLSL
     * builtin computes as a `float` (builtin_functions.cpp `_refract`;
     * gm2_nbshrf_6's one-lane `FMA.v2f16 r5, r4.neg.h00, r4.h00, ..`) */
    for (i, c) in f.ir_comps.iter_mut().enumerate().take(m.instrs.len()) {
        *c = match m.instrs[i] {
            ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. } | ir::Op::Discard => 1,
            ir::Op::Alu(..) if scalar_step(m, ir::ValueId(i as u32), 0) => 1,
            _ => width_of(m, ir::ValueId(i as u32)) as u8,
        };
    }
    /* a 2D array look-up's coordinate conversion CSE'd with one a later
     * statement made first (`nir_opt_cse` keeps the first in program
     * order): it stands at its first reader (case 42's `F16_TO_F32` of
     * `uv.x`, made for the look-up grafted into the colour's store, read
     * first by the fetch's coordinate: intbig_case42.stderr's `%19`) */
    for t in f.look_ups[..f.nlook].iter().filter(|t| t.array) {
        for v in f.nir.nodes[t.node as usize].src {
            let Val::Lane(c, _) = v else { continue };
            if !matches!(f.nir.nodes[c as usize].kind, Kind::Alu(Alu::F2f32)) {
                continue;
            }
            let first = f.nir.uses(c).map(|(u, _)| f.origin[u as usize]).min_by_key(|&o| f.keys[o as usize]);
            if let Some(o) = first.filter(|&o| f.keys[o as usize] < f.keys[f.origin[c as usize] as usize]) {
                f.origin[c as usize] = o;
            }
        }
    }
    /* each read of gl_FragCoord is its own lowered load, and `nir_opt_cse`
     * keeps the first in program order: the position's nodes stand at the
     * read whose statement comes first (fbload_fbload_int.stderr: the y
     * pair's `ffma` before `int(gl_FragCoord.x)`'s `u2u32`, the y read
     * being grafted into the later lane of the constructor) */
    let is_fc = |i: usize| matches!(m.instrs.get(i), Some(ir::Op::LoadInput { slot: IoSlot::FragCoord, .. }));
    if let Some(first) = (0..m.instrs.len().min(MAX_VALUES)).filter(|&i| is_fc(i)).min_by_key(|&i| f.keys[i]) {
        for o in f.origin[..f.nir.n].iter_mut() {
            if is_fc(*o as usize) {
                *o = first as u16;
            }
        }
    }
    for (i, op) in m.instrs.iter().enumerate().take(MAX_VALUES) {
        match *op {
            ir::Op::LoadInput { slot: IoSlot::Varying(v), .. } => {
                let k = f.var_key.get_mut(v as usize).ok_or(MaliError::VaryingLocation)?;
                *k = (*k).min(f.keys[i]);
                if f.ir_live.get(i).copied().unwrap_or(true) {
                    /* (a load copied whole into a local stands at the
                     * local's read, [`copied_read`]) */
                    let n = m.instrs.len().min(MAX_VALUES);
                    let read = copied_read(m, n, i).filter(|&r| f.keys[r] != u32::MAX);
                    let at = read.map_or(f.keys[i], |r| f.keys[r].max(f.keys[i]));
                    let k = f.var_live_key.get_mut(v as usize).ok_or(MaliError::VaryingLocation)?;
                    *k = (*k).min(at);
                }
            }
            ir::Op::LoadInput { slot: IoSlot::PointCoord, .. } => f.pcoord_key = f.pcoord_key.min(f.keys[i]),
            ir::Op::LoadInput { slot: IoSlot::FragCoord, .. } => f.fz_key = f.fz_key.min(f.keys[i]),
            _ => {}
        }
    }
    /* a varying load stored into a global (deqp_irdef_mat3_linkage's
     * `out0 = var;`, deqp_highpfs_l3_mat3_to_mat2_fs's `out0 =
     * mat2(in0);`), or into a temporary that a global then takes whole
     * (l3_mat3_to_mat4_fs's `out0 = mat4(in0);`, the constructor's column
     * temporaries): Mesa 26.2.1's NIR (drm-shim, BIFROST_MESA_DEBUG=shaders)
     * has every `load_var_buf_pan` and `f2f16` of it there, before the
     * first column's arithmetic ([`Fs::var_to_global`]). A parameter's
     * copy is no global: deqp_irdef_mat3_datatypes' `func(in0)` has each
     * load and each pair's `f2f16` at its first read */
    let n = m.instrs.len().min(MAX_VALUES);
    let global = |l: ir::LocalId| l.0 < u32::from(m.global_locals);
    /* the local whose whole read a store into a global takes */
    let to_global = |l: ir::LocalId| {
        m.instrs[..n].iter().any(|op| match *op {
            ir::Op::StoreLocal { local, src, .. } if global(local) => {
                matches!(m.instrs.get(src.val.0 as usize), Some(&ir::Op::LoadLocal { local: t, index: None, .. }) if t == l)
            }
            _ => false,
        })
    };
    for op in &m.instrs[..n] {
        let ir::Op::StoreLocal { local, index: None, src, .. } = *op else { continue };
        let Some(&ir::Op::LoadInput { slot: IoSlot::Varying(v), .. }) = m.instrs.get(src.val.0 as usize) else {
            continue;
        };
        if (v as usize) < MAX_VARYINGS && (global(local) || to_global(local)) {
            f.var_to_global |= 1 << v;
        }
    }
    Ok(f)
}
