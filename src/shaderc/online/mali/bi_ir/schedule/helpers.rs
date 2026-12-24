// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2021 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_helper_invocations.c (bi_instr_uses_helpers,
//    bi_block_uses_helpers, bi_block_terminates_helpers, bi_propagate_pass_flag,
//    bi_analyze_helper_terminate, bi_mark_clauses_td: lines 64-217)
// Upstream-Copyright: Copyright (C) 2019-2021 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Which clauses of a fragment shader end the helper invocations (`td`):
//! the blocks that need helpers, or lead to a block that does, and in each
//! block every clause after the last instruction that needs them.
//!
//! `TEX_GRADIENT` (Valhall only) needs helpers unless its
//! `derivative_enable` field is set, which the BIR here does not hold: it
//! counts as needing them.

use alloc::vec;
use alloc::vec::Vec;

use super::liveness::block_instrs;
use super::{mod_name, note};
use crate::{modifier, opc, Instr, Shader, Stage};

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
