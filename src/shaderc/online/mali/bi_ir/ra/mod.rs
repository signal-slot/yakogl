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
//!    ([`helpers`]);
//! 2. `bi_opt_fuse_dual_texture` ([`dual_tex`]);
//! 3. `bi_lower_fau` ([`lower_fau`], arch <= 8);
//! 4. `bi_opt_cse`, `bi_opt_dce` ([`cse`], [`dce`]);
//! 5. `bi_iterator_schedule`, `bi_pressure_schedule` ([`sched`]);
//! 6. `bi_register_allocate` ([`regalloc`], bi_ra.c whole, but spilling);
//! 7. `bi_opt_post_ra` ([`post_ra`]).
//!
//! `bi_validate` between them checks and changes nothing; it is not run.
//!
//! What the print does not hold and the passes read (lib.rs lists what a
//! parsed program lacks):
//! - `ctx->ssa_alloc`: taken as one past the largest SSA value of the
//!   program ([`Ctx::new`]). Mesa's may be larger (values DCE removed); it
//!   reaches nothing printed: new values are numbered from it and
//!   `squeeze_index` renumbers them all by first appearance before LCRA.
//! - `block->loop_header` (set on a loop's continue block,
//!   bifrost_compile.c:3751): a block with a predecessor at or after it in
//!   layout order, which is that block in Mesa's structured emission.
//! - `NOP.scheduling_barrier` (not in the op's modifiers): no NOP of a print
//!   is taken as a barrier.

use alloc::vec::Vec;

use crate::{modifier, opc, Index, Instr, MessageType, Shader, Stage, Swizzle, MODIFIERS};

pub mod cse;
pub mod dce;
pub mod dual_tex;
pub mod helpers;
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

/// The program and the `bi_context` fields the passes read.
pub struct Ctx<'s> {
    pub s: &'s mut Shader,
    /// `ctx->ssa_alloc`.
    pub ssa_alloc: u32,
}

impl<'s> Ctx<'s> {
    pub fn new(s: &'s mut Shader) -> Ctx<'s> {
        let mut max = 0;
        for b in &s.blocks {
            for i in &b.instrs {
                for x in i.dest.iter().chain(i.src.iter()) {
                    if x.is_ssa() {
                        max = max.max(x.value + 1);
                    }
                }
            }
        }
        Ctx { s, ssa_alloc: max }
    }

    pub fn arch(&self) -> u32 {
        self.s.arch()
    }

    /// `bi_temp`.
    pub fn temp(&mut self) -> Index {
        let v = self.ssa_alloc;
        self.ssa_alloc += 1;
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

    /// `block->loop_header` (see the module's header).
    pub fn loop_header(&self, b: usize) -> bool {
        self.preds(b).iter().any(|&p| p >= b)
    }

    /// `bi_predecessor_index`.
    pub fn predecessor_index(&self, succ: usize, pred: usize) -> usize {
        self.preds(succ).iter().position(|&p| p == pred).unwrap()
    }
}

/// compiler.h `bi_replace_index`: the replacement with the old index's
/// modifiers, not marked as a last use.
pub fn replace_index(old: Index, mut new: Index) -> Index {
    new.abs = old.abs;
    new.neg = old.neg;
    new.swizzle = old.swizzle;
    new.discard = false;
    new
}

/// compiler.h `bi_replace_src`.
pub fn replace_src(i: &mut Instr, s: usize, new: Index) {
    i.src[s] = replace_index(i.src[s], new);
}

/// compiler.h `bi_is_equiv`: the same value of the same kind.
pub fn is_equiv(a: Index, b: Index) -> bool {
    a.ty == b.ty && a.value == b.value
}

/// compiler.h `bi_is_staging_src`.
pub fn is_staging_src(i: &Instr, s: usize) -> bool {
    (s == 0 || s == 4) && i.info().sr_read
}

/// bir.c `bi_writemask`.
pub fn writemask(i: &Instr, d: usize) -> u32 {
    let n = i.count_write(d);
    let mask = if n >= 32 { u32::MAX } else { (1u32 << n) - 1 };
    mask << i.dest[d].offset
}

/// The name of a modifier's value (`""` when the op has no such modifier
/// and the value is not an option).
pub fn mod_name(i: &Instr, m: u8) -> &'static str {
    MODIFIERS[m as usize].opts.get(i.mod_value(m, None) as usize).copied().unwrap_or("")
}

/// bir.c `bi_side_effects`.
pub fn side_effects(i: &Instr) -> bool {
    let info = i.info();
    if info.last {
        return true;
    }
    if matches!(i.op, opc::DISCARD_F32 | opc::DISCARD_B32) {
        return true;
    }
    match info.message {
        MessageType::None
        | MessageType::Varying
        | MessageType::Attribute
        | MessageType::Tex
        | MessageType::Vartex
        | MessageType::Load
        | MessageType::Bit64 => false,
        MessageType::Tile => i.op != opc::LD_TILE,
        _ => true,
    }
}

/// `bi_mov_i32_to`.
pub fn mov(dest: Index, src: Index) -> Instr {
    let mut m = Instr::new(opc::MOV_I32);
    m.dest.push(dest);
    m.src.push(src);
    m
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
    let mut c = Ctx::new(s);
    if c.s.stage == Stage::Fragment {
        dce::dce(&mut c);
        helpers::analyze_helper_requirements(&mut c);
    }
    dual_tex::fuse_dual_texture(&mut c);
    if c.arch() <= 8 {
        lower_fau::lower_fau(&mut c);
    }
    cse::cse(&mut c);
    dce::dce(&mut c);
    sched::iterator_schedule(&mut c);
    sched::pressure_schedule(&mut c);
    let regs = regalloc::register_allocate(&mut c)?;
    post_ra(c.s);
    Ok(regs)
}

/// compiler.h `bi_null()`: a zeroed `bi_index` of type null, whose
/// swizzle is 0, `BI_SWIZZLE_H00` (printed `_.h00`), where [`Index::NULL`]
/// has the identity.
pub const NULL: Index = Index { swizzle: Swizzle::H00, ..Index::NULL };

/// `I->seg == BI_SEG_UBO`.
pub fn seg_is_ubo(i: &Instr) -> bool {
    mod_name(i, modifier::SEG) == "ubo"
}
