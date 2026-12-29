// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2021 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_helper_invocations.c
// Upstream-Copyright: Copyright (C) 2019-2021 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! bi_helper_invocations.c: which instructions need the helper invocations
//! of a fragment shader, before register allocation
//! ([`analyze_helper_requirements`], the texture instructions' `skip` bit)
//! and after scheduling ([`analyze_helper_terminate`],
//! [`mark_clauses_td`], the clauses that end them).
//!
//! In `bi_analyze_helper_requirements` the dependency set is, as in Mesa,
//! a bit set of `32 * ssa_alloc` bits (`calloc(sizeof(BITSET_WORD),
//! ssa_alloc)`) indexed by an operand's `value` whatever its kind: a
//! branch's constant operand marks the SSA value of the same number
//! (:111-135), and a null destination is value 0 (:217-221). A value past
//! the set, which Mesa would write out of bounds, is not marked here.
//!
//! `TEX_GRADIENT` (Valhall only) needs helpers unless its
//! `derivative_enable` field is set, which the BIR here does not hold: it
//! counts as needing them.

use alloc::vec;
use alloc::vec::Vec;

use crate::bir::{mod_name, BitSet};
use crate::liveness::block_instrs;
use crate::schedule::note;
use crate::{modifier, opc, Instr, Shader, Stage};

/// :43-60 `bi_has_skip_bit`.
fn has_skip_bit(op: u16) -> bool {
    matches!(
        op,
        opc::TEX_SINGLE
            | opc::TEXC
            | opc::TEXC_DUAL
            | opc::TEXS_2D_F16
            | opc::TEXS_2D_F32
            | opc::TEXS_CUBE_F16
            | opc::TEXS_CUBE_F32
            | opc::VAR_TEX_F16
            | opc::VAR_TEX_F32
    )
}

/// `bi_instr_uses_helpers`.
pub fn instr_uses_helpers(i: &Instr) -> bool {
    match i.op {
        opc::TEXC
        | opc::TEXC_DUAL
        | opc::TEXS_2D_F16
        | opc::TEXS_2D_F32
        | opc::TEXS_CUBE_F16
        | opc::TEXS_CUBE_F32
        | opc::VAR_TEX_F16
        | opc::VAR_TEX_F32 => i.mod_value(modifier::LOD_MODE, None) == 0,
        opc::TEX_SINGLE => matches!(mod_name(i, modifier::VA_LOD_MODE), "computed_lod" | "computed_bias"),
        opc::TEX_GRADIENT | opc::WMASK | opc::CLPER_I32 | opc::CLPER_OLD_I32 => true,
        _ => false,
    }
}

/// :102-136 `bi_add_branch_compare_values`.
fn add_branch_compare_values(i: &Instr, deps: &mut BitSet) {
    match i.op {
        opc::BRANCHZI | opc::BRANCHC_I16 | opc::BRANCHC_I32 => deps.set(i.src[0].value),
        opc::BRANCH_F16
        | opc::BRANCH_F32
        | opc::BRANCH_I16
        | opc::BRANCH_I32
        | opc::BRANCH_S16
        | opc::BRANCH_S32
        | opc::BRANCH_U16
        | opc::BRANCH_U32
        | opc::BRANCHZ_F16
        | opc::BRANCHZ_F32
        | opc::BRANCHZ_I16
        | opc::BRANCHZ_I32
        | opc::BRANCHZ_S16
        | opc::BRANCHZ_S32
        | opc::BRANCHZ_U16
        | opc::BRANCHZ_U32 => {
            deps.set(i.src[0].value);
            deps.set(i.src[1].value);
        }
        _ => {}
    }
}

/// :210-232 `bi_helper_block_update`.
fn block_update(deps: &mut BitSet, instrs: &[Instr]) -> bool {
    let mut progress = false;
    for i in instrs.iter().rev() {
        for d in &i.dest {
            if !deps.get(d.value) {
                continue;
            }
            for s in i.src.iter().filter(|s| s.is_ssa()) {
                progress |= !deps.get(s.value);
                deps.set(s.value);
            }
            break;
        }
    }
    progress
}

/// :234-280 `bi_analyze_helper_requirements`.
pub fn analyze_helper_requirements(s: &mut Shader) {
    let mut deps = BitSet::new(32 * s.ssa_alloc);
    for b in &s.blocks {
        for i in &b.instrs {
            if instr_uses_helpers(i) {
                for s in i.src.iter().filter(|s| s.is_ssa()) {
                    deps.set(s.value);
                }
            } else {
                add_branch_compare_values(i, &mut deps);
            }
        }
    }
    loop {
        let mut progress = false;
        for b in s.blocks.iter().rev() {
            progress |= block_update(&mut deps, &b.instrs);
        }
        if !progress {
            break;
        }
    }
    for b in &mut s.blocks {
        for i in &mut b.instrs {
            if !has_skip_bit(i.op) {
                continue;
            }
            let exec = i.dest.iter().any(|d| deps.get(d.value));
            i.set_mod(modifier::SKIP, None, !exec as u8);
        }
    }
}

/// `bi_analyze_helper_terminate`: per block position, its `pass_flags`
/// (the block needs helpers or leads to one that does); empty outside
/// fragment shaders and for blend shaders.
pub fn analyze_helper_terminate(s: &Shader) -> Vec<bool> {
    if s.stage != Stage::Fragment || s.is_blend {
        return Vec::new();
    }
    let mut flags = vec![false; s.blocks.len()];
    for b in (0..s.blocks.len()).rev() {
        if !flags[b] && block_instrs(&s.blocks[b]).into_iter().any(instr_uses_helpers) {
            propagate(s, b, &mut flags);
        }
    }
    flags
}

/// `bi_propagate_pass_flag`: depth first through the predecessors.
fn propagate(s: &Shader, b: usize, flags: &mut [bool]) {
    flags[b] = true;
    for p in &s.blocks[b].predecessors {
        if let Some(p) = s.block_position(*p) {
            if !flags[p] {
                propagate(s, p, flags);
            }
        }
    }
}

/// `bi_mark_clauses_td`.
pub fn mark_clauses_td(s: &mut Shader, flags: &[bool]) {
    if s.stage != Stage::Fragment || s.is_blend {
        return;
    }
    for b in 0..s.blocks.len() {
        // bi_block_terminates_helpers
        let needed =
            s.blocks[b].successors.iter().map_while(|x| *x).filter_map(|x| s.block_position(x)).any(|p| flags[p]);
        let mut helpers = needed;
        for c in s.blocks[b].clauses.iter_mut().rev() {
            for i in c.tuples.iter().rev().flat_map(|t| [&t.add, &t.fma]).flatten() {
                helpers |= instr_uses_helpers(i);
            }
            c.td = !helpers;
            if helpers {
                note("clause keeps helpers (no td)");
            }
        }
    }
}
