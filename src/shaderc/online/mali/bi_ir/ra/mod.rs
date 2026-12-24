// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c
//    (bi_compile_variant_nir :4538-4584, bi_opt_post_ra :4200-4208)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h
//    (bi_replace_index, bi_is_staging_src, bi_preload_reg)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bir.c (bi_writemask,
//    bi_side_effects)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! From Mesa's pre-RA print to its post-RA print: everything
//! `bi_compile_variant_nir` runs between the two `bi_print_shader` calls
//! (bifrost_compile.c:4538 and :4584), in Mesa's order, for arch 7 and 8
//! ([`late_passes`]):
//!
//! 1. fragment shaders: `bi_opt_dce`, `bi_analyze_helper_requirements`
//!    ([`crate::dce`], [`crate::helper_invocations`]);
//! 2. `bi_opt_fuse_dual_texture` ([`dual_tex`]);
//! 3. `bi_lower_fau` ([`lower_fau`], arch <= 8);
//! 4. `bi_opt_cse`, `bi_opt_dce` ([`crate::cse`], [`crate::dce`]);
//! 5. `bi_iterator_schedule`, `bi_pressure_schedule` ([`sched`]);
//! 6. `bi_register_allocate` ([`regalloc`], bi_ra.c whole, but spilling);
//! 7. `bi_opt_post_ra` ([`post_ra`]).
//!
//! `bi_validate` between them checks and changes nothing; it is not run.
//!
//! The passes read what the print does not hold from the program: its
//! `ctx->ssa_alloc` ([`Shader::ssa_alloc`]), a block's `loop_header`
//! ([`crate::Block::loop_header`]) and a NOP's `scheduling_barrier`
//! ([`Instr::scheduling_barrier`]): the selection's when the stages are
//! chained, [`crate::parse::shader`]'s guesses for a program read from
//! Mesa's print.

use alloc::vec::Vec;

use crate::bir::{is_equiv, mod_name};
use crate::{cse, dce, helper_invocations, modifier, opc, Index, Instr, Shader, Stage};

pub mod dual_tex;
pub mod lower_fau;
pub mod regalloc;
pub mod sched;

#[cfg(test)]
mod tests;

/// Why the passes do not reach Mesa's post-RA program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The program's SSA register demand is over the 64 registers, where
    /// Mesa spills in SSA form (`bi_spill_ssa`, bi_ra.c:1247-1266), which is
    /// not transcribed.
    SpillSsa { demand: u32 },
    /// LCRA found no solution in the full file, where Mesa spills a node
    /// and tries again (bi_ra.c:1288-1313), which is not transcribed.
    Spill,
}

/// The program the passes work on (`bi_context`: the program and its
/// `ssa_alloc`).
pub struct Ctx<'s> {
    pub s: &'s mut Shader,
}

impl<'s> Ctx<'s> {
    pub fn new(s: &'s mut Shader) -> Ctx<'s> {
        Ctx { s }
    }

    pub fn arch(&self) -> u32 {
        self.s.arch()
    }

    /// `bi_temp`.
    pub fn temp(&mut self) -> Index {
        let v = self.s.ssa_alloc;
        self.s.ssa_alloc += 1;
        Index::ssa(v)
    }

    /// The positions of a block's successors (`bi_foreach_successor`).
    pub fn succs(&self, b: usize) -> Vec<usize> {
        self.s.blocks[b].successors.iter().flatten().filter_map(|&i| self.s.block_position(i)).collect()
    }

    /// The positions of a block's predecessors, in Mesa's order.
    pub fn preds(&self, b: usize) -> Vec<usize> {
        self.s.blocks[b].predecessors.iter().filter_map(|&i| self.s.block_position(i)).collect()
    }

    /// `block->loop_header`.
    pub fn loop_header(&self, b: usize) -> bool {
        self.s.blocks[b].loop_header
    }

    /// `bi_predecessor_index`.
    pub fn predecessor_index(&self, succ: usize, pred: usize) -> usize {
        self.preds(succ).iter().position(|&p| p == pred).unwrap()
    }
}

/// `bi_mov_i32_to`.
pub fn mov(dest: Index, src: Index) -> Instr {
    crate::early::build::new(opc::MOV_I32, &[dest], &[src])
}

/// compiler.h `bi_preload_reg` for the registers RA reads, arch < 9.
pub mod preload {
    pub const BLEND_SRC0_C0: u32 = 0;
    pub const BLEND_SRC1_C0: u32 = 4;
    pub const BLEND_LINK: u32 = 48;
    pub const CUMULATIVE_COVERAGE: u32 = 60;
}

/// bifrost_compile.c:4200-4208 `bi_opt_post_ra`: a move from a register to
/// itself goes.
pub fn post_ra(s: &mut Shader) {
    for b in &mut s.blocks {
        b.instrs.retain(|i| !(i.op == opc::MOV_I32 && is_equiv(i.dest[0], i.src[0])));
    }
}

/// bifrost_compile.c:4545-4584, from after the pre-RA print to the post-RA
/// print (the optimising route; arch 7 and 8). Returns the work register
/// count (`ctx->info.work_reg_count`).
pub fn late_passes(s: &mut Shader) -> Result<u32, Refusal> {
    if s.stage == Stage::Fragment {
        dce::opt_dce(s, false);
        helper_invocations::analyze_helper_requirements(s);
    }
    let mut c = Ctx::new(s);
    dual_tex::fuse_dual_texture(&mut c);
    if c.arch() <= 8 {
        lower_fau::lower_fau(&mut c);
    }
    cse::opt_cse(c.s);
    dce::opt_dce(c.s, false);
    sched::iterator_schedule(&mut c);
    sched::pressure_schedule(&mut c);
    let regs = regalloc::register_allocate(&mut c)?;
    post_ra(c.s);
    Ok(regs)
}

/// `I->seg == BI_SEG_UBO`.
pub fn seg_is_ubo(i: &Instr) -> bool {
    mod_name(i, modifier::SEG) == "ubo"
}
