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
    metadata, mode, op_vec, AluSrc, BlockId, Builder, Cursor, DerefType, InstrId, Kind, NirIndex, NirIntrinsic, NirOp,
    Parent, PassError, Shader, Type, VarId,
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
    /* Nothing to do... (:811-813) */
    if !(0..sh.num_vars()).any(|v| sh.var(VarId(v)).mode == mode::FUNCTION_TEMP) {
        return Ok(sh.progress(false, metadata::NONE));
    }
    /* Checked first, so that a refusal leaves the shader as it was. The
     * check meets the nodes register_variable_uses meets, and its own go
     * back before that pass builds the ones it lowers in tables of that
     * size (tables that doubled their way there left each smaller one
     * behind); its counts of defs and sources are the shader's room. */
    let mark = sh.arena.used();
    let (met, (defs, srcs)) = {
        let mut st = State::new(sh)?;
        st.add_to_direct_deref_nodes = false;
        let made = check_variable_uses(sh, &mut st)?;
        (st.nodes.len(), made)
    };
    // SAFETY: the check reads the shader alone; what it allocated is its
    // state's, which is gone.
    unsafe { sh.arena.reset_to(mark) };
    sh.reserve_values(defs, srcs)?;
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
    rename_variables(sh, &mut st, &mut pb)?;
    pb.finish(sh)?;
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
/// their count sizes that pass's tables. Gives the defs and the sources
/// the renaming makes at most, but for its phis and undefs.
fn check_variable_uses<'a>(sh: &Shader<'_, 'a>, st: &mut State<'a>) -> R<(usize, usize)> {
    let (mut defs, mut srcs) = (0, 0);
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
            /* what rename_block makes of it: a load's mov and its lane, a
             * store's mov or vector */
            let lane = deref_vec_component(sh, d).is_some();
            if op == NirIntrinsic::LoadDeref {
                defs += 1 + usize::from(lane);
                srcs += 1 + usize::from(lane);
            } else {
                defs += 1;
                srcs += if lane || wrmask != (1u32 << num_components) - 1 { 4 } else { 1 };
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok((defs, srcs))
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
fn rename_variables<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, pb: &mut PhiBuilder<'a>) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        rename_block(sh, block, st, pb)?;
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

fn rename_block<'a>(sh: &mut Shader<'_, 'a>, block: BlockId, st: &mut State<'a>, pb: &mut PhiBuilder<'a>) -> R<()> {
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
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
        }
        i = next;
    }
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
