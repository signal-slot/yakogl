// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_find_array_copies.c
// Upstream-Copyright: Copyright (C) 2009, 2014, 2016, 2018 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_find_array_copies`: a run of stores that copies an array (or a
//! matrix) element by element from another variable, in order, becomes
//! one `copy_deref` of the whole array after the last store.
//!
//! The match state is Mesa's (`struct match_node`, :30-58): a tree per
//! variable with a child per element and one for a wildcard, built from
//! the reads and the writes of each block (`opt_find_array_copies_block`,
//! :483-623). An ES 2 shader has no casts.
//!
//! A structure's node has a child per field (:74-76). Mesa sizes it by
//! `glsl_get_length`; here it has a slot per field the shader knows
//! (`StructEntry`): a structure's children are only ever found by their
//! index (:130-132, :216-221), never walked in order, so the slots no
//! deref reaches change nothing.

use super::super::MaliError;
use super::deref::{self, Path};
use super::{
    metadata, mode, BlockId, Builder, Cursor, DerefType, InstrId, Kind, NirIndex, NirIntrinsic, PassError, Shader,
    Type, VarId,
};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_opt_find_array_copies";

type R<T> = Result<T, PassError>;

fn oos(_: crate::shaderc::online::arena::ArenaError) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// No node.
const NONE: u32 = u32::MAX;

/// `struct match_node` (:30-58); `children` is the first of
/// `num_children` slots of [`State::children`].
#[derive(Clone, Copy)]
struct Node {
    next_array_idx: u32,
    src_wildcard_idx: i32,
    first_src_path: Path,
    first_src_read: u32,
    last_overwritten: u32,
    last_successful_write: u32,
    num_children: u32,
    children: u32,
}

/// `struct match_state` (:60-71) without casts (an ES 2 shader has none).
struct State<'a> {
    var_nodes: AVec<'a, (VarId, u32)>,
    nodes: AVec<'a, Node>,
    children: AVec<'a, u32>,
    cur_instr: u32,
    /// `instr->index` of each intrinsic indexed so far (:493-494).
    index: AVec<'a, (InstrId, u32)>,
}

impl<'a> State<'a> {
    /// `create_match_node` (:73-93).
    fn create(&mut self, sh: &Shader<'_, 'a>, ty: Type) -> R<u32> {
        let num_children = match ty.base {
            _ if deref::is_array_or_matrix(ty) => deref::length(ty) + 1,
            super::BaseType::Struct(s) => sh.struct_num_known_fields(s),
            _ => 0,
        };
        let children = self.children.len() as u32;
        for _ in 0..num_children {
            self.children.push(sh.arena, NONE).map_err(oos)?;
        }
        let empty = Path { n: 0, p: [InstrId::NONE; deref::MAX_PATH] };
        self.nodes
            .push(
                sh.arena,
                Node {
                    next_array_idx: 0,
                    src_wildcard_idx: -1,
                    first_src_path: empty,
                    first_src_read: u32::MAX,
                    last_overwritten: 0,
                    last_successful_write: 0,
                    num_children,
                    children,
                },
            )
            .map_err(oos)?;
        Ok(self.nodes.len() as u32 - 1)
    }

    fn child(&self, node: u32, idx: u32) -> u32 {
        self.children[(self.nodes[node as usize].children + idx) as usize]
    }

    /// The child `idx` of `parent`, made with type `ty` when missing.
    fn child_or_create(&mut self, sh: &Shader<'_, 'a>, parent: u32, idx: u32, ty: Type) -> R<u32> {
        let c = self.child(parent, idx);
        if c != NONE {
            return Ok(c);
        }
        let n = self.create(sh, ty)?;
        let slot = (self.nodes[parent as usize].children + idx) as usize;
        self.children[slot] = n;
        Ok(n)
    }

