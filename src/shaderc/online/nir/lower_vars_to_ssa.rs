// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2016 Intel Corporation
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_vars_to_ssa.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_phi_builder.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c (nir_deref_instr_has_complex_use)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (nir_vector_extract, nir_vector_insert_imm)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_vars_to_ssa`: loads and stores of function temporaries
//! become SSA values.
//!
//! The deref nodes are Mesa's (`struct deref_node`, :30-64): a node per
//! variable, per structure member and per element reached at a constant
//! index (an array element, a matrix column), a node for an element at a
//! run-time index and one for a wildcard; a component of a vector is its
//! vector's node. A member's node is found by the member's index; Mesa
//! never walks a node's children in order, so the index being the
//! shader's own (`StructEntry`) changes nothing.
//! A node read or written directly is lowered unless an element at a
//! run-time index or a complex use of the variable may alias it
//! (`path_may_be_aliased`, :330-412). An element out of bounds is an
//! undef when loaded and dropped when stored (:414-481).
//!
//! The phi builder ([`super::regs`]) gives each lowered node a value
//! whose defs are the blocks that store it; a phi goes where those
//! blocks' iterated dominance frontier needs one, an `undef` at the start
//! of the impl where a node is read before any store
//! (`nir_phi_builder_value_get_block_def`, nir_phi_builder.c:190-262). The
//! values are added in the order of `direct_deref_nodes` (:859-886); the
//! walks are Mesa's (`nir_foreach_block`, then `nir_foreach_instr_safe`).
//!
//! What a load and a store become, as `rename_variables` (:614-750):
//!
//! - a load: a `mov` of the value, before the load, whose uses it takes;
//!   of a vector component, its channel (`nir_vector_extract`);
//! - a store of every component: the value itself, or a `mov` of it when
//!   the store has fewer components than the value (`nir_swizzle`);
//! - a masked store: a `vecN` of the stored lanes and the old value's
//!   other lanes (:736-750); of a vector component, the old value with
//!   that lane replaced (`nir_vector_insert_imm`).
//!
//! The deref instructions stay; `nir_remove_dead_variables`
//! ([`super::remove_dead_variables`]) takes them out with the variables.
//!
//! Refused by name, before any change: a `copy_deref` of a temporary
//! (`lower_copies_to_load_store` is not ported), a vector component at a
//! run-time index (the bcsel chain of `nir_vector_extract`) and a masked
//! store of other than 2 to 4 lanes.

use super::super::MaliError;
use super::deref;
use super::lower_var_copies;
use super::nir_builder::{channel, swizzle, ty_bits};
use super::regs::{PhiBuilder, Slot};
use super::{
    metadata, mode, op_vec, AluSrc, BlockId, Builder, Cursor, DefId, DerefType, InstrId, Kind, NirIndex, NirIntrinsic,
    NirOp, Parent, PassError, Shader, Type, VarId,
};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_lower_vars_to_ssa";

type R<T> = Result<T, PassError>;

fn oos(_: crate::shaderc::online::arena::ArenaError) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// No node: `NULL` of `get_deref_node`.
const NO_NODE: u32 = u32::MAX;
/// `UNDEF_NODE` (:66): an element out of bounds.
const UNDEF_NODE: u32 = u32::MAX - 1;
/// The child key of an indirect element and of a wildcard.
const INDIRECT: u32 = u32::MAX;
const WILDCARD: u32 = u32::MAX - 1;

/// `struct deref_node` (:30-64): the node of a variable or of one of its
/// elements, its children found by (parent, key), and its phi builder
/// value.
#[derive(Clone, Copy)]
struct Node {
    var: VarId,
    parent: u32,
    /// The element or member index, [`INDIRECT`] or [`WILDCARD`]; unused
    /// on a root.
    key: u32,
    ty: Type,
    is_direct: bool,
    /// Set on a root: the variable has a use that is not a load or store.
    has_complex_use: bool,
    lower_to_ssa: bool,
    /// In `direct_deref_nodes`, with the deref whose path it keeps.
    listed: bool,
    path: InstrId,
    has_indirect: bool,
    has_wildcard: bool,
    /// Its phi builder value (`pb_value`), once it is lowered.
    value: u32,
    /// Its first child and its parent's next one, [`NO_NODE`] none
    /// (`children`, `wildcard` and `indirect`).
    first_child: u32,
    sibling: u32,
}

struct State<'a> {
    nodes: AVec<'a, Node>,
    /// The root node of each variable (`deref_var_nodes`), [`NO_NODE`] none.
    roots: &'a mut [u32],
    /// `direct_deref_nodes` in the order they were added.
    direct: AVec<'a, u32>,
    add_to_direct_deref_nodes: bool,
    /// The `copies` sets of the nodes: (node, `copy_deref`).
    copies: AVec<'a, (u32, InstrId)>,
}

impl<'a> State<'a> {
    fn new(sh: &Shader<'_, 'a>) -> R<Self> {
        Ok(State {
            nodes: AVec::new(),
            roots: sh.arena.alloc_filled(sh.num_vars() as usize, NO_NODE).map_err(oos)?,
            direct: AVec::new(),
            add_to_direct_deref_nodes: true,
            copies: AVec::new(),
        })
    }

    fn push(&mut self, sh: &Shader<'_, 'a>, n: Node) -> R<u32> {
        self.nodes.push(sh.arena, n).map_err(oos)?;
        Ok(self.nodes.len() as u32 - 1)
    }

    /// `deref_node_create` (:100-115).
    fn create(&mut self, sh: &Shader<'_, 'a>, var: VarId, parent: u32, key: u32, ty: Type, is_direct: bool) -> R<u32> {
        self.push(
            sh,
            Node {
                var,
                parent,
                key,
                ty,
                is_direct,
                has_complex_use: false,
                lower_to_ssa: false,
                listed: false,
                path: InstrId::NONE,
                has_indirect: false,
                has_wildcard: false,
                value: 0,
                first_child: NO_NODE,
                sibling: if parent == NO_NODE { NO_NODE } else { self.nodes[parent as usize].first_child },
            },
        )
    }

    /// `get_deref_node_for_var` (:117-135).
    fn node_for_var(&mut self, sh: &Shader<'_, 'a>, var: VarId) -> R<u32> {
        let root = self.roots[var.0 as usize];
        if root != NO_NODE {
            return Ok(root);
        }
        let root = self.create(sh, var, NO_NODE, 0, sh.var(var).ty, true)?;
        self.roots[var.0 as usize] = root;
        Ok(root)
    }

    fn child(&self, parent: u32, key: u32) -> u32 {
        let mut c = self.nodes[parent as usize].first_child;
        while c != NO_NODE && self.nodes[c as usize].key != key {
            c = self.nodes[c as usize].sibling;
        }
        c
    }

    fn child_or_create(&mut self, sh: &Shader<'_, 'a>, parent: u32, key: u32, ty: Type, is_direct: bool) -> R<u32> {
        let c = self.child(parent, key);
        if c != NO_NODE {
            return Ok(c);
        }
        let var = self.nodes[parent as usize].var;
        let c = self.create(sh, var, parent, key, ty, is_direct)?;
        self.nodes[parent as usize].first_child = c;
        Ok(c)
    }

    /// `get_deref_node_recur` (:137-215).
    fn node_recur(&mut self, sh: &Shader<'_, 'a>, d: InstrId) -> R<u32> {
        let dr = deref::deref(sh, d);
        match dr.deref_type {
            DerefType::Var => return self.node_for_var(sh, dr.var),
            DerefType::Array | DerefType::ArrayWildcard | DerefType::Struct(_) => {}
            DerefType::Cast => return Ok(NO_NODE),
            DerefType::PtrAsArray => return Err(PassError::Refused { pass: PASS, shape: "a ptr_as_array deref" }),
        }
        let parent = self.node_recur(sh, deref::parent(sh, d))?;
        if parent == NO_NODE || parent == UNDEF_NODE {
            return Ok(parent);
        }
        let p = self.nodes[parent as usize];
        if let DerefType::Struct(index) = dr.deref_type {
            return self.child_or_create(sh, parent, index, dr.ty, p.is_direct);
        }
        if dr.deref_type == DerefType::ArrayWildcard {
            self.nodes[parent as usize].has_wildcard = true;
            return self.child_or_create(sh, parent, WILDCARD, dr.ty, false);
        }
        if deref::is_vector_or_scalar(p.ty) {
            /* an array deref of a vector: the vector */
            return Ok(parent);
        }
        match deref::const_index(sh, d) {
            Some(k) => {
                if k >= deref::length(p.ty) as u64 {
                    return Ok(UNDEF_NODE);
                }
                self.child_or_create(sh, parent, k as u32, dr.ty, p.is_direct)
            }
            None => {
                self.nodes[parent as usize].has_indirect = true;
                self.child_or_create(sh, parent, INDIRECT, dr.ty, false)
            }
        }
    }

    /// `get_deref_node` (:217-249).
    fn node(&mut self, sh: &Shader<'_, 'a>, d: InstrId) -> R<u32> {
        if !deref::mode_must_be(sh, d, mode::FUNCTION_TEMP) {
            return Ok(NO_NODE);
        }
        let node = self.node_recur(sh, d)?;
        if node == NO_NODE || node == UNDEF_NODE {
            return Ok(node);
        }
        let n = self.nodes[node as usize];
        if n.is_direct && self.add_to_direct_deref_nodes && !n.listed {
            self.nodes[node as usize].listed = true;
            self.nodes[node as usize].path = d;
            self.direct.push(sh.arena, node).map_err(oos)?;
        }
        Ok(node)
    }

    /// `path_may_be_aliased_node` (:330-375) from step `k` of `path`.
    fn path_may_be_aliased_node(&self, sh: &Shader, node: u32, path: &deref::Path, k: usize) -> bool {
        if k == path.n {
            return false;
        }
        let n = self.nodes[node as usize];
        if let DerefType::Struct(index) = deref::deref(sh, path.p[k]).deref_type {
            let c = self.child(node, index);
            return c != NO_NODE && self.path_may_be_aliased_node(sh, c, path, k + 1);
        }
        /* an indirect component of a vector: bcsels, not aliasing */
        if deref::is_vector_or_scalar(n.ty) {
            return false;
        }
        let Some(index) = deref::const_index(sh, path.p[k]) else { return true };
        if n.has_indirect {
            return true;
        }
        let c = self.child(node, index as u32);
        if c != NO_NODE && self.path_may_be_aliased_node(sh, c, path, k + 1) {
            return true;
        }
        let w = self.child(node, WILDCARD);
        w != NO_NODE && self.path_may_be_aliased_node(sh, w, path, k + 1)
    }

    /// `path_may_be_aliased` (:377-412).
    fn path_may_be_aliased(&self, sh: &Shader, node: u32) -> R<bool> {
        let path = deref::path(sh, PASS, self.nodes[node as usize].path)?;
        let mut root = node;
        while self.nodes[root as usize].parent != NO_NODE {
            root = self.nodes[root as usize].parent;
        }
        if self.nodes[root as usize].has_complex_use {
            return Ok(true);
        }
        Ok(self.path_may_be_aliased_node(sh, root, &path, 1))
    }
}

/// `nir_lower_vars_to_ssa` (:893-905) on `main`: true when it made
/// progress.
pub fn lower_vars_to_ssa(sh: &mut Shader) -> R<bool> {
    /* the variables the translation's pieces lowered already
     * ([`lower_closed`]): the pass has lowered them, whatever is left */
    let pieces = core::mem::replace(&mut sh.piece, super::Piece::NONE).ran;
    if pieces {
        for v in sh.vars.iter_mut() {
            if v.mode == mode::FUNCTION_TEMP && v.driver_location == CLOSED {
                v.driver_location = 0;
            }
        }
    }
    let progress = lower_whole(sh, pieces)?;
    if pieces && !progress {
        /* nothing was left for the walk that restores the pieces' movs */
        sh.calc_dominance();
        restore_pieces(sh);
        return Ok(sh.progress(true, metadata::CONTROL_FLOW));
    }
    Ok(progress)
}

/// [`lower_vars_to_ssa`] of the variables that still have loads and
/// stores; `pieces`: [`lower_closed`] lowered others, whose movs the rename
/// walk meets ([`restore_piece`]).
fn lower_whole(sh: &mut Shader, pieces: bool) -> R<bool> {
    /* Nothing to do... (:811-813) */
    if !(0..sh.num_vars()).any(|v| sh.var(VarId(v)).mode == mode::FUNCTION_TEMP) {
        return Ok(sh.progress(false, metadata::NONE));
    }
    /* Checked first, so that a refusal leaves the shader as it was. The
     * check meets the nodes register_variable_uses meets, and its own go
     * back before that pass builds the ones it lowers in tables of that
     * size (tables that doubled their way there left each smaller one
     * behind). */
    let mark = sh.arena.used();
    let met = {
        let mut st = State::new(sh)?;
        st.add_to_direct_deref_nodes = false;
        check_variable_uses(sh, &mut st)?;
        st.nodes.len()
    };
    // SAFETY: the check reads the shader alone; what it allocated is its
    // state's, which is gone.
    unsafe { sh.arena.reset_to(mark) };
    let mut st = State::new(sh)?;
    st.nodes.reserve(sh.arena, met).map_err(oos)?;
    st.direct.reserve(sh.arena, met).map_err(oos)?;
    let mut progress = register_variable_uses(sh, &mut st)?;
    st.add_to_direct_deref_nodes = false;

    /* :837-857 */
    for k in 0..st.direct.len() {
        let node = st.direct[k];
        if st.path_may_be_aliased(sh, node)? {
            continue;
        }
        st.nodes[node as usize].lower_to_ssa = true;
        progress = true;
        let path = deref::path(sh, PASS, st.nodes[node as usize].path)?;
        let root = st.node_for_var(sh, deref::deref(sh, path.p[0]).var)?;
        lower_copies_matching(sh, &mut st, root, &path, 1)?;
    }
    if !progress {
        return Ok(sh.progress(false, metadata::NONE));
    }
    /* :859-886: dominance, then a phi builder value per lowered node in
     * list order, each with the blocks of its stores (the stores of the
     * lowered copies included, as the rescan of :864-870 finds them) */
    sh.calc_dominance();
    let mut pb = PhiBuilder::new(sh)?;
    let values = st.direct.as_slice().iter().filter(|&&node| st.nodes[node as usize].lower_to_ssa).count();
    pb.reserve_values(sh, values)?;
    let stores = lowered_stores(sh, &mut st)?;
    /* one list of blocks for every node in turn (the phi builder reads it
     * in add_value and keeps nothing of it) */
    let blocks = sh.arena.alloc_filled(pb.num_blocks(), false).map_err(oos)?;
    for k in 0..st.direct.len() {
        let node = st.direct[k];
        if !st.nodes[node as usize].lower_to_ssa {
            continue;
        }
        let from = stores.partition_point(|&(n, _)| n < node);
        let to = stores.partition_point(|&(n, _)| n <= node);
        for &(_, b) in &stores[from..to] {
            blocks[b as usize] = true;
        }
        let (comps, bits) = value_shape(st.nodes[node as usize].ty);
        st.nodes[node as usize].value = pb.add_value(sh, comps, bits, blocks)?;
        for &(_, b) in &stores[from..to] {
            blocks[b as usize] = false;
        }
    }
    /* The blocks that will define a value: each block that stores it, and
     * the block its undef goes to (a phi takes the entry add_value made
     * for its block). Undefs for reads in unreachable blocks grow the
     * table past this. */
    pb.reserve_entries(sh, stores.len() + values)?;
    /* the loads and stores the rename removes give their entries to the
     * movs, vecs, phis and undefs it makes (Shader::instr_discard), so
     * the shader's tables grow by what it adds more than it removes */
    let renamed = rename_variables(sh, &mut st, &mut pb, pieces).and_then(|()| pb.finish(sh));
    sh.forget_discarded();
    renamed?;
    Ok(sh.progress(true, metadata::CONTROL_FLOW))
}

/// The `stores` sets of the lowered nodes (`node->stores`,
/// register_store_instr :450-468) as one list of (node, block index), one
/// entry per lowered node and block that stores it, sorted: the rescan
/// of :864-870, which also finds the stores of the copies lowered since
/// [`register_variable_uses`]. One walk over the shader for all the nodes,
/// and a list as long as the stores, where a walk per node had read every
/// instruction once per lowered node.
fn lowered_stores<'a>(sh: &Shader<'_, 'a>, st: &mut State<'a>) -> R<&'a [(u32, u32)]> {
    let mut count = 0;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } = sh.instr(i).kind {
                count += 1;
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut stores = AVec::with_capacity(sh.arena, count).map_err(oos)?;
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } = sh.instr(i).kind {
                let node = st.node(sh, intrinsic_deref(sh, i)?)?;
                if node != NO_NODE && node != UNDEF_NODE && st.nodes[node as usize].lower_to_ssa {
                    stores.push(sh.arena, (node, sh.block(b).index)).map_err(oos)?;
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let list = stores.as_mut_slice();
    list.sort_unstable();
    let mut kept = 0;
    for k in 0..list.len() {
        if kept == 0 || list[k] != list[kept - 1] {
            list[kept] = list[k];
            kept += 1;
        }
    }
    stores.truncate(kept);
    Ok(stores.into_slice())
}

/// The deref a load or store reads (`nir_src_as_deref(src[0])`).
fn intrinsic_deref(sh: &Shader, intrin: InstrId) -> R<InstrId> {
    deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))
}

/// What this port does not take, checked on the whole shader before any
/// change: a masked store of other than 2 to 4 lanes, a vector component
/// at a run-time index. It meets the nodes [`register_variable_uses`]
/// meets (a complex use's variable and a copy's derefs too), so that
/// their count sizes that pass's tables.
fn check_variable_uses<'a>(sh: &Shader<'_, 'a>, st: &mut State<'a>) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            match sh.instr(i).kind {
                Kind::Deref(dr) if dr.deref_type == DerefType::Var && deref_instr_has_complex_use(sh, i) => {
                    st.node_for_var(sh, dr.var)?;
                    continue;
                }
                Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => {
                    for s in 0..2 {
                        st.node(sh, deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, s)))?)?;
                    }
                    continue;
                }
                _ => {}
            }
            let Kind::Intrinsic { op, num_components, .. } = sh.instr(i).kind else { continue };
            if op != NirIntrinsic::LoadDeref && op != NirIntrinsic::StoreDeref {
                continue;
            }
            let d = intrinsic_deref(sh, i)?;
            let node = st.node(sh, d)?;
            if node == NO_NODE || node == UNDEF_NODE {
                continue;
            }
            if deref_vec_component(sh, d).is_some_and(|c| deref::const_index(sh, c).is_none()) {
                return Err(PassError::Refused { pass: PASS, shape: "a vector component at a run-time index" });
            }
            let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
            if op == NirIntrinsic::StoreDeref
                && deref_vec_component(sh, d).is_none()
                && wrmask != (1u32 << num_components) - 1
                && !(2..=4).contains(&num_components)
            {
                return Err(PassError::Refused { pass: PASS, shape: "a masked store of other than 2 to 4 lanes" });
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// `register_variable_uses` (:470-516) with `register_load_instr` and
/// `register_store_instr` (:414-481): every block in order
/// (`nir_foreach_block`); an element out of bounds is replaced (a load by
/// an undef, a store dropped), which is progress.
fn register_variable_uses<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>) -> R<bool> {
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            match sh.instr(i).kind {
                Kind::Deref(dr) => {
                    if dr.deref_type == DerefType::Var && deref_instr_has_complex_use(sh, i) {
                        let n = st.node_for_var(sh, dr.var)?;
                        st.nodes[n as usize].has_complex_use = true;
                    }
                }
                Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => {
                    /* register_copy_instr (:483-497) */
                    for s in 0..2 {
                        let d = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, s)))?;
                        let node = st.node(sh, d)?;
                        if node != NO_NODE && node != UNDEF_NODE {
                            st.copies.push(sh.arena, (node, i)).map_err(oos)?;
                        }
                    }
                }
                Kind::Intrinsic {
                    op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref),
                    num_components,
                    ..
                } => {
                    let d = intrinsic_deref(sh, i)?;
                    let node = st.node(sh, d)?;
                    if node == UNDEF_NODE {
                        if op == NirIntrinsic::LoadDeref {
                            let def = sh.instr(i).def;
                            let bits = sh.def(def).bits;
                            let u = sh.undef_create(num_components, bits)?;
                            sh.instr_insert(Cursor::BeforeInstr(i), u)?;
                            sh.instr_remove(i);
                            let ud = sh.instr(u).def;
                            sh.def_rewrite_uses(def, ud);
                        } else {
                            sh.instr_remove(i);
                        }
                        progress = true;
                    }
                }
                _ => {}
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(progress)
}

/// `nir_deref_instr_has_complex_use` (nir_deref.c) with no options: a use
/// other than as the deref a load reads or a store writes, through
/// element derefs.
pub fn deref_instr_has_complex_use(sh: &Shader, deref: InstrId) -> bool {
    let d = sh.instr(deref).def;
    for s in sh.foreach_use_including_if(d) {
        let Parent::Instr(user) = sh.src_parent(s) else { return true };
        match sh.instr(user).kind {
            Kind::Deref(child) => {
                if s != sh.instr_src(user, 0)
                    || !matches!(child.deref_type, DerefType::Struct(_) | DerefType::ArrayWildcard | DerefType::Array)
                    || deref_instr_has_complex_use(sh, user)
                {
                    return true;
                }
            }
            Kind::Intrinsic { op: NirIntrinsic::LoadDeref | NirIntrinsic::CopyDeref, .. } => {}
            Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } => {
                if s != sh.instr_src(user, 0) {
                    return true;
                }
            }
            _ => return true,
        }
    }
    false
}

/// `deref_vec_component` (:576-592): the component deref of a vector, as
/// the deref itself; `None` for a deref of a vector or scalar.
fn deref_vec_component(sh: &Shader, d: InstrId) -> Option<InstrId> {
    if deref::deref(sh, d).deref_type != DerefType::Array {
        return None;
    }
    if deref::is_vector_or_scalar(deref::deref(sh, deref::parent(sh, d)).ty) {
        Some(d)
    } else {
        None
    }
}

/// `foreach_deref_node_match` (:283-328) with `lower_copies_to_load_store`
/// (:518-553): every node matching `path` from step `k` (its elements and
/// wildcards) has its copies lowered to loads and stores before them, and
/// the copies removed.
fn lower_copies_matching<'a>(
    sh: &mut Shader<'_, 'a>,
    st: &mut State<'a>,
    node: u32,
    path: &deref::Path,
    k: usize,
) -> R<()> {
    let ty = st.nodes[node as usize].ty;
    if deref::is_vector_or_scalar(ty) {
        return lower_copies_to_load_store(sh, st, node);
    }
    if let DerefType::Struct(index) = deref::deref(sh, path.p[k]).deref_type {
        let c = st.child(node, index);
        if c != NO_NODE {
            lower_copies_matching(sh, st, c, path, k + 1)?;
        }
        return Ok(());
    }
    let Some(index) = deref::const_index(sh, path.p[k]) else {
        return Err(PassError::Refused { pass: PASS, shape: "a direct deref with a run-time index" });
    };
    let c = st.child(node, index as u32);
    if c != NO_NODE {
        lower_copies_matching(sh, st, c, path, k + 1)?;
    }
    let w = st.child(node, WILDCARD);
    if w != NO_NODE {
        lower_copies_matching(sh, st, w, path, k + 1)?;
    }
    Ok(())
}

/// `lower_copies_to_load_store` (:518-553) of one node.
fn lower_copies_to_load_store<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, node: u32) -> R<()> {
    while let Some(k) = st.copies.as_slice().iter().position(|&(n, _)| n == node) {
        let copy = st.copies[k].1;
        lower_var_copies::lower_deref_copy_instr(sh, copy)?;
        /* the copy leaves every node's set */
        let mut j = 0;
        while j < st.copies.len() {
            if st.copies[j].1 == copy {
                let last = st.copies.len() - 1;
                st.copies[j] = st.copies[last];
                st.copies.pop();
            } else {
                j += 1;
            }
        }
        sh.instr_remove(copy);
    }
    Ok(())
}

/// `glsl_get_vector_elements` and `glsl_get_bit_size` of a node.
fn value_shape(ty: Type) -> (u8, u8) {
    (ty.vec, ty_bits(ty))
}

/// `rename_variables` (:614-762), every block in order: a load reads the
/// phi builder's def for its block, a store sets it.
fn rename_variables<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, pb: &mut PhiBuilder<'a>, pieces: bool) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        rename_block(sh, block, st, pb, pieces)?;
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

fn rename_block<'a>(
    sh: &mut Shader<'_, 'a>,
    block: BlockId,
    st: &mut State<'a>,
    pb: &mut PhiBuilder<'a>,
    pieces: bool,
) -> R<()> {
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if pieces {
            restore_piece(sh, i);
        }
        let Kind::Intrinsic { op, num_components, .. } = sh.instr(i).kind else {
            i = next;
            continue;
        };
        if !matches!(op, NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref) {
            i = next;
            continue;
        }
        let d = intrinsic_deref(sh, i)?;
        let node = st.node(sh, d)?;
        if node == NO_NODE || !st.nodes[node as usize].lower_to_ssa {
            i = next;
            continue;
        }
        let comp = deref_vec_component(sh, d).map(|c| deref::const_index(sh, c).expect("checked"));
        if op == NirIntrinsic::LoadDeref {
            let val = pb.get_block_def(sh, st.nodes[node as usize].value, block)?;
            /* A mov, left to copy propagation (:650-668). */
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            let mut val = b.alu(NirOp::Mov, &[val.into()])?;
            if let Some(c) = comp {
                /* nir_vector_extract with a constant (nir_builder.h:969-984) */
                val = if c < b.sh.def(val).comps as u64 {
                    channel(&mut b, val, c as u8)?
                } else {
                    let bits = b.sh.def(val).bits;
                    b.undef(1, bits)?
                };
            }
            /* nir_def_replace */
            let old = sh.instr(i).def;
            sh.def_rewrite_uses(old, val);
            sh.instr_remove(i);
            sh.instr_discard(i);
        } else {
            let value = sh.src_def(sh.instr_src(i, 1));
            let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
            let n = num_components;
            let full = (1u32 << n) - 1;
            let new_def = if let Some(c) = comp {
                let old = pb.get_block_def(sh, st.nodes[node as usize].value, block)?;
                let comps = sh.def(old).comps;
                if c < comps as u64 {
                    /* nir_vector_insert_imm (nir_builder.h:988-1008) */
                    let vec = op_vec(comps as u32).ok_or(MaliError::Defect(super::super::Defect::IrIndex))?;
                    let mut srcs = [AluSrc::from(old); 4];
                    for (k, s) in srcs.iter_mut().enumerate().take(comps as usize) {
                        *s = if k as u64 == c { AluSrc::swz(value, &[0]) } else { AluSrc::swz(old, &[k as u8]) };
                    }
                    Builder::at(sh, Cursor::BeforeInstr(i)).alu_comps(vec, comps, &srcs[..comps as usize])?
                } else {
                    old
                }
            } else if wrmask == full {
                /* nir_swizzle of the identity (:713-724): the value, or a
                 * mov to the store's component count. */
                let identity: [u8; 16] = core::array::from_fn(|k| k as u8);
                swizzle(&mut Builder::at(sh, Cursor::BeforeInstr(i)), value, &identity[..n as usize])?
            } else {
                let old = pb.get_block_def(sh, st.nodes[node as usize].value, block)?;
                /* nir_vec_scalars of the new and old lanes (:725-740). */
                let vec = op_vec(n as u32).ok_or(MaliError::Defect(super::super::Defect::IrIndex))?;
                let mut srcs = [AluSrc::from(value); 4];
                for (k, s) in srcs.iter_mut().enumerate().take(n as usize) {
                    let d = if wrmask & (1 << k) != 0 { value } else { old };
                    *s = AluSrc::swz(d, &[k as u8]);
                }
                Builder::at(sh, Cursor::BeforeInstr(i)).alu_comps(vec, n, &srcs[..n as usize])?
            };
            pb.set(sh, st.nodes[node as usize].value, block, Slot::Def(new_def))?;
            sh.instr_remove(i);
            sh.instr_discard(i);
        }
        i = next;
    }
    Ok(())
}

/// `pass_flags` of the `mov` a piece made of a load ([`lower_closed`]),
/// until the whole pass's walk meets it ([`restore_piece`]).
const PIECE: u8 = 0x80;

/// `driver_location` of a function temporary a piece lowered
/// ([`lower_closed`]), which has no other use of the field: no `deref_var`
/// is made of it again (`Shader::deref_var_create`). The whole pass clears
/// it.
pub const CLOSED: u32 = 0x00c1_05ed;

/// The `mov` a piece made in a load's entry takes what the rename walk
/// would give the `mov` it makes of that load when it meets it (:650-668):
/// the next def index, and the tail of its value's use list
/// (`nir_alu_instr` built now). The shader is then the one the whole pass
/// makes alone, to the numbering and the use order.
fn restore_piece(sh: &mut Shader, i: InstrId) {
    if sh.instr(i).pass_flags & PIECE == 0 {
        return;
    }
    sh.instr_mut(i).pass_flags &= !PIECE;
    for k in 0..u32::from(sh.instr(i).num_srcs) {
        let s = sh.instr_src(i, k);
        let d = sh.src_def(s);
        /* unlinked, then linked at the tail */
        sh.src_rewrite(s, d);
    }
    let d = sh.instr(i).def;
    sh.defs[d.ix()].index = sh.imp.ssa_alloc;
    sh.imp.ssa_alloc += 1;
}

/// [`restore_piece`] of every instruction, in the rename walk's order.
fn restore_pieces(sh: &mut Shader) {
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            restore_piece(sh, i);
            i = next;
        }
        b = sh.block_cf_tree_next(b);
    }
}

/// What [`lower_closed`] knows of one variable of its piece.
#[derive(Clone, Copy)]
pub struct Closing {
    state: u8,
    /// A load reads its one store from another block.
    cross: bool,
    stores: u32,
    /// The value of the last store met, and that store's block.
    cur: DefId,
    cur_block: BlockId,
    /// Where the variable lies in the shader's table, once a `deref_var`
    /// of it is met: the table is by creation number.
    var: VarId,
    /// The `deref_var`s of it the piece has.
    derefs: u32,
}

/// [`Closing::state`]: no `deref_var` met; lowered by the piece; left to
/// the whole pass; lowered, and no `deref_var` names it any more.
const UNMET: u8 = 0;
const LOWERED: u8 = 1;
const LEFT: u8 = 2;
const UNNAMED: u8 = 3;

impl Closing {
    /// The variable, when the piece lowered it and took every `deref_var`
    /// of it out: nothing in the shader names it, and its place in the
    /// table can serve another variable ([`give_slots`]).
    pub fn unnamed(&self) -> Option<VarId> {
        (self.state == UNNAMED).then_some(self.var)
    }

    /// The caller still holds the variable: it keeps its place.
    pub fn keep(&mut self) {
        if self.state == UNNAMED {
            self.state = LOWERED;
        }
    }
}

/// In the creation numbers' table (`Numbers::of`) while a translation is
/// open, the entry of a place in the variable table that has no variable:
/// this bit and the next such place, in ascending order from
/// `Numbers::free`; [`NO_SLOT`] ends the list. A creation number is below
/// it.
pub(super) const FREE_SLOT: u32 = 1 << 31;
pub(super) const NO_SLOT: u32 = u32::MAX;

/// The variables of a closed piece that nothing names any more
/// ([`Closing::unnamed`], those the caller did not [`Closing::keep`]) give
/// their places in the variable table to the function temporaries made
/// next (`Shader::var_create`, lowest place first): each inlined call's
/// parameters, locals and temporaries otherwise keep theirs until the
/// translation ends, though the piece left nothing of them. On dEQP's
/// uniform_api.random.23 nine in ten of the walk's variables are such.
///
/// The caller holds no [`VarId`] of them after this: one would name the
/// variable made in its place. A place without a variable is taken out
/// when the translation ends (`Shader::vars_to_creation_order`), and a
/// `deref_var` of one asks for the translation again without pieces
/// (`Shader::reopened`).
pub fn give_slots(sh: &mut Shader, room: &[Closing]) {
    if !sh.numbers.open {
        return;
    }
    /* the link that names the place after `prev`: the list's head, or the
     * entry of the free place `prev` */
    let link = |sh: &Shader, prev: u32| if prev == NO_SLOT { sh.numbers.free } else { sh.numbers.of[prev as usize] };
    /* the place linked last: a piece's variables mostly lie in ascending
     * order, and the next one is then looked for from there */
    let mut last = NO_SLOT;
    for v in room {
        let Some(var) = v.unnamed() else { continue };
        let slot = var.0;
        let mut prev = if last != NO_SLOT && last < slot { last } else { NO_SLOT };
        let next = loop {
            let next = link(sh, prev);
            if next & !FREE_SLOT >= slot {
                break next;
            }
            prev = next & !FREE_SLOT;
        };
        debug_assert!(next & !FREE_SLOT != slot, "a place is given once");
        sh.numbers.of[slot as usize] = next;
        if prev == NO_SLOT {
            sh.numbers.free = FREE_SLOT | slot;
        } else {
            sh.numbers.of[prev as usize] = FREE_SLOT | slot;
        }
        /* no search by name or by mode finds it */
        let gone = &mut sh.vars[slot as usize];
        gone.mode = 0;
        gone.name = "";
        gone.driver_location = 0;
        last = slot;
    }
}

impl<'a> Shader<'_, 'a> {
    /// A place [`give_slots`] freed, the lowest, for the function temporary
    /// `var`, with the next creation number; None when there is none or
    /// `var` is of another mode, and the variable goes to the table's end.
    pub(super) fn var_in_free_slot(&mut self, var: &super::Var<'a>) -> Option<VarId> {
        if !self.numbers.open || self.numbers.free == NO_SLOT || var.mode != mode::FUNCTION_TEMP {
            return None;
        }
        let slot = (self.numbers.free & !FREE_SLOT) as usize;
        self.numbers.free = self.numbers.of[slot];
        self.numbers.of[slot] = self.numbers.next;
        self.numbers.next += 1;
        self.vars[slot] = *var;
        Some(VarId(slot as u32))
    }

    /// Whether the place `v` has no variable ([`give_slots`]).
    pub(super) fn var_slot_free(&self, v: VarId) -> bool {
        self.numbers.open && self.numbers.of.get(v.ix()).is_some_and(|&n| n >= FREE_SLOT)
    }

    /// The translation holds a variable that gave its place away and is
    /// about to name it: as a `deref_var` of a lowered variable
    /// (`Shader::deref_var_create`), the translation is made again without
    /// pieces (`Shader::reopened`).
    pub(super) fn reopen(&mut self) {
        self.piece.reopened = true;
    }
}

/// The whole pass's work on the variables `[lo, hi)` of a closed piece of
/// the translation (from_ir/user_calls.rs: an inlined call's body, whose
/// variables nothing made later names), done when the piece is built and
/// not on the whole shader: the loads and stores of each inlined call
/// otherwise stay in the tables until the translation ends, and dEQP's
/// uniform_api.random.3, .23 and .79 have thousands
/// (docs/notes/mali-shader-nir.md, "The scratch arena").
///
/// Only a variable for which the whole pass makes no phi and no undef is
/// lowered here, so that nothing depends on what lies outside the piece:
/// one read and written whole through its `deref_var` alone, every load of
/// which comes after a store in its own block or, for a variable stored
/// once, lies in a block the store's block dominates (no block of a
/// store's iterated dominance frontier is strictly dominated by it, so
/// the phi builder's walk up from the load meets the store's def first).
/// Every other variable stays for the whole pass; it is never a refusal.
///
/// The variables are named by their creation numbers
/// (`Shader::var_number`), here and in `body` and `listed`: a piece is the
/// variables made between two moments of the translation, wherever each
/// lies in the shader's table. `[lo, hi)` is `Shader::next_var_number` at
/// the piece's two ends.
///
/// `body` is the part of `[lo, hi)` made in the call's body, where every
/// variable is the piece's but those in `listed`, which the caller knows
/// are named outside the piece. Around it, where the caller's own
/// statements stand (the arguments', the copies back), it is the other
/// way: only the variables in `listed` are the piece's (the call's
/// parameters and its `return_tmp`), and every other one made there is
/// the caller's, which it may name again, and stays.
///
/// A lowered load becomes the `mov` of the stored value in its own entry,
/// with its def, so whoever holds the load or its value holds the `mov`;
/// the whole pass gives it the numbering and the use order of its own
/// `mov` ([`restore_piece`]). A store goes, and a `deref_var` nothing
/// reads any more, and their entries serve the instructions made next
/// (`Shader::instr_discard`; the translation ends the reuse). `protected`
/// names the instructions the caller holds, which stay (a store's
/// variable is then left); `gone(i, next)` tells the caller that `i` goes
/// and `next` follows it in its block, and is false for one it cannot
/// let go. The piece is the blocks from `from` on; `room` is the caller's
/// table for every piece, made again here.
pub fn lower_closed<'a>(
    sh: &mut Shader<'_, 'a>,
    (lo, hi): (u32, u32),
    body: (u32, u32),
    from: BlockId,
    listed: &[u32],
    protected: &dyn Fn(InstrId) -> bool,
    gone: &mut dyn FnMut(InstrId, InstrId) -> bool,
    room: &mut AVec<'a, Closing>,
) -> R<()> {
    let made = core::mem::replace(&mut sh.piece.lo, u32::MAX);
    debug_assert!(made == lo, "the piece was opened at its first variable");
    /* first: the caller reads the table of this piece after every call,
     * also of one that lowers nothing */
    room.truncate(0);
    if hi <= lo || made != lo {
        return Ok(());
    }
    room.reserve(sh.arena, (hi - lo) as usize).map_err(oos)?;
    let unmet = Closing {
        state: UNMET,
        cross: false,
        stores: 0,
        cur: DefId::NONE,
        cur_block: BlockId::NONE,
        var: VarId::NONE,
        derefs: 0,
    };
    for _ in lo..hi {
        room.push(sh.arena, unmet).map_err(oos)?;
    }
    let vs = room.as_mut_slice();
    for v in (lo..hi).filter(|v| !(body.0..body.1).contains(v)) {
        vs[(v - lo) as usize].state = LEFT;
    }
    for &v in listed {
        if (lo..hi).contains(&v) {
            vs[(v - lo) as usize].state = if (body.0..body.1).contains(&v) { LEFT } else { UNMET };
        }
    }
    /* a variable of the piece by its `deref_var`: its place in the
     * piece's table, which is by creation number */
    let var_of = |sh: &Shader, d: InstrId| -> Option<usize> {
        let dr = deref::deref(sh, d);
        if dr.deref_type != DerefType::Var {
            return None;
        }
        let n = sh.var_number(dr.var);
        (lo..hi).contains(&n).then(|| (n - lo) as usize)
    };
    let leave = |v: &mut Closing| v.state = LEFT;
    /* which variables: every one starts lowered at its first deref and is
     * left at the first thing the whole pass would answer with a phi, an
     * undef, a vector or a node of its own */
    let metadata = sh.imp.valid_metadata;
    let (mut derefs, mut dominance) = (0u32, false);
    let mut b = from;
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            match sh.instr(i).kind {
                Kind::Deref(_) => {
                    if let Some(k) = var_of(sh, i) {
                        derefs += 1;
                        let var = deref::deref(sh, i).var;
                        vs[k].var = var;
                        vs[k].derefs += 1;
                        if vs[k].state == UNMET {
                            vs[k].state = if sh.var(var).mode == mode::FUNCTION_TEMP { LOWERED } else { LEFT };
                        }
                        /* read by a load, written by a store, nothing else */
                        let d = sh.instr(i).def;
                        for s in sh.foreach_use_including_if(d) {
                            let plain = match sh.src_parent(s) {
                                Parent::Instr(u) => {
                                    matches!(
                                        sh.instr(u).kind,
                                        Kind::Intrinsic { op: NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref, .. }
                                    ) && s == sh.instr_src(u, 0)
                                }
                                Parent::If(_) => false,
                            };
                            if !plain {
                                leave(&mut vs[k]);
                            }
                        }
                    }
                }
                Kind::Intrinsic {
                    op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref),
                    num_components,
                    ..
                } => {
                    let d = intrinsic_deref(sh, i)?;
                    if let Some(k) = var_of(sh, d) {
                        if op == NirIntrinsic::StoreDeref {
                            let value = sh.src_def(sh.instr_src(i, 1));
                            let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
                            let (comps, bits) = value_shape(deref::deref(sh, d).ty);
                            let stored = *sh.def(value);
                            /* a masked or narrower store is a vector or a
                             * mov of the whole pass's; a store the caller
                             * holds stays; one after a load that read
                             * another block's needs the phi builder */
                            if wrmask != (1u32 << num_components) - 1
                                || stored.comps != num_components
                                || (stored.comps, stored.bits) != (comps, bits)
                                || protected(i)
                                || vs[k].cross
                            {
                                leave(&mut vs[k]);
                            }
                            vs[k].stores += 1;
                            vs[k].cur = value;
                            vs[k].cur_block = b;
                        } else if vs[k].stores == 0 {
                            /* a load before any store: an undef */
                            leave(&mut vs[k]);
                        } else {
                            let (cur, me) = (*sh.def(vs[k].cur), *sh.def(sh.instr(i).def));
                            if (cur.comps, cur.bits) != (me.comps, me.bits) {
                                leave(&mut vs[k]);
                            } else if vs[k].cur_block != b && vs[k].state == LOWERED {
                                if !dominance {
                                    sh.calc_dominance();
                                    dominance = true;
                                }
                                if vs[k].stores == 1 && sh.block_dominates(vs[k].cur_block, b) {
                                    vs[k].cross = true;
                                } else {
                                    leave(&mut vs[k]);
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    /* the walk's dominance is of a shader half built: no pass takes it */
    sh.imp.valid_metadata = metadata;
    /* a deref of the piece's variables lies where the piece does not look
     * (before `from`), or one was taken out: nothing is known of its uses */
    if derefs != sh.piece.derefs {
        return Ok(());
    }
    let mut any = false;
    for v in vs.iter_mut() {
        if v.state == LOWERED {
            /* lowered only from a `deref_var` met, which gave its place */
            sh.vars[v.var.ix()].driver_location = CLOSED;
            any = true;
        }
        v.cur = DefId::NONE;
    }
    if !any {
        return Ok(());
    }
    /* the rename: a store sets its variable's value and goes, a load is
     * the mov of that value */
    let mut b = from;
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } =
                sh.instr(i).kind
            {
                let d = intrinsic_deref(sh, i)?;
                if let Some(k) = var_of(sh, d).filter(|&k| vs[k].state == LOWERED) {
                    if op == NirIntrinsic::StoreDeref {
                        vs[k].cur = sh.src_def(sh.instr_src(i, 1));
                        /* a store the caller cannot let go stays, with no
                         * load left to read it: the whole pass takes it */
                        if gone(i, next) {
                            sh.instr_remove(i);
                            sh.instr_discard(i);
                        }
                    } else {
                        let val = vs[k].cur;
                        let s = sh.instr_src(i, 0);
                        sh.src_rewrite(s, val);
                        /* nir_mov_alu's swizzle: the identity over the
                         * value's lanes */
                        let comps = sh.def(val).comps;
                        let mut swz: [u8; 16] = core::array::from_fn(|c| c as u8);
                        for c in swz.iter_mut().skip(comps as usize) {
                            *c = comps - 1;
                        }
                        sh.set_src_swizzle(s, swz)?;
                        let e = sh.instr_mut(i);
                        e.kind = Kind::Alu { op: NirOp::Mov, fp_math_ctrl: 0, nsw: false, nuw: false };
                        e.pass_flags |= PIECE;
                    }
                    /* the deref, once nothing reads it */
                    if sh.def_is_unused(sh.instr(d).def) && !protected(d) && gone(d, sh.instr_next(d)) {
                        sh.instr_remove(d);
                        sh.instr_discard(d);
                        vs[k].derefs -= 1;
                    }
                }
            }
            i = next;
        }
        b = sh.block_cf_tree_next(b);
    }
    /* a lowered variable none of whose `deref_var`s is left: every one of
     * them was met here (the count above), so nothing names it */
    for v in vs.iter_mut() {
        if v.state == LOWERED && v.derefs == 0 {
            v.state = UNNAMED;
        }
    }
    sh.piece.ran = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::tests::{load, store, two_vec_ctors, var, vec_ctor};
    use super::super::{mode, Builder, Shader, Stage, VarId};
    use super::lower_vars_to_ssa;
    use crate::shaderc::online::arena::Arena;

    /// A piece of the translation ([`super::lower_closed`]) and then the
    /// whole pass leave the shader the whole pass leaves alone, to the
    /// def numbers. Of the piece's variables, `a` (stored whole, then
    /// loaded twice in its block) is the piece's: its loads are `mov`s and
    /// its store and derefs are gone before the whole pass runs. `m`
    /// (a masked store: a `vec4` of the whole pass's), `e` (loaded before
    /// any store: an undef) and `k` (which the caller says is named
    /// outside the piece) wait for the whole pass. The case is made up.
    #[test]
    fn a_piece_and_the_whole_pass_make_the_whole_pass_s_shader() {
        use super::super::remove_dead_variables::remove_dead_variables;
        use super::super::NirOp;
        use crate::shaderc::online::arena::AVec;
        fn built(piece: bool) -> std::string::String {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
            let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
            let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
            if piece {
                sh.number_vars().unwrap();
                sh.piece_open();
            }
            let lo = sh.next_var_number();
            let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
            let m = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "m");
            let e = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "e");
            let k = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "k");
            let (at, start) = (sh.after_impl(), sh.start_block());
            let mut b = Builder::at(&mut sh, at);
            let d = b.deref_var(u).unwrap();
            let x = load(&mut b, d, 4);
            let d = b.deref_var(a).unwrap();
            store(&mut b, d, x, 4, 0xf);
            let d = b.deref_var(a).unwrap();
            let y = load(&mut b, d, 4);
            let d = b.deref_var(m).unwrap();
            store(&mut b, d, y, 4, 0x3);
            let d = b.deref_var(m).unwrap();
            let z = load(&mut b, d, 4);
            let d = b.deref_var(e).unwrap();
            let w = load(&mut b, d, 4);
            let d = b.deref_var(k).unwrap();
            store(&mut b, d, w, 4, 0xf);
            let d = b.deref_var(k).unwrap();
            let v = load(&mut b, d, 4);
            let s = b.alu(NirOp::Fadd, &[y.into(), z.into()]).unwrap();
            let s = b.alu(NirOp::Fadd, &[s.into(), v.into()]).unwrap();
            let d = b.deref_var(a).unwrap();
            let y = load(&mut b, d, 4);
            let s = b.alu(NirOp::Fadd, &[s.into(), y.into()]).unwrap();
            let d = b.deref_var(out).unwrap();
            store(&mut b, d, s, 4, 0xf);
            if piece {
                let hi = sh.next_var_number();
                let mut room = AVec::new();
                let listed = [sh.var_number(k)];
                super::lower_closed(
                    &mut sh,
                    (lo, hi),
                    (lo, hi),
                    start,
                    &listed,
                    &|_| false,
                    &mut |_, _| true,
                    &mut room,
                )
                .unwrap();
                let text = printed(&mut sh);
                assert!(!text.contains("deref_var &a "), "a's derefs are gone:\n{text}");
                for (left, derefs) in [("deref_var &m ", 2), ("deref_var &e ", 1), ("deref_var &k ", 2)] {
                    assert_eq!(text.matches(left).count(), derefs, "{left}stays:\n{text}");
                }
                assert_eq!(text.matches("@store_deref").count(), 3, "a's store is gone:\n{text}");
                assert_eq!(text.matches("@load_deref").count(), 4, "a's loads are movs:\n{text}");
            }
            sh.vars_to_creation_order().unwrap();
            assert!(lower_vars_to_ssa(&mut sh).unwrap());
            sh.validate("nir_lower_vars_to_ssa");
            remove_dead_variables(&mut sh, mode::FUNCTION_TEMP).unwrap();
            printed(&mut sh)
        }
        let whole = built(false);
        assert!(whole.contains("mov") && !whole.contains("function_temp"), "{whole}");
        assert_eq!(built(true), whole);
    }

    /// The variables of `sh`, whose translation is open, moved within the
    /// table: the one at `k` to `to[k]`, with its creation number, and
    /// every instruction that names it follows. What a table whose entries
    /// are not taken in the order the variables are made in looks like.
    fn moved(sh: &mut Shader, to: &[u32]) {
        use super::super::{Deref, Kind};
        let vars: std::vec::Vec<_> = sh.vars.iter().copied().collect();
        let numbers: std::vec::Vec<u32> = sh.numbers.of.iter().copied().collect();
        assert_eq!((vars.len(), numbers.len()), (to.len(), to.len()));
        for (k, &t) in to.iter().enumerate() {
            sh.vars[t as usize] = vars[k];
            sh.numbers.of[t as usize] = numbers[k];
        }
        for ins in sh.instrs.as_mut_slice() {
            if let Kind::Deref(Deref { var: v, .. }) | Kind::Intrinsic { name: v, .. } = &mut ins.kind {
                if let Some(&t) = to.get(v.ix()) {
                    *v = VarId(t);
                }
            }
        }
    }

    /// The step at a translation's end (`Shader::vars_to_creation_order`)
    /// puts the variables where their creation numbers say and takes every
    /// `deref_var` and every intrinsic's `name` along: of a shader whose
    /// variables were moved about the table ([`moved`]) it gives back the
    /// shader as it was built, and the numbers are dropped. A table in the
    /// order already is left as it is. The case is made up.
    #[test]
    fn the_creation_order_step_gives_back_a_shader_whose_variables_were_moved() {
        use super::super::Kind;
        const MADE: [&str; 5] = ["gl_Position", "u", "a", "idle", "c"];
        fn names<'a>(sh: &Shader<'_, 'a>) -> std::vec::Vec<&'a str> {
            (0..sh.num_vars()).map(|v| sh.var(VarId(v)).name).collect()
        }
        fn built(to: Option<&[u32]>) -> std::string::String {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
            /* one made before the translation opens takes the first number */
            let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
            sh.number_vars().unwrap();
            let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
            let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
            /* named by no instruction */
            let idle = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "idle");
            let c = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "c");
            assert_eq!([out, u, a, idle, c].map(|v| sh.var_number(v)), [0, 1, 2, 3, 4]);
            assert_eq!(sh.next_var_number(), 5);
            let at = sh.after_impl();
            let mut b = Builder::at(&mut sh, at);
            let d = b.deref_var(u).unwrap();
            let mut x = load(&mut b, d, 4);
            for v in [c, a, c] {
                let d = b.deref_var(v).unwrap();
                store(&mut b, d, x, 4, 0xf);
                let d = b.deref_var(v).unwrap();
                x = load(&mut b, d, 4);
            }
            let d = b.deref_var(out).unwrap();
            store(&mut b, d, x, 4, 0xf);
            /* an intrinsic's `name` (nir_lower_io's; any intrinsic here) */
            let named = sh.block_last_instr(sh.start_block());
            let Kind::Intrinsic { name, .. } = &mut sh.instr_mut(named).kind else { panic!("the last store") };
            *name = c;
            let as_built = printed(&mut sh);
            if let Some(to) = to {
                moved(&mut sh, to);
                let stays = to.iter().enumerate().all(|(k, &t)| k == t as usize);
                assert_eq!(names(&sh) == MADE, stays, "the moved variables lie in another order");
                assert_eq!(sh.var(VarId(to[c.ix()])).name, "c");
                assert_eq!(sh.var_number(VarId(to[c.ix()])), 4, "a variable keeps its number where it lies");
                assert_eq!(sh.next_var_number(), 5);
            }
            sh.vars_to_creation_order().unwrap();
            assert!(!sh.numbers.open && sh.numbers.of.is_empty(), "the numbers are dropped");
            let Kind::Intrinsic { name, .. } = sh.instr(named).kind else { panic!("the last store") };
            assert_eq!((name, sh.var(name).name), (c, "c"), "the intrinsic's name follows its variable");
            assert_eq!(names(&sh), MADE, "the table in the order they were made in");
            sh.validate("the creation order");
            let text = printed(&mut sh);
            assert_eq!(text, as_built, "the shader as it was built");
            text
        }
        let whole = built(None);
        /* a cycle of all five, one of three beside two that stay, two
         * swaps, and the identity */
        for to in [[1, 2, 3, 4, 0], [3, 1, 0, 2, 4], [4, 2, 1, 3, 0], [0, 1, 2, 3, 4]] {
            assert_eq!(built(Some(&to)), whole, "{to:?}");
        }
    }

    /// A piece is the variables made between two moments, by their
    /// creation numbers, wherever they lie in the table: with the piece's
    /// variables moved among the others' ([`moved`]) before it closes,
    /// `lower_closed` lowers the same ones (`p` and `a`, not `t`, `r` or
    /// the uniform that now lies between them), and after the step at the
    /// translation's end the whole pass makes the shader it makes alone.
    /// The case is made up.
    #[test]
    fn a_piece_is_its_creation_numbers_wherever_its_variables_lie() {
        use super::super::remove_dead_variables::remove_dead_variables;
        use crate::shaderc::online::arena::AVec;
        fn built(piece: Option<&[u32]>) -> std::string::String {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
            sh.number_vars().unwrap();
            let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
            let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
            sh.piece_open();
            let lo = sh.next_var_number();
            let t = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "t");
            let p = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "p");
            let body = sh.next_var_number();
            let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
            let r = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "r");
            let hi = sh.next_var_number();
            let (at, start) = (sh.after_impl(), sh.start_block());
            let mut b = Builder::at(&mut sh, at);
            let d = b.deref_var(u).unwrap();
            let mut x = load(&mut b, d, 4);
            for v in [t, p, a, r] {
                let d = b.deref_var(v).unwrap();
                store(&mut b, d, x, 4, 0xf);
                let d = b.deref_var(v).unwrap();
                x = load(&mut b, d, 4);
            }
            let d = b.deref_var(out).unwrap();
            store(&mut b, d, x, 4, 0xf);
            if let Some(to) = piece {
                let listed = [sh.var_number(p), sh.var_number(r)];
                moved(&mut sh, to);
                let mut room = AVec::new();
                super::lower_closed(
                    &mut sh,
                    (lo, hi),
                    (body, hi),
                    start,
                    &listed,
                    &|_| false,
                    &mut |_, _| true,
                    &mut room,
                )
                .unwrap();
                let text = printed(&mut sh);
                for gone in ["deref_var &p ", "deref_var &a "] {
                    assert!(!text.contains(gone), "{gone}is the piece's:\n{text}");
                }
                for left in ["deref_var &t ", "deref_var &r "] {
                    assert_eq!(text.matches(left).count(), 2, "{left}stays:\n{text}");
                }
                assert_eq!(text.matches("deref_var &u ").count(), 1, "u is not the piece's:\n{text}");
            }
            sh.vars_to_creation_order().unwrap();
            assert!(lower_vars_to_ssa(&mut sh).unwrap());
            sh.validate("nir_lower_vars_to_ssa");
            remove_dead_variables(&mut sh, mode::FUNCTION_TEMP).unwrap();
            printed(&mut sh)
        }
        let whole = built(None);
        /* the piece's variables at the table's start in reverse, the
         * uniform between them; and each where it was made */
        for to in [[5, 2, 4, 3, 1, 0], [0, 1, 2, 3, 4, 5]] {
            assert_eq!(built(Some(&to)), whole, "{to:?}");
        }
    }

    /// Around the body of a piece's call only the variables the caller
    /// lists are the piece's (a call's `param` and `return_tmp`), in the
    /// body all but those it lists: `p` (made before the body, listed) and
    /// `a` (made in it) are lowered, `t` (made before the body, the
    /// caller's own) and `r` (made in the body, listed: named outside)
    /// wait for the whole pass, though each is stored whole and then
    /// loaded in its block. The whole pass then makes the shader it makes
    /// alone. The case is made up.
    #[test]
    fn around_the_body_only_the_listed_variables_are_the_piece_s() {
        use super::super::remove_dead_variables::remove_dead_variables;
        use crate::shaderc::online::arena::AVec;
        fn built(piece: bool) -> std::string::String {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
            let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
            let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
            if piece {
                sh.number_vars().unwrap();
                sh.piece_open();
            }
            let lo = sh.next_var_number();
            let t = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "t");
            let p = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "p");
            let body = sh.next_var_number();
            let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
            let r = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "r");
            let (at, start) = (sh.after_impl(), sh.start_block());
            let mut b = Builder::at(&mut sh, at);
            let d = b.deref_var(u).unwrap();
            let mut x = load(&mut b, d, 4);
            for v in [t, p, a, r] {
                let d = b.deref_var(v).unwrap();
                store(&mut b, d, x, 4, 0xf);
                let d = b.deref_var(v).unwrap();
                x = load(&mut b, d, 4);
            }
            let d = b.deref_var(out).unwrap();
            store(&mut b, d, x, 4, 0xf);
            if piece {
                let hi = sh.next_var_number();
                let mut room = AVec::new();
                let listed = [sh.var_number(p), sh.var_number(r)];
                super::lower_closed(
                    &mut sh,
                    (lo, hi),
                    (body, hi),
                    start,
                    &listed,
                    &|_| false,
                    &mut |_, _| true,
                    &mut room,
                )
                .unwrap();
                let text = printed(&mut sh);
                for gone in ["deref_var &p ", "deref_var &a "] {
                    assert!(!text.contains(gone), "{gone}is the piece's:\n{text}");
                }
                for left in ["deref_var &t ", "deref_var &r "] {
                    assert_eq!(text.matches(left).count(), 2, "{left}stays:\n{text}");
                }
            }
            sh.vars_to_creation_order().unwrap();
            assert!(lower_vars_to_ssa(&mut sh).unwrap());
            sh.validate("nir_lower_vars_to_ssa");
            remove_dead_variables(&mut sh, mode::FUNCTION_TEMP).unwrap();
            printed(&mut sh)
        }
        assert_eq!(built(true), built(false));
    }

    /// A piece that lowered every temporary leaves the whole pass its
    /// `mov`s to number, and the pass has made progress as it would have.
    #[test]
    fn a_piece_that_leaves_nothing_is_still_the_whole_pass() {
        use super::super::remove_dead_variables::remove_dead_variables;
        use crate::shaderc::online::arena::AVec;
        fn built(piece: bool) -> std::string::String {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
            let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
            let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
            if piece {
                sh.number_vars().unwrap();
                sh.piece_open();
            }
            let lo = sh.next_var_number();
            let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
            let (at, start) = (sh.after_impl(), sh.start_block());
            let mut b = Builder::at(&mut sh, at);
            let d = b.deref_var(u).unwrap();
            let x = load(&mut b, d, 4);
            let d = b.deref_var(a).unwrap();
            store(&mut b, d, x, 4, 0xf);
            let d = b.deref_var(a).unwrap();
            let y = load(&mut b, d, 4);
            let d = b.deref_var(out).unwrap();
            store(&mut b, d, y, 4, 0xf);
            if piece {
                let hi = sh.next_var_number();
                let mut room = AVec::new();
                super::lower_closed(&mut sh, (lo, hi), (lo, hi), start, &[], &|_| false, &mut |_, _| true, &mut room)
                    .unwrap();
                assert!(!printed(&mut sh).contains("deref_var &a "));
            }
            sh.vars_to_creation_order().unwrap();
            assert!(lower_vars_to_ssa(&mut sh).unwrap());
            remove_dead_variables(&mut sh, mode::FUNCTION_TEMP).unwrap();
            printed(&mut sh)
        }
        assert_eq!(built(true), built(false));
    }

    /// A `deref_var` of a variable a piece lowered is reported
    /// (`Shader::reopened`): its stores are gone, and the translation is
    /// made again without pieces. One of a variable the piece left is not.
    #[test]
    fn a_variable_named_after_its_piece_is_reported() {
        use crate::shaderc::online::arena::AVec;
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
        sh.number_vars().unwrap();
        sh.piece_open();
        let lo = sh.next_var_number();
        let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
        let e = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "e");
        let (at, start) = (sh.after_impl(), sh.start_block());
        let mut b = Builder::at(&mut sh, at);
        let d = b.deref_var(u).unwrap();
        let x = load(&mut b, d, 4);
        let d = b.deref_var(a).unwrap();
        store(&mut b, d, x, 4, 0xf);
        let d = b.deref_var(a).unwrap();
        load(&mut b, d, 4);
        let d = b.deref_var(e).unwrap();
        load(&mut b, d, 4);
        let hi = sh.next_var_number();
        let mut room = AVec::new();
        super::lower_closed(&mut sh, (lo, hi), (lo, hi), start, &[], &|_| false, &mut |_, _| true, &mut room).unwrap();
        let at = sh.after_impl();
        Builder::at(&mut sh, at).deref_var(e).unwrap();
        assert!(!sh.reopened(), "e waits for the whole pass");
        Builder::at(&mut sh, at).deref_var(a).unwrap();
        assert!(sh.reopened(), "a was lowered by the piece");
    }

    /// The variables a piece lowered and no longer names give their places
    /// away ([`super::give_slots`]): the next function temporaries take
    /// them, lowest first, and no variable of another mode does; a
    /// `deref_var` of a place without a variable is reported; and when the
    /// translation ends the table has the variables that are left, in the
    /// order they were made in.
    #[test]
    fn a_lowered_variable_s_place_serves_the_next_temporary() {
        use crate::shaderc::online::arena::AVec;
        fn names<'a>(sh: &Shader<'_, 'a>) -> std::vec::Vec<&'a str> {
            (0..sh.num_vars()).map(|v| sh.var(VarId(v)).name).collect()
        }
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
        sh.number_vars().unwrap();
        sh.piece_open();
        let lo = sh.next_var_number();
        let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
        let e = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "e");
        let c = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "c");
        let k = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "k");
        let (at, start) = (sh.after_impl(), sh.start_block());
        let mut b = Builder::at(&mut sh, at);
        let d = b.deref_var(u).unwrap();
        let x = load(&mut b, d, 4);
        for v in [a, c, k] {
            let d = b.deref_var(v).unwrap();
            store(&mut b, d, x, 4, 0xf);
            let d = b.deref_var(v).unwrap();
            load(&mut b, d, 4);
        }
        /* read before any store: the whole pass's, with its deref */
        let d = b.deref_var(e).unwrap();
        load(&mut b, d, 4);
        let hi = sh.next_var_number();
        let mut room = AVec::new();
        super::lower_closed(&mut sh, (lo, hi), (lo, hi), start, &[], &|_| false, &mut |_, _| true, &mut room).unwrap();
        let unnamed: std::vec::Vec<_> = room.as_slice().iter().filter_map(|v| v.unnamed()).collect();
        assert_eq!(unnamed, [a, c, k], "the three lowered, and not e");
        /* the caller holds k */
        room.as_mut_slice()[(sh.var_number(k) - lo) as usize].keep();
        super::give_slots(&mut sh, room.as_slice());
        assert!(sh.var_slot_free(a) && sh.var_slot_free(c));
        assert!(!sh.var_slot_free(e) && !sh.var_slot_free(k) && !sh.var_slot_free(u));
        /* a piece that lowers nothing leaves an empty table */
        sh.piece_open();
        let at_end = sh.next_var_number();
        super::lower_closed(
            &mut sh,
            (at_end, at_end),
            (at_end, at_end),
            start,
            &[],
            &|_| false,
            &mut |_, _| true,
            &mut room,
        )
        .unwrap();
        assert!(room.is_empty(), "no entry of the piece before is left to read");
        let w = var(&mut sh, mode::UNIFORM, 4, 1, "w");
        assert_eq!(w.0, 5, "a uniform goes to the table's end");
        let x = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "x");
        assert_eq!(x, a, "the lowest place first");
        assert!(sh.var_number(x) > sh.var_number(w), "with the next creation number");
        assert!(!sh.var_slot_free(x) && sh.var_slot_free(c));
        let at = sh.after_impl();
        Builder::at(&mut sh, at).deref_var(x).unwrap();
        assert!(!sh.reopened(), "x is a variable as any other");
        assert_eq!(names(&sh), ["u", "x", "e", "", "k", "w"]);
        sh.vars_to_creation_order().unwrap();
        assert_eq!(names(&sh), ["u", "e", "k", "w", "x"], "c's place is gone, and x is the last made");
        let text = printed(&mut sh);
        assert!(
            text.contains("deref_var &x ") && text.contains("deref_var &e "),
            "each deref follows its variable:\n{text}"
        );

        /* a place without a variable, named */
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let u = var(&mut sh, mode::UNIFORM, 4, 1, "u");
        sh.number_vars().unwrap();
        sh.piece_open();
        let lo = sh.next_var_number();
        let a = var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "a");
        let (at, start) = (sh.after_impl(), sh.start_block());
        let mut b = Builder::at(&mut sh, at);
        let d = b.deref_var(u).unwrap();
        let x = load(&mut b, d, 4);
        let d = b.deref_var(a).unwrap();
        store(&mut b, d, x, 4, 0xf);
        let hi = sh.next_var_number();
        let mut room = AVec::new();
        super::lower_closed(&mut sh, (lo, hi), (lo, hi), start, &[], &|_| false, &mut |_, _| true, &mut room).unwrap();
        super::give_slots(&mut sh, room.as_slice());
        assert!(!sh.reopened());
        let at = sh.after_impl();
        Builder::at(&mut sh, at).deref_var(a).unwrap();
        assert!(sh.reopened(), "a's place has no variable");
    }

    /// Structure members are nodes of their own, found by their index
    /// (get_deref_node_recur, :163-172; path_may_be_aliased_node,
    /// :332-338). A store to `t.v[%i]` makes `t.v[1]` aliased (an
    /// indirect at `v`'s level), so it stays in memory; `t.x` is another
    /// member, so its load becomes a `mov` of the value stored and its
    /// store goes. The case is made up; the result follows Mesa's code
    /// as written (no Mesa print of it is drawn).
    #[test]
    fn a_member_is_lowered_unless_an_indirect_reaches_it() {
        const BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp int i (~0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none T t
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &u (uniform highp float)
    32     %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &i (uniform highp int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &t (function_temp T)
    32     %6 = deref_struct &%5->x (function_temp float)  // &t.x
                @store_deref (%6, %2) (wrmask=x, access=none)
    32     %7 = deref_struct &%5->v (function_temp float[2])  // &t.v
    32     %8 = deref_array &(*%7)[1] (function_temp float)  // &t.v[1]
                @store_deref (%8, %2) (wrmask=x, access=none)
    32     %9 = deref_array &(*%7)[%4] (function_temp float)  // &t.v[%4]
                @store_deref (%9, %2) (wrmask=x, access=none)
    32    %10 = @load_deref (%6) (access=none)
    32    %11 = @load_deref (%8) (access=none)
    32    %12 = fadd %10, %11
                // succs: b1
    block b1:
}
";
        const AFTER: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none T t
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &u (uniform highp float)
    32     %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &i (uniform highp int)
    32     %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &t (function_temp T)
    32     %6 = deref_struct &%5->x (function_temp float)  // &t.x
    32     %7 = deref_struct &%5->v (function_temp float[2])  // &t.v
    32     %8 = deref_array &(*%7)[1] (function_temp float)  // &t.v[1]
                @store_deref (%8, %2) (wrmask=x, access=none)
    32     %9 = deref_array &(*%7)[%4] (function_temp float)  // &t.v[%4]
                @store_deref (%9, %2) (wrmask=x, access=none)
    32    %10 = mov %2
    32    %11 = @load_deref (%8) (access=none)
    32    %12 = fadd %10, %11
                // succs: b1
    block b1:
}
";
        check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_vars_to_ssa);
    }

    /// [`vec_ctor`] after `nir_lower_vars_to_ssa`, as Mesa 26.2.1 printed
    /// it in the linker's `gl_nir_opts` (`NIR_DEBUG=print_vs`): the undef
    /// for the lanes never written at the start, a `mov` per load, a
    /// `vec4` per masked store, the derefs left.
    #[test]
    fn a_constructor_becomes_vecs_as_mesa_makes_them() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        vec_ctor(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let want = "
impl main {
    decl_var  INTERP_MODE_NONE none highp vec4 vec_ctor
    decl_var  INTERP_MODE_NONE none float const_temp
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = deref_var &const_temp (function_temp float)
    32     %2 = load_const (0x3f800000 = 1.000000)
    32     %3 = deref_var &vec_ctor (function_temp highp vec4)
    32     %4 = deref_var &const_temp (function_temp float)
    32     %5 = mov %2 (0x3f800000)
    32x4   %6 = mov %5.xxxx
    32x4   %7 = vec4 %0.x, %0.y, %0.z, %6.w
    32     %8 = deref_var &vec_ctor (function_temp highp vec4)
    32     %9 = deref_var &a_pos (shader_in highp vec3)
    32x3  %10 = @load_deref (%9) (access=none)
    32x2  %11 = mov %10.xy
    32x4  %12 = mov %11.xyxx
    32x4  %13 = vec4 %12.x, %12.y, %7.z, %7.w
    32    %14 = deref_var &vec_ctor (function_temp highp vec4)
    32    %15 = deref_var &u_w (uniform highp float)
    32    %16 = @load_deref (%15) (access=none)
    32x4  %17 = mov %16.xxxx
    32x4  %18 = vec4 %13.x, %13.y, %17.z, %13.w
    32    %19 = deref_var &gl_Position (shader_out highp vec4)
    32    %20 = deref_var &vec_ctor (function_temp highp vec4)
    32x4  %21 = mov %18
                @store_deref (%19, %21) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// Two constructors read before written: each undef is inserted at
    /// the start of the impl when its variable is first read, so the
    /// second one comes first (`nir_before_impl`, nir_phi_builder.c:218).
    /// The middle of Mesa's dump is the same pattern as above.
    #[test]
    fn undefs_go_to_the_start_in_reverse_order() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        two_vec_ctors(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let got = printed(&mut sh);
        let head = "    block b0:   // preds:
    32x4   %0 = undefined
    32x4   %1 = undefined
    32     %2 = deref_var &const_temp (function_temp float)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32     %4 = deref_var &const_temp#1 (function_temp float)
    32     %5 = load_const (0x40000000 = 2.000000)
    32     %6 = deref_var &vec_ctor (function_temp highp vec4)
    32     %7 = deref_var &const_temp (function_temp float)
    32     %8 = mov %3 (0x3f800000)
    32x4   %9 = mov %8.xxxx
    32x4  %10 = vec4 %1.x, %1.y, %1.z, %9.w
";
        let tail = "
    32    %25 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %26 = deref_var &const_temp#1 (function_temp float)
    32    %27 = mov %5 (0x40000000)
    32x4  %28 = mov %27.xxxx
    32x4  %29 = vec4 %0.x, %0.y, %0.z, %28.w
    32    %30 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %31 = deref_var &u_w (uniform highp float)
    32    %32 = @load_deref (%31) (access=none)
    32x4  %33 = mov %32.xxxx
    32x4  %34 = vec4 %33.x, %29.y, %29.z, %29.w
    32    %35 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %36 = deref_var &a_pos (shader_in highp vec3)
    32x3  %37 = @load_deref (%36) (access=none)
    32    %38 = mov %37.z
    32x4  %39 = mov %38.xxxx
    32x4  %40 = vec4 %34.x, %39.y, %34.z, %34.w
    32    %41 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32    %42 = deref_var &a_pos (shader_in highp vec3)
    32x3  %43 = @load_deref (%42) (access=none)
    32    %44 = mov %43.y
    32x4  %45 = mov %44.xxxx
    32x4  %46 = vec4 %40.x, %40.y, %45.z, %40.w
    32    %47 = deref_var &v (shader_out highp vec4)
    32    %48 = deref_var &vec_ctor#0 (function_temp highp vec4)
    32x4  %49 = mov %46
                @store_deref (%47, %49) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert!(got.contains(head), "{got}");
        assert!(got.ends_with(tail), "{got}");
    }

    /// No function temporary, or one never read nor written: no progress
    /// and nothing changed, as Mesa (`nir_no_progress`, :811-813 and
    /// :859-861).
    #[test]
    fn no_local_access_is_no_progress() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let out = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let c = b.load_const(32, &[0; 4]).unwrap();
        let o = b.deref_var(out).unwrap();
        store(&mut b, o, c, 4, 0xf);
        let before = printed(&mut sh);
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(false));
        var(&mut sh, mode::FUNCTION_TEMP, 4, 1, "unused");
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(false));
        sh.var_remove(VarId(1));
        assert_eq!(printed(&mut sh), before);
    }

    /// A deref of a local used other than by a load or a store's deref
    /// (here stored as a value) is a complex use: Mesa leaves the
    /// variable alone (:420-427 with `nir_deref_instr_has_complex_use`).
    #[test]
    fn a_complex_use_leaves_the_variable() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let t = var(&mut sh, mode::FUNCTION_TEMP, 1, 1, "t");
        let p = var(&mut sh, mode::FUNCTION_TEMP, 1, 1, "p");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let pd = b.deref_var(p).unwrap();
        let td = b.deref_var(t).unwrap();
        store(&mut b, pd, td, 1, 0x1);
        let td2 = b.deref_var(t).unwrap();
        load(&mut b, td2, 1);
        let before = printed(&mut sh);
        /* p is lowered (its store goes); t keeps its load. */
        assert_eq!(lower_vars_to_ssa(&mut sh), Ok(true));
        let after = printed(&mut sh);
        assert_ne!(before, after);
        assert!(after.contains("@load_deref"));
        assert!(!after.contains("@store_deref"));
    }

    /// The columns of a local matrix stored and loaded at constant indices
    /// become SSA values: algfold_189_half (fragment), the
    /// nir_lower_vars_to_ssa of the link's second gl_nir_opts round (the
    /// first round's nir_opt_copy_prop made the indices constants).
    #[test]
    fn matrix_columns_become_values() {
        check(Stage::Fragment, COLUMNS_BEFORE, Some(COLUMNS_AFTER), &mut lower_vars_to_ssa);
    }

    const COLUMNS_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp float u_x (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float u_q (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float u_a (~0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float u_b (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat3 mat_ctor
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x00000002 = 0.000000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32x3   %4 = load_const (0x3f000000, 0x3f000000, 0x3f000000) = (0.500000, 0.500000, 0.500000)
    32     %5 = deref_var &u_q (uniform highp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &u_a (uniform highp float)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &u_b (uniform highp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = fneg %6 // preserve:inf
    32    %12 = deref_var &u_x (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &mat_ctor (function_temp highp mat3)
    32    %15 = deref_array &(*%14)[0] (function_temp highp vec3)  // &mat_ctor[0]
    32x3  %16 = vec3 %6, %8, %0 (0x0)
                @store_deref (%15, %16) (wrmask=xyz, access=none)
    32    %17 = deref_array &(*%14)[1] (function_temp highp vec3)  // &mat_ctor[1]
    32x3  %18 = vec3 %8, %8, %6
                @store_deref (%17, %18) (wrmask=xyz, access=none)
    32    %19 = deref_array &(*%14)[2] (function_temp highp vec3)  // &mat_ctor[2]
    32x3  %20 = vec3 %10, %11, %13
                @store_deref (%19, %20) (wrmask=xyz, access=none)
    32x3  %21 = @load_deref (%15) (access=none)
    32x3  %22 = fmul %21, %4 (0.500000, 0.500000, 0.500000).xxx
    32x3  %23 = @load_deref (%17) (access=none)
    32x3  %24 = fmul %23, %4 (0.500000, 0.500000, 0.500000).yyy
    32x3  %25 = fadd %22, %24
    32x3  %26 = @load_deref (%19) (access=none)
    32x3  %27 = fmul %26, %4 (0.500000, 0.500000, 0.500000).zzz
    32x3  %28 = fadd %25, %27
    32    %29 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %30 = vec4 %28.x, %28.y, %28.z, %3 (0x3f800000)
                @store_deref (%29, %30) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

    const COLUMNS_AFTER: &str = r"
impl main {
    decl_var  INTERP_MODE_NONE none highp mat3 mat_ctor
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = load_const (0x00000001 = 0.000000)
    32     %2 = load_const (0x00000002 = 0.000000)
    32     %3 = load_const (0x3f800000 = 1.000000)
    32x3   %4 = load_const (0x3f000000, 0x3f000000, 0x3f000000) = (0.500000, 0.500000, 0.500000)
    32     %5 = deref_var &u_q (uniform highp float)
    32     %6 = @load_deref (%5) (access=none)
    32     %7 = deref_var &u_a (uniform highp float)
    32     %8 = @load_deref (%7) (access=none)
    32     %9 = deref_var &u_b (uniform highp float)
    32    %10 = @load_deref (%9) (access=none)
    32    %11 = fneg %6 // preserve:inf
    32    %12 = deref_var &u_x (uniform highp float)
    32    %13 = @load_deref (%12) (access=none)
    32    %14 = deref_var &mat_ctor (function_temp highp mat3)
    32    %15 = deref_array &(*%14)[0] (function_temp highp vec3)  // &mat_ctor[0]
    32x3  %16 = vec3 %6, %8, %0 (0x0)
    32    %17 = deref_array &(*%14)[1] (function_temp highp vec3)  // &mat_ctor[1]
    32x3  %18 = vec3 %8, %8, %6
    32    %19 = deref_array &(*%14)[2] (function_temp highp vec3)  // &mat_ctor[2]
    32x3  %20 = vec3 %10, %11, %13
    32x3  %21 = mov %16
    32x3  %22 = fmul %21, %4 (0.500000, 0.500000, 0.500000).xxx
    32x3  %23 = mov %18
    32x3  %24 = fmul %23, %4 (0.500000, 0.500000, 0.500000).yyy
    32x3  %25 = fadd %22, %24
    32x3  %26 = mov %20
    32x3  %27 = fmul %26, %4 (0.500000, 0.500000, 0.500000).zzz
    32x3  %28 = fadd %25, %27
    32    %29 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4  %30 = vec4 %28.x, %28.y, %28.z, %3 (0x3f800000)
                @store_deref (%29, %30) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";

    /// A column at an index known only at run time aliases every column:
    /// nothing is lowered.
    #[test]
    fn an_indirect_column_keeps_the_matrix() {
        const TEXT: &str = r"decl_var uniform INTERP_MODE_NONE none highp int u_i (~0, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 m
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32x2   %1 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32     %2 = deref_var &m (function_temp highp mat2)
    32     %3 = deref_array &(*%2)[0] (function_temp highp vec2)  // &m[0]
                @store_deref (%3, %1 (1.000000, 1.000000)) (wrmask=xy, access=none)
    32     %4 = deref_var &u_i (uniform highp int)
    32     %5 = @load_deref (%4) (access=none)
    32     %6 = deref_array &(*%2)[%5] (function_temp highp vec2)  // &m[%5]
    32x2   %7 = @load_deref (%6) (access=none)
    32     %8 = deref_var &gl_FragColor (shader_out mediump vec4)
    32x4   %9 = vec4 %7.x, %7.y, %7.x, %7.y
                @store_deref (%8, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
        check(Stage::Fragment, TEXT, None, &mut lower_vars_to_ssa);
    }

    /// The IDVS `if`s of pan_nir_lower_vs_outputs: each `vs_out_tmp` is stored
    /// before the `if`s and loaded inside one, so the load takes the stored
    /// value (no phi). algfold_189_half (vertex), the nir_lower_vars_to_ssa after
    /// pan_nir_lower_vs_outputs
    /// (bifrost_nir.c:986).
    #[test]
    fn the_idvs_ifs_read_the_stores_before_them() {
        check(
            Stage::Vertex,
            THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_BEFORE,
            Some(THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_AFTER),
            &mut lower_vars_to_ssa,
        );
    }

    const THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &gl_Position (shader_out highp vec4)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = mov %2.w
    32     %8 = frcp %7
    32     %9 = load_const (0x47000000 = 32768.000000)
    32    %10 = load_const (0xc7000000 = -32768.000000)
    32    %11 = fmax %8, %10 (-32768.000000)
    32    %12 = fmin %11, %9 (32768.000000)
    32x3  %13 = mov %2.xyz
    32x3  %14 = fmul %13, %12.xxx
    32x3  %15 = fmul %14, %5
    32x3  %16 = fadd %15, %6
    32    %17 = mov %16.z
    32    %18 = mov %16.y
    32    %19 = mov %16.x
    32x4  %20 = vec4 %19, %18, %17, %12
    32    %21 = mov %20.w
    32    %22 = frcp %21
    32    %23 = @load_noperspective_varyings_pan
    32    %24 = deref_var &vs_out_tmp (function_temp vec4)
                @store_deref (%24, %20) (wrmask=xyzw, access=none)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32    %30 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %31 = @load_deref (%30) (access=none)
        32    %32 = @load_idvs_output_buf_index_pan
        32    %33 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %34 = @lea_buf_pan (%33 (0x3d000000), %32)
        64    %35 = pack_64_2x32 %34
        64    %36 = load_const (0x0000000000000000)
        64    %37 = iadd %35, %36 (0x0)
                    @store_global (%31, %37) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const THE_IDVS_IFS_READ_THE_STORES_BEFORE_THEM_AFTER: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none vec4 vs_out_tmp
    block b0:   // preds:
    32     %0 = deref_var &a_pos (shader_in highp vec4)
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=16777216, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_pos
    32     %3 = deref_var &gl_Position (shader_out highp vec4)
    32     %4 = load_const (0x00000000 = 0.000000)
    32x3   %5 = @load_viewport_scale
    32x3   %6 = @load_viewport_offset
    32     %7 = mov %2.w
    32     %8 = frcp %7
    32     %9 = load_const (0x47000000 = 32768.000000)
    32    %10 = load_const (0xc7000000 = -32768.000000)
    32    %11 = fmax %8, %10 (-32768.000000)
    32    %12 = fmin %11, %9 (32768.000000)
    32x3  %13 = mov %2.xyz
    32x3  %14 = fmul %13, %12.xxx
    32x3  %15 = fmul %14, %5
    32x3  %16 = fadd %15, %6
    32    %17 = mov %16.z
    32    %18 = mov %16.y
    32    %19 = mov %16.x
    32x4  %20 = vec4 %19, %18, %17, %12
    32    %21 = mov %20.w
    32    %22 = frcp %21
    32    %23 = @load_noperspective_varyings_pan
    32    %24 = deref_var &vs_out_tmp (function_temp vec4)
    32    %25 = @load_shader_output_pan
    32    %26 = load_const (0x00000001)
    32    %27 = iand %25, %26 (0x1)
    32    %28 = load_const (0x00000000)
    1     %29 = ine %27, %28 (0x0)
                // succs: b1 b2
    if %29 {
        block b1:   // preds: b0
        32    %30 = deref_var &vs_out_tmp (function_temp vec4)
        32x4  %31 = mov %20
        32    %32 = @load_idvs_output_buf_index_pan
        32    %33 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %34 = @lea_buf_pan (%33 (0x3d000000), %32)
        64    %35 = pack_64_2x32 %34
        64    %36 = load_const (0x0000000000000000)
        64    %37 = iadd %35, %36 (0x0)
                    @store_global (%31, %37) (wrmask=xyzw, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
