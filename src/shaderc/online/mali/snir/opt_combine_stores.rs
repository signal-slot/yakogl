// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_combine_stores.c
// Upstream-Copyright: Copyright (C) 2019 Intel Corporation (nir_opt_combine_stores.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_combine_stores`: per block, the stores of parts of one vector
//! (its components through a write mask, or a constant array deref of it)
//! are combined into the last store of the sequence; the parts a later
//! store overwrites are dropped. A pending combination is made when
//! something reads or copies memory that may alias it, and at the end of
//! the block.
//!
//! An ES 2 shader has no calls, barriers, vertex emits, ray tracing,
//! block loads, `memcpy_deref` or deref atomics, so of the intrinsics
//! Mesa's walk names (:310-394) only `store_deref`, `load_deref` and
//! `copy_deref` occur. `bi_optimize_loop` calls the pass with
//! `nir_var_all` (bifrost_nir.c:226).

use super::super::MaliError;
use super::deref::{self, cmp};
use super::nir_builder::vec_scalars;
use super::{metadata, Builder, Cursor, DefId, InstrId, Kind, NirIndex, NirIntrinsic, PassError, Shader};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_opt_combine_stores";

type R<T> = Result<T, PassError>;

/// `nir_var_all`.
pub const ALL_MODES: u32 = !0;

/// `ACCESS_VOLATILE` (shader_enums.h:1103).
const ACCESS_VOLATILE: i32 = 1 << 2;

/// `struct combined_store` (:52-65).
#[derive(Clone, Copy)]
struct Combo {
    write_mask: u32,
    dst: InstrId,
    /* Latest store added.  It is reused when combining. */
    latest: InstrId,
    /* Original store for each component.  The number of times a store
     * appear in this array is kept in the store's pass_flags. */
    stores: [InstrId; 16],
}

/// `struct combine_stores_state` (:67-80): `pending` in list order (the
/// newest first, `list_add`).
struct State<'a> {
    modes: u32,
    pending: AVec<'a, Combo>,
    progress: bool,
}

fn oos<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// `combine_stores` (:106-169).
fn combine_stores(sh: &mut Shader, st: &mut State, combo: &Combo) -> R<()> {
    let latest = combo.latest;
    let latest_mask = sh.index(latest, NirIndex::WriteMask).unwrap_or(0) as u32;
    /* If the combined writemask is the same as the latest store, we know
     * there is only one store in the combination, so nothing to combine. */
    if combo.write_mask & latest_mask == combo.write_mask {
        return Ok(());
    }
    /* Build a new vec, to be used as source for the combined store.  As it
     * gets build, remove previous stores that are not needed anymore. */
    let ncomp = deref::vector_elements(deref::deref(sh, combo.dst).ty) as usize;
    let bit_size = sh.def(sh.src_def(sh.instr_src(latest, 1))).bits;
    let mut comps = [(DefId::NONE, 0u8); 16];
    let mut b = Builder::at(sh, Cursor::BeforeInstr(latest));
    for (i, comp) in comps.iter_mut().enumerate().take(ncomp) {
        let store = combo.stores[i];
        if combo.write_mask & (1 << i) != 0 {
            /* If store->num_components == 1 then we are in the deref-of-vec
             * case and store->src[1] is a scalar. */
            let Kind::Intrinsic { num_components: n, .. } = b.sh.instr(store).kind else {
                return Err(PassError::Refused { pass: PASS, shape: "a combined store that is not a store" });
            };
            *comp = (b.sh.src_def(b.sh.instr_src(store, 1)), if n == 1 { 0 } else { i as u8 });
            let flags = b.sh.instr(store).pass_flags - 1;
            b.sh.instr_mut(store).pass_flags = flags;
            if flags == 0 && store != latest {
                b.sh.instr_remove(store);
            }
        } else {
            *comp = (b.undef(1, bit_size)?, 0);
        }
    }
    let vec = vec_scalars(&mut b, &comps[..ncomp])?;
    /* Fix the latest store with the combined information.  An array deref
     * of a vector (one component) is rewritten to a deref of the whole
     * vector. */
    let Kind::Intrinsic { num_components: n, .. } = sh.instr(latest).kind else { return Ok(()) };
    if n == 1 {
        let s0 = sh.instr_src(latest, 0);
        let dd = sh.instr(combo.dst).def;
        sh.src_rewrite(s0, dd);
    }
    if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(latest).kind {
        *num_components = ncomp as u8;
    }
    sh.set_index(latest, NirIndex::WriteMask, combo.write_mask as i32);
    let s1 = sh.instr_src(latest, 1);
    sh.src_rewrite(s1, vec);
    st.progress = true;
    Ok(())
}

/// `free_combined_store` of the pending entry `k` (:97-104).
fn free_combined_store(st: &mut State, k: usize) {
    let p = st.pending.as_mut_slice();
    p.copy_within(k + 1.., k);
    st.pending.pop();
}