    /// `node_for_deref` (:95-151).
    fn node_for_deref(&mut self, sh: &Shader<'_, 'a>, d: InstrId, parent: u32) -> R<u32> {
        let dr = deref::deref(sh, d);
        let idx = match dr.deref_type {
            DerefType::Var => {
                if let Some(&(_, n)) = self.var_nodes.as_slice().iter().find(|(v, _)| *v == dr.var) {
                    return Ok(n);
                }
                let n = self.create(sh, dr.ty)?;
                self.var_nodes.push(sh.arena, (dr.var, n)).map_err(oos)?;
                return Ok(n);
            }
            DerefType::ArrayWildcard => self.nodes[parent as usize].num_children - 1,
            DerefType::Array => match deref::const_index(sh, d) {
                Some(k) => {
                    if k >= (self.nodes[parent as usize].num_children - 1) as u64 {
                        return Err(PassError::Refused { pass: PASS, shape: "an index out of bounds" });
                    }
                    k as u32
                }
                None => self.nodes[parent as usize].num_children - 1,
            },
            DerefType::Struct(index) => index,
            _ => return Err(PassError::Refused { pass: PASS, shape: "a deref other than of a variable or element" }),
        };
        self.child_or_create(sh, parent, idx, dr.ty)
    }

    /// `node_for_path` (:170-178).
    fn node_for_path(&mut self, sh: &Shader<'_, 'a>, path: &Path) -> R<u32> {
        let mut node = NONE;
        for k in 0..path.n {
            node = self.node_for_deref(sh, path.p[k], node)?;
        }
        Ok(node)
    }

    /// `node_for_path_with_wildcard` (:180-193): the step `wildcard_idx`
    /// taken as a wildcard (`node_for_wildcard`, :153-168).
    fn node_for_path_with_wildcard(&mut self, sh: &Shader<'_, 'a>, path: &Path, wildcard_idx: i32) -> R<u32> {
        let mut node = NONE;
        for k in 0..path.n {
            node = if k as i32 == wildcard_idx {
                let ty = deref::deref(sh, path.p[k - 1]).ty;
                let elem = deref::deref(sh, path.p[k]).ty;
                self.child_or_create(sh, node, deref::length(ty), elem)?
            } else {
                self.node_for_deref(sh, path.p[k], node)?
            };
        }
        Ok(node)
    }

    /// `_foreach_aliasing` (:210-256) with `clobber`, from step `k`.
    fn clobber_aliasing(&mut self, sh: &Shader, path: &Path, k: usize, node: u32) {
        if k == path.n {
            self.nodes[node as usize].last_overwritten = self.cur_instr;
            return;
        }
        let d = path.p[k];
        let n = self.nodes[node as usize];
        if let DerefType::Struct(index) = deref::deref(sh, d).deref_type {
            let c = self.child(node, index);
            if c != NONE {
                self.clobber_aliasing(sh, path, k + 1, c);
            }
            return;
        }
        let index = match deref::deref(sh, d).deref_type {
            DerefType::Array => deref::const_index(sh, d),
            _ => None,
        };
        match index {
            None => {
                /* may touch any index */
                for i in 0..n.num_children {
                    let c = self.child(node, i);
                    if c != NONE {
                        self.clobber_aliasing(sh, path, k + 1, c);
                    }
                }
            }
            Some(index) => {
                let w = self.child(node, n.num_children - 1);
                if w != NONE {
                    self.clobber_aliasing(sh, path, k + 1, w);
                }
                if index < (n.num_children - 1) as u64 {
                    let c = self.child(node, index as u32);
                    if c != NONE {
                        self.clobber_aliasing(sh, path, k + 1, c);
                    }
                }
            }
        }
    }

    /// `foreach_aliasing_node` (:260-293) with `clobber`, a variable's path.
    fn clobber_path(&mut self, sh: &Shader, path: &Path) {
        let var = deref::deref(sh, path.p[0]).var;
        if let Some(&(_, n)) = self.var_nodes.as_slice().iter().find(|(v, _)| *v == var) {
            self.clobber_aliasing(sh, path, 1, n);
        }
    }

    fn index_of(&self, i: InstrId) -> u32 {
        self.index.as_slice().iter().rev().find(|(x, _)| *x == i).map_or(0, |&(_, k)| k)
    }
}

