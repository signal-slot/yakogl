// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2021 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_helper_invocations.c
// Upstream-Copyright: Copyright (C) 2019-2021 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_analyze_helper_requirements` (bi_helper_invocations.c:234-280): a
//! texture instruction gets its `skip` bit unless a value an instruction
//! needing helper invocations reads depends on it.
//!
//! As in Mesa, the dependency set is a bit set of `32 * ssa_alloc` bits
//! (`calloc(sizeof(BITSET_WORD), ssa_alloc)`) indexed by an operand's
//! `value` whatever its kind: a branch's constant operand marks the SSA
//! value of the same number (:111-135), and a null destination is value 0
//! (:217-221). A value past the set, which Mesa would write out of bounds,
//! is not marked here.

use alloc::vec;
use alloc::vec::Vec;

use super::{mod_name, Ctx};
use crate::{modifier, opc, Instr};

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

/// :66-100 `bi_instr_uses_helpers`.
pub fn uses_helpers(i: &Instr) -> bool {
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
        // Valhall's; `derivative_enable` is not among the op's modifiers here
        // (its zeroed field)
        opc::TEX_GRADIENT => true,
        opc::WMASK | opc::CLPER_I32 | opc::CLPER_OLD_I32 => true,
        _ => false,
    }
}

struct Deps(Vec<bool>);

impl Deps {
    fn set(&mut self, v: u32) {
        if let Some(x) = self.0.get_mut(v as usize) {
            *x = true;
        }
    }
    fn test(&self, v: u32) -> bool {
        self.0.get(v as usize).copied().unwrap_or(false)
    }
}

/// :102-136 `bi_add_branch_compare_values`.
fn add_branch_compare_values(i: &Instr, deps: &mut Deps) {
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
fn block_update(deps: &mut Deps, instrs: &[Instr]) -> bool {
    let mut progress = false;
    for i in instrs.iter().rev() {
        for d in &i.dest {
            if !deps.test(d.value) {
                continue;
            }
            for s in i.src.iter().filter(|s| s.is_ssa()) {
                progress |= !deps.test(s.value);
                deps.set(s.value);
            }
            break;
        }
    }
    progress
}

/// :234-280 `bi_analyze_helper_requirements`.
pub fn analyze_helper_requirements(c: &mut Ctx<'_>) {
    let mut deps = Deps(vec![false; 32 * c.ssa_alloc as usize]);
    for b in &c.s.blocks {
        for i in &b.instrs {
            if uses_helpers(i) {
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
        for b in c.s.blocks.iter().rev() {
            progress |= block_update(&mut deps, &b.instrs);
        }
        if !progress {
            break;
        }
    }
    for b in &mut c.s.blocks {
        for i in &mut b.instrs {
            if !has_skip_bit(i.op) {
                continue;
            }
            let exec = i.dest.iter().any(|d| deps.test(d.value));
            i.set_mod(modifier::SKIP, None, !exec as u8);
        }
    }
}