/// `combine_stores_with_deref` (:171-184).
fn combine_stores_with_deref(sh: &mut Shader, st: &mut State, d: InstrId) -> R<()> {
    if !deref::mode_may_be(sh, d, st.modes) {
        return Ok(());
    }
    let mut k = 0;
    while k < st.pending.len() {
        let combo = st.pending.as_slice()[k];
        if deref::compare(sh, PASS, combo.dst, d)? & cmp::MAY_ALIAS != 0 {
            combine_stores(sh, st, &combo)?;
            free_combined_store(st, k);
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// `combine_stores_with_modes` (:186-199).
fn combine_stores_with_modes(sh: &mut Shader, st: &mut State, modes: u32) -> R<()> {
    if st.modes & modes == 0 {
        return Ok(());
    }
    let mut k = 0;
    while k < st.pending.len() {
        let combo = st.pending.as_slice()[k];
        if deref::mode_may_be(sh, combo.dst, modes) {
            combine_stores(sh, st, &combo)?;
            free_combined_store(st, k);
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// `find_matching_combined_store` (:201-210).
fn find_matching_combined_store(sh: &Shader, st: &State, d: InstrId) -> R<Option<usize>> {
    for (k, combo) in st.pending.as_slice().iter().enumerate() {
        if deref::compare(sh, PASS, combo.dst, d)? & cmp::EQUAL != 0 {
            return Ok(Some(k));
        }
    }
    Ok(None)
}

/// `update_combined_store` (:212-275).
fn update_combined_store<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, intrin: InstrId) -> R<()> {
    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(intrin, 0)))?;
    if !deref::mode_may_be(sh, dst, st.modes) {
        return Ok(());
    }
    let mut vec_mask;
    let vec_dst;
    let dt = deref::deref(sh, dst);
    if deref::is_vector(dt.ty) {
        vec_mask = sh.index(intrin, NirIndex::WriteMask).unwrap_or(0) as u32;
        vec_dst = dst;
    } else {
        /* Besides vectors, only direct array derefs of vectors are
         * handled. */
        let index = if dt.deref_type == super::DerefType::Array { deref::const_index(sh, dst) } else { None };
        let parent = if dt.deref_type == super::DerefType::Array { deref::parent(sh, dst) } else { InstrId::NONE };
        let (Some(index), false) = (index, parent.is_none() || !deref::is_vector(deref::deref(sh, parent).ty)) else {
            return combine_stores_with_deref(sh, st, dst);
        };
        vec_dst = parent;
        if index >= deref::vector_elements(deref::deref(sh, vec_dst).ty) as u64 {
            /* Storing to an invalid index is a no-op. */
            sh.instr_remove(intrin);
            st.progress = true;
            return Ok(());
        }
        vec_mask = 1 << index;
    }
    let k = match find_matching_combined_store(sh, st, vec_dst)? {
        Some(k) => k,
        None => {
            /* list_add: at the head */
            let combo = Combo { write_mask: 0, dst: vec_dst, latest: InstrId::NONE, stores: [InstrId::NONE; 16] };
            st.pending.push(sh.arena, combo).map_err(oos)?;
            let p = st.pending.as_mut_slice();
            p.rotate_right(1);
            0
        }
    };
    /* Use pass_flags to reference count the store based on how many
     * components are still used by the combination. */
    sh.instr_mut(intrin).pass_flags = vec_mask.count_ones() as u8;
    let mut combo = st.pending.as_slice()[k];
    combo.latest = intrin;
    /* Update the combined_store, clearing up older overlapping
     * references. */
    combo.write_mask |= vec_mask;
    while vec_mask != 0 {
        let i = vec_mask.trailing_zeros() as usize;
        vec_mask &= vec_mask - 1;
        let prev_store = combo.stores[i];
        if !prev_store.is_none() {
            let flags = sh.instr(prev_store).pass_flags - 1;
            sh.instr_mut(prev_store).pass_flags = flags;
            if flags == 0 {
                sh.instr_remove(prev_store);
            } else {
                let prev_mask = sh.index(prev_store, NirIndex::WriteMask).unwrap_or(0) as u32;
                sh.set_index(prev_store, NirIndex::WriteMask, (prev_mask & !(1 << i)) as i32);
            }
            st.progress = true;
        }
        combo.stores[i] = combo.latest;
    }
    st.pending.as_mut_slice()[k] = combo;
    Ok(())
}

/// `combine_stores_block` (:277-395).
fn combine_stores_block<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, block: super::BlockId) -> R<()> {
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        let next = sh.instr_next(i);
        if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
            match op {
                NirIntrinsic::StoreDeref => {
                    if sh.index(i, NirIndex::Access).unwrap_or(0) & ACCESS_VOLATILE != 0 {
                        let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                        combine_stores_with_deref(sh, st, dst)?;
                    } else {
                        update_combined_store(sh, st, i)?;
                    }
                }
                NirIntrinsic::LoadDeref => {
                    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                    combine_stores_with_deref(sh, st, src)?;
                }
                NirIntrinsic::CopyDeref => {
                    let dst = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 0)))?;
                    let src = deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, 1)))?;
                    combine_stores_with_deref(sh, st, dst)?;
                    combine_stores_with_deref(sh, st, src)?;
                }
                _ => {}
            }
        }
        i = next;
    }
    /* At the end of the block, try all the remaining combinations. */
    let modes = st.modes;
    combine_stores_with_modes(sh, st, modes)
}

/// `nir_opt_combine_stores` (:397-429) on `main`.
pub fn opt_combine_stores(sh: &mut Shader, modes: u32) -> R<bool> {
    let mut st = State { modes, pending: AVec::new(), progress: false };
    let mut block = sh.start_block();
    let mut r = Ok(());
    while !block.is_none() {
        r = combine_stores_block(sh, &mut st, block);
        if r.is_err() {
            break;
        }
        block = sh.block_cf_tree_next(block);
    }
    st.pending.release(sh.arena);
    r?;
    Ok(sh.progress(st.progress, metadata::CONTROL_FLOW))
}