/// `try_match_deref` (:319-399).
fn try_match_deref(sh: &Shader, base: &Path, path_array_idx: &mut i32, d: &Path, arr_idx: u32, dst: InstrId) -> bool {
    if base.n != d.n {
        return false;
    }
    for i in 0..base.n {
        let (b, x) = (base.p[i], d.p[i]);
        let (bt, xt) = (deref::deref(sh, b).deref_type, deref::deref(sh, x).deref_type);
        if bt != xt {
            return false;
        }
        match bt {
            DerefType::Var => {
                if deref::deref(sh, b).var != deref::deref(sh, x).var {
                    return false;
                }
            }
            DerefType::Array => {
                let cb = deref::const_index(sh, b);
                let cd = deref::const_index(sh, x);
                if (*path_array_idx < 0 || *path_array_idx == i as i32)
                    && cb == Some(0)
                    && cd == Some(arr_idx as u64)
                    && deref::length(deref::deref(sh, deref::parent(sh, b)).ty)
                        == deref::length(deref::deref(sh, deref::parent(sh, dst)).ty)
                {
                    *path_array_idx = i as i32;
                    continue;
                }
                if *path_array_idx == i as i32 {
                    return false;
                }
                if deref::index(sh, b) == deref::index(sh, x) || (cb.is_some() && cb == cd) {
                    continue;
                }
                return false;
            }
            DerefType::ArrayWildcard => {}
            /* the member indices are equal: the deref types compared
             * equal above (:379-382) */
            DerefType::Struct(_) => {}
            _ => return false,
        }
    }
    *path_array_idx > 0
}

/// `handle_read` (:401-421).
fn handle_read<'a>(sh: &Shader<'_, 'a>, st: &mut State<'a>, src: InstrId) -> R<()> {
    if deref::has_indirect(sh, src)
        || deref::is_known_out_of_bounds(sh, src)
        || (deref::deref(sh, src).deref_type == DerefType::Array
            && deref::is_vector(deref::deref(sh, deref::parent(sh, src)).ty))
    {
        return Ok(());
    }
    let p = deref::path(sh, PASS, src)?;
    st.node_for_path(sh, &p)?;
    Ok(())
}

/// `build_wildcard_deref` (:295-311): the path with step `wildcard_idx`
/// a wildcard, built after the cursor.
fn build_wildcard_deref(b: &mut Builder, path: &Path, wildcard_idx: usize) -> R<InstrId> {
    let mut tail = deref::build_array_wildcard(b, path.p[wildcard_idx - 1])?;
    for k in wildcard_idx + 1..path.n {
        tail = deref::build_follower(b, tail, path.p[k])?;
    }
    Ok(tail)
}

