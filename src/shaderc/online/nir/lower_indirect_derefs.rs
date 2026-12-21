// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2016 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_indirect_derefs_to_if_else_trees.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c (nir_if_phi)
// Upstream-Copyright: Copyright (C) 2016 Intel Corporation
//    (nir_lower_indirect_derefs_to_if_else_trees.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.c)
// Upstream-Copyright: Copyright (C) 2021 Google (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_indirect_derefs_to_if_else_trees`: a load or store through a
//! deref with an index known only at run time becomes a binary search on
//! the index (an `if` per halving, `ilt` against the middle), with one
//! load or store of a constant element at each leaf and the loaded values
//! joined by phis.
//!
//! Panfrost calls it for the inputs and outputs with no length limit
//! (pan_shader.c:568-569) and for the locals of up to 8 elements
//! (bifrost_nir.c:981-982). No variable of an ES 2 shader is `compact`
//! nor a cooperative matrix, and no `interp_deref_at_*` reaches the
//! pass, so only `load_deref` and `store_deref` are lowered.

use super::super::MaliError;
use super::deref::{self, Path};
use super::{metadata, AluSrc, Builder, CfId, Cursor, DefId, DerefType, InstrId, Kind, NirIntrinsic, NirOp, PassError};
use super::{NirIndex, Shader};

const PASS: &str = "nir_lower_indirect_derefs_to_if_else_trees";

type R<T> = Result<T, PassError>;

/// `nir_ilt_imm`: the constant first (an argument of `nir_ilt`).
fn ilt_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let k = b.imm(bits, y)?;
    b.alu(NirOp::Ilt, &[AluSrc::from(x), AluSrc::from(k)])
}

/// `nir_if_phi` (nir_builder.c:579-597) after the `if` `nif`.
fn if_phi(b: &mut Builder, nif: CfId, then_def: DefId, else_def: DefId) -> Result<DefId, MaliError> {
    let ib = b.sh.if_blocks(nif);
    let (comps, bits) = (b.sh.def(then_def).comps, b.sh.def(then_def).bits);
    let phi = b.sh.phi_create(comps, bits)?;
    b.sh.phi_add_src(phi, ib.last_then, then_def)?;
    b.sh.phi_add_src(phi, ib.last_else, else_def)?;
    b.insert(phi)?;
    Ok(b.sh.instr(phi).def)
}

/// The access being lowered: a load (its components and bit size) or a
/// store (its value and write mask).
#[derive(Clone, Copy)]
enum Access {
    Load { comps: u8, bits: u8 },
    Store { value: DefId, write_mask: u32 },
}

/// `emit_indirect_load_store_deref` (:31-62): the elements `start..end`
/// of the step `k` of `path`, from `parent`.
fn emit_indirect_load_store_deref(
    b: &mut Builder,
    access: Access,
    parent: InstrId,
    path: &Path,
    k: usize,
    start: u32,
    end: u32,
) -> R<Option<DefId>> {
    if start == end - 1 {
        let d = deref::build_array_imm(b, parent, start as u64)?;
        return emit_load_store_deref(b, access, d, path, k + 1);
    }
    let mid = start + (end - start) / 2;
    let index = deref::index(b.sh, path.p[k]);
    let cond = ilt_imm(b, index, mid as u64)?;
    let nif = b.push_if(cond)?;
    let then_dest = emit_indirect_load_store_deref(b, access, parent, path, k, start, mid)?;
    b.push_else(nif);
    let else_dest = emit_indirect_load_store_deref(b, access, parent, path, k, mid, end)?;
    b.pop_if(nif);
    match (access, then_dest, else_dest) {
        (Access::Load { .. }, Some(t), Some(e)) => Ok(Some(if_phi(b, nif, t, e)?)),
        _ => Ok(None),
    }
}