/// `handle_write` (:423-511): true when it built an array copy after
/// `write` (the store or copy being handled).
fn handle_write<'a>(
    sh: &mut Shader<'_, 'a>,
    write: InstrId,
    st: &mut State<'a>,
    dst: InstrId,
    src: Option<InstrId>,
    write_index: u32,
    read_index: u32,
) -> R<bool> {
    let dst_path = deref::path(sh, PASS, dst)?;
    for idx in 0..dst_path.n {
        let instr = dst_path.p[idx];
        if deref::deref(sh, instr).deref_type != DerefType::Array {
            continue;
        }
        let dst_node = st.node_for_path_with_wildcard(sh, &dst_path, idx as i32)? as usize;
        let matched = 'm: {
            let Some(src) = src else { break 'm false };
            /* the dst has no indirect when there is a src (:590-600) */
            if deref::const_index(sh, instr) != Some(st.nodes[dst_node].next_array_idx as u64) {
                break 'm false;
            }
            if st.nodes[dst_node].next_array_idx == 0 {
                st.nodes[dst_node].first_src_path = deref::path(sh, PASS, src)?;
            } else {
                let src_path = deref::path(sh, PASS, src)?;
                let base = st.nodes[dst_node].first_src_path;
                let mut wi = st.nodes[dst_node].src_wildcard_idx;
                let next = st.nodes[dst_node].next_array_idx;
                let ok = try_match_deref(sh, &base, &mut wi, &src_path, next, instr);
                st.nodes[dst_node].src_wildcard_idx = wi;
                if !ok {
                    break 'm false;
                }
            }
            let n = &mut st.nodes[dst_node];
            if n.last_successful_write < n.last_overwritten {
                break 'm false;
            }
            n.last_successful_write = write_index;
            n.next_array_idx += 1;
            n.first_src_read = n.first_src_read.min(read_index);
            let parent_len = deref::length(deref::deref(sh, dst_path.p[idx - 1]).ty);
            if n.next_array_idx > 1 && n.next_array_idx == parent_len {
                let first = n.first_src_path;
                let wi = n.src_wildcard_idx;
                let first_read = n.first_src_read;
                let src_node = st.node_for_path_with_wildcard(sh, &first, wi)?;
                if st.nodes[src_node as usize].last_overwritten <= first_read {
                    /* the arguments of nir_copy_deref are evaluated right
                     * to left in the reference build: the source first */
                    let mut b = Builder::at(sh, Cursor::AfterInstr(write));
                    let src_w = build_wildcard_deref(&mut b, &first, wi as usize)?;
                    let dst_w = build_wildcard_deref(&mut b, &dst_path, idx)?;
                    deref::build_copy(&mut b, dst_w, src_w)?;
                    st.clobber_path(sh, &dst_path);
                    return Ok(true);
                }
                /* not the copy: Mesa resets this node (the `else` after
                 * the copy is not taken, :488-500) */
                break 'm false;
            }
            true
        };
        if !matched {
            /* reset (:502-506) */
            let n = &mut st.nodes[dst_node];
            n.next_array_idx = 0;
            n.src_wildcard_idx = -1;
            n.last_successful_write = 0;
            n.first_src_read = u32::MAX;
        }
    }
    st.clobber_path(sh, &dst_path);
    Ok(false)
}

/// `opt_find_array_copies_block` (:513-623).
fn block<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, b: BlockId) -> R<bool> {
    let mut progress = false;
    let mut next_index = 0u32;
    st.var_nodes = AVec::new();
    /* nir_foreach_instr: an instruction inserted after the current one
     * (the copy) is visited too */
    let mut i = sh.block_first_instr(b);
    while !i.is_none() {
        progress |= instr(sh, st, i, &mut next_index)?;
        i = sh.instr_next(i);
    }
    Ok(progress)
}

/// One instruction of `opt_find_array_copies_block`.
fn instr<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, i: InstrId, next_index: &mut u32) -> R<bool> {
    {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
        let index = *next_index;
        *next_index += 1;
        st.index.push(sh.arena, (i, index)).map_err(oos)?;
        st.cur_instr = index;
        if op == NirIntrinsic::LoadDeref {
            let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
            handle_read(sh, st, src)?;
            return Ok(false);
        }
        if op != NirIntrinsic::CopyDeref && op != NirIntrinsic::StoreDeref {
            return Ok(false);
        }
        let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
        /* the destination must be local; an ES 2 deref has one mode */
        if !deref::mode_may_be(sh, dst, mode::FUNCTION_TEMP) {
            return Ok(false);
        }
        if deref::is_known_out_of_bounds(sh, dst) {
            return Ok(false);
        }
        let mut load_index = 0;
        let mut src_deref = if op == NirIntrinsic::CopyDeref {
            load_index = index;
            Some(deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 1)))?)
        } else {
            let value = sh.src_def(sh.instr_src(i, 1));
            let load = sh.def_instr(value);
            let s = match sh.instr(load).kind {
                Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
                    load_index = st.index_of(load);
                    Some(deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(load, 0)))?)
                }
                _ => None,
            };
            let wrmask = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
            if wrmask != (1u32 << deref::deref(sh, dst).ty.components()) - 1 {
                None
            } else {
                s
            }
        };
        /* local or read-only (:574-581) */
        if let Some(s) = src_deref {
            let ro = super::opt_dead_write_vars::READ_ONLY_MODES;
            if !deref::mode_must_be(sh, s, mode::FUNCTION_TEMP | ro) {
                src_deref = None;
            }
        }
        if let Some(s) = src_deref {
            let st_ty = deref::deref(sh, s).ty;
            if deref::has_indirect(sh, s)
                || deref::is_known_out_of_bounds(sh, s)
                || deref::has_indirect(sh, dst)
                || !deref::is_vector_or_scalar(st_ty)
                || st_ty != deref::deref(sh, dst).ty
            {
                src_deref = None;
            }
        }
        handle_write(sh, i, st, dst, src_deref, index, load_index)
    }
}

/// `nir_opt_find_array_copies` (:625-684) on `main`.
pub fn opt_find_array_copies(sh: &mut Shader) -> R<bool> {
    let mut st =
        State { var_nodes: AVec::new(), nodes: AVec::new(), children: AVec::new(), cur_instr: 0, index: AVec::new() };
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        progress |= block(sh, &mut st, b)?;
        b = sh.block_cf_tree_next(b);
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    use super::super::parse::{check, run};
    use super::super::Stage;
    use super::opt_find_array_copies;

    /// `res = flattening_tmp` of a `mat2` column by column, as
    /// glsl_to_nir copies a matrix (deqp_misc_constmat_mat2_highp,
    /// fragment, cut to the copy): a `copy_deref` of the whole matrix after
    /// the second store, the source's wildcard deref first.
    #[test]
    fn a_copy_column_by_column_becomes_a_copy_deref() {
        const TEXT: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    block b0:   // preds:
    32     %0 = deref_var &res (function_temp highp mat2)
    32     %1 = deref_var &flattening_tmp (function_temp mat2)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = deref_array &(*%1)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = deref_array &(*%0)[0] (function_temp highp vec2)  // &res[0]
    32x2   %6 = @load_deref (%3) (access=none)
                @store_deref (%5, %6) (wrmask=xy, access=none)
    32     %7 = load_const (0x00000001 = 0.000000)
    32     %8 = deref_array &(*%1)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %9 = load_const (0x00000001 = 0.000000)
    32    %10 = deref_array &(*%0)[1] (function_temp highp vec2)  // &res[1]
    32x2  %11 = @load_deref (%8) (access=none)
                @store_deref (%10, %11) (wrmask=xy, access=none)
                // succs: b1
    block b1:
}
";
        const AFTER: &str = r"
impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 res
    decl_var  INTERP_MODE_NONE none mat2 flattening_tmp
    block b0:   // preds:
    32     %0 = deref_var &res (function_temp highp mat2)
    32     %1 = deref_var &flattening_tmp (function_temp mat2)
    32     %2 = load_const (0x00000000 = 0.000000)
    32     %3 = deref_array &(*%1)[0] (function_temp vec2)  // &flattening_tmp[0]
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = deref_array &(*%0)[0] (function_temp highp vec2)  // &res[0]
    32x2   %6 = @load_deref (%3) (access=none)
                @store_deref (%5, %6) (wrmask=xy, access=none)
    32     %7 = load_const (0x00000001 = 0.000000)
    32     %8 = deref_array &(*%1)[1] (function_temp vec2)  // &flattening_tmp[1]
    32     %9 = load_const (0x00000001 = 0.000000)
    32    %10 = deref_array &(*%0)[1] (function_temp highp vec2)  // &res[1]
    32x2  %11 = @load_deref (%8) (access=none)
                @store_deref (%10, %11) (wrmask=xy, access=none)
    32    %12 = deref_array &(*%1)[*] (function_temp vec2)  // &flattening_tmp[*]
    32    %13 = deref_array &(*%0)[*] (function_temp highp vec2)  // &res[*]
                @copy_deref (%13, %12) (dst_access=0, src_access=0)
                // succs: b1
    block b1:
}
";
        check(Stage::Fragment, TEXT, Some(AFTER), &mut opt_find_array_copies);
    }

    /// `t.v = s.v` of a member array element by element: the path runs
    /// through the member (node_for_deref, :130-132; try_match_deref,
    /// :379-382), and the copy is of the two members' wildcards. The
    /// case is made up on the matrix case above.
    #[test]
    fn a_member_array_copied_element_by_element_becomes_a_copy_deref() {
        const TEXT: &str = r"impl main {
    decl_var  INTERP_MODE_NONE none T t
    decl_var  INTERP_MODE_NONE none T s
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp T)
    32     %1 = deref_var &s (function_temp T)
    32     %2 = deref_struct &%1->v (function_temp float[2])  // &s.v
    32     %3 = deref_struct &%0->v (function_temp float[2])  // &t.v
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = deref_array &(*%2)[0] (function_temp float)  // &s.v[0]
    32     %6 = deref_array &(*%3)[0] (function_temp float)  // &t.v[0]
    32     %7 = @load_deref (%5) (access=none)
                @store_deref (%6, %7) (wrmask=x, access=none)
    32     %8 = load_const (0x00000001 = 0.000000)
    32     %9 = deref_array &(*%2)[1] (function_temp float)  // &s.v[1]
    32    %10 = deref_array &(*%3)[1] (function_temp float)  // &t.v[1]
    32    %11 = @load_deref (%9) (access=none)
                @store_deref (%10, %11) (wrmask=x, access=none)
                // succs: b1
    block b1:
}
";
        const AFTER: &str = r"