/// `emit_load_store_deref` (:64-110): `parent` followed along `path` from
/// step `k`; at the first index known only at run time, the search.
fn emit_load_store_deref(
    b: &mut Builder,
    access: Access,
    mut parent: InstrId,
    path: &Path,
    k: usize,
) -> R<Option<DefId>> {
    for j in k..path.n {
        let d = path.p[j];
        if deref::deref(b.sh, d).deref_type == DerefType::Array && deref::const_index(b.sh, d).is_none() {
            let length = deref::length(deref::deref(b.sh, parent).ty);
            return emit_indirect_load_store_deref(b, access, parent, path, j, 0, length);
        }
        parent = deref::build_follower(b, parent, d)?;
    }
    /* We reached the end of the deref chain.  Emit the instruction */
    match access {
        Access::Load { comps, bits } => {
            /* a new load_deref: its indices are not copied (access 0) */
            let pd = b.sh.instr(parent).def;
            Ok(Some(b.intrinsic(NirIntrinsic::LoadDeref, comps, bits, &[pd], &[])?))
        }
        Access::Store { value, write_mask } => {
            deref::build_store(b, parent, value, write_mask)?;
            Ok(None)
        }
    }
}

/// The body of `lower_indirect_derefs_block` (:112-205) for `intrin`.
fn lower_access(sh: &mut Shader, intrin: InstrId, op: NirIntrinsic, modes: u32, max_lower_array_len: u32) -> R<bool> {
    let d = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))?;
    /* Walk the deref chain back to the base and look for indirects */
    let mut indirect_array_len: u32 = 1;
    let mut has_indirect = false;
    let mut base = d;
    loop {
        let dr = deref::deref(sh, base);
        match dr.deref_type {
            DerefType::Var => break,
            DerefType::Cast | DerefType::PtrAsArray => {
                return Err(PassError::Refused { pass: PASS, shape: "a cast or ptr_as_array deref" })
            }
            _ => {}
        }
        let parent = deref::parent(sh, base);
        if dr.deref_type == DerefType::Array && deref::const_index(sh, base).is_none() {
            indirect_array_len = indirect_array_len.wrapping_mul(deref::length(deref::deref(sh, parent).ty));
            has_indirect = true;
        }
        base = parent;
    }
    if !has_indirect || indirect_array_len > max_lower_array_len {
        return Ok(false);
    }
    let var = deref::deref(sh, base).var;
    if modes & sh.var(var).mode == 0 {
        return Ok(false);
    }
    let access = match op {
        NirIntrinsic::StoreDeref => Access::Store {
            value: sh.src_def(sh.instr_src(intrin, 1)),
            write_mask: sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32,
        },
        _ => {
            let def = sh.instr(intrin).def;
            Access::Load { comps: sh.def(def).comps, bits: sh.def(def).bits }
        }
    };
    let path = deref::path(sh, PASS, d)?;
    /* b->cursor = nir_instr_remove(&intrin->instr) (nir.h:4806-4818) */
    let prev = sh.instr_prev(intrin);
    let at = if prev.is_none() { Cursor::BeforeBlock(sh.instr(intrin).block) } else { Cursor::AfterInstr(prev) };
    sh.instr_remove(intrin);
    let mut b = Builder::at(sh, at);
    let result = emit_load_store_deref(&mut b, access, path.p[0], &path, 1)?;
    if let (Access::Load { .. }, Some(r)) = (access, result) {
        let def = sh.instr(intrin).def;
        sh.def_rewrite_uses(def, r);
    }
    Ok(true)
}

/// `nir_lower_indirect_derefs_to_if_else_trees` (:225-240) on `main`,
/// with `lower_indirects_impl` (:207-223) walking the blocks as
/// `nir_foreach_block_safe` does: the next block is taken before a block
/// is lowered, so the blocks the lowering makes are not walked again.
pub fn lower_indirect_derefs_to_if_else_trees(sh: &mut Shader, modes: u32, max_lower_array_len: u32) -> R<bool> {
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let next_block = sh.block_cf_tree_next(block);
        /* lower_indirect_derefs_block: nir_foreach_instr_safe */
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } =
                sh.instr(i).kind
            {
                progress |= lower_access(sh, i, op, modes, max_lower_array_len)?;
            }
            i = next;
        }
        block = next_block;
    }
    Ok(sh.progress(progress, metadata::NONE))
}