impl main {
    decl_var  INTERP_MODE_NONE none T t
    decl_var  INTERP_MODE_NONE none T s
    block b0:   // preds:
    32     %0 = deref_var &t (function_temp T)
    32     %1 = deref_var &s (function_temp T)
    32     %2 = deref_struct &%1->v (function_temp float[2])  // &s.v
    32     %3 = deref_struct &%0->v (function_temp float[2])  // &t.v
    32     %4 = load_const (0x00000000 = 0.000000)
    32     %5 = deref_array &(*%2)[0] (function_temp float)  // &s.v[0]
    32     %6 = deref_array &(*%3)[0] (function_temp float)  // &t.v[0]
    32     %7 = @load_deref (%5) (access=none)
                @store_deref (%6, %7) (wrmask=x, access=none)
    32     %8 = load_const (0x00000001 = 0.000000)
    32     %9 = deref_array &(*%2)[1] (function_temp float)  // &s.v[1]
    32    %10 = deref_array &(*%3)[1] (function_temp float)  // &t.v[1]
    32    %11 = @load_deref (%9) (access=none)
                @store_deref (%10, %11) (wrmask=x, access=none)
    32    %12 = deref_array &(*%2)[*] (function_temp float)  // &s.v[*]
    32    %13 = deref_array &(*%3)[*] (function_temp float)  // &t.v[*]
                @copy_deref (%13, %12) (dst_access=0, src_access=0)
                // succs: b1
    block b1:
}
";
        check(Stage::Fragment, TEXT, Some(AFTER), &mut opt_find_array_copies);
    }

    /// The columns stored from values that are not loads, at indices that
    /// are `mov`s of constants (the link's first round, before
    /// nir_opt_copy_prop): no copy, no progress (algfold_189_half,
    /// fragment, where Mesa printed nothing after the first
    /// nir_opt_find_array_copies).
    #[test]
    fn stores_of_values_are_no_copy() {
        const TEXT: &str = r"decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
decl_function main () (entrypoint)

impl main {
    decl_var  INTERP_MODE_NONE none highp mat2 t0
    block b0:  // preds:
    32    %0 = load_const (0x00000000 = 0.000000)
    32    %1 = load_const (0x00000001 = 0.000000)
    32x2  %2 = load_const (0x3f800000, 0x3f800000) = (1.000000, 1.000000)
    32    %3 = mov %0 (0x0)
    32    %4 = deref_var &t0 (function_temp highp mat2)
    32    %5 = deref_array &(*%4)[%3] (function_temp highp vec2)  // &t0[%3]
               @store_deref (%5, %2) (wrmask=xy, access=none)
    32    %6 = mov %1 (0x1)
    32    %7 = deref_array &(*%4)[%6] (function_temp highp vec2)  // &t0[%6]
               @store_deref (%7, %2) (wrmask=xy, access=none)
               // succs: b1
    block b1:
}
";
        assert_eq!(run(Stage::Fragment, TEXT, &mut opt_find_array_copies), Ok(false));
    }
}
