// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// SPDX-FileCopyrightText: 1999-2009 Brian Paul, VMware, Inc.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c (bi_compile_variant_nir,
//    the arch <= 8 steps between the post-RA print and the packer, lines 4584-4601)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/compiler.h (bi_is_equiv,
//    bi_is_word_equiv, bi_is_staging_src, bi_replace_index, bi_null, bi_num_successors)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bir.c (bi_reconverge_branches,
//    bi_can_replace_with_csel, bi_csel_from_mux)
// Upstream: Mesa 26.2.1 src/compiler/shader_enums.h (FLOAT_CONTROLS_DENORM_*)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-Copyright: Copyright (C) 1999-2008 Brian Paul; Copyright (C) 2009 VMware, Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Bifrost's steps from a register-allocated program to the packer's input,
//! as Mesa runs them for arch <= 8 (bifrost_compile.c:4584-4601):
//!
//! 1. [`control_flow::opt_control_flow`] (`bi_opt_control_flow`): simple
//!    blocks removed, branches to the next block dropped;
//! 2. [`sched::schedule`] (`bi_schedule`, bifrost/bi_schedule.c): the
//!    instructions of each block bundled into clauses of tuples, back to
//!    front, with their constants, FAU index, passthroughs, flush-to-zero
//!    mode and flow control, then `bi_opt_dce_post_ra` and, before arch 7,
//!    `bi_add_nop_for_atest`;
//! 3. [`scoreboard::assign_scoreboard`] (`bi_assign_scoreboard`,
//!    bifrost/bi_scoreboard.c): slots, dependencies, staging barriers;
//! 4. [`helpers::analyze_helper_terminate`] and
//!    [`helpers::mark_clauses_td`] (bi_helper_invocations.c): which clauses
//!    end the helper invocations.
//!
//! What Mesa prints after these (`BIFROST_MESA_DEBUG=shaders`, the second
//! `bi_print_shader`) is what [`crate::print::shader`] prints of the result,
//! and [`crate::to_clause::shader`] of the result packs to Mesa's bytes.
//!
//! Mesa works on pointers into lists; here a block's instructions are an
//! arena and a tuple holds indices into it until the clause is done, which
//! keeps Mesa's order of every step (the worklist scan, the tie rules, the
//! rewrites) without its aliasing. Where Mesa reads a field the BIR does
//! not have, the field is named: the float controls of the NIR shader
//! ([`Options::float_controls`]) for the flush-to-zero mode.
//!
//! Mesa's helper analysis before register allocation
//! (`bi_analyze_helper_requirements`, which sets the `skip` modifier of
//! texture instructions) is not here: it runs on SSA, and its result is in
//! the post-RA program already.

use alloc::string::String;

use crate::{modifier, opc, Block, Index, Instr, Shader, Swizzle, MODIFIERS};

pub mod control_flow;
pub mod helpers;
pub mod liveness;
pub mod sched;
pub mod scoreboard;

#[cfg(test)]
mod tests;

/// What the scheduler reads of the compile beyond the BIR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The NIR shader's `info.float_controls_execution_mode`
    /// (`FLOAT_CONTROLS_*`, shader_enums.h): the denormal mode a float op
    /// asks of its clause (bi_schedule.c `bi_instr_ftz`). GL shaders have
    /// none (0).
    pub float_controls: u32,
}

/// `FLOAT_CONTROLS_DENORM_PRESERVE_FP16` and the bits after it
/// (shader_enums.h).
pub mod float_controls {
    pub const DENORM_PRESERVE_FP16: u32 = 1 << 0;
    pub const DENORM_PRESERVE_FP32: u32 = 1 << 1;
    pub const DENORM_FLUSH_TO_ZERO_FP16: u32 = 1 << 3;
    pub const DENORM_FLUSH_TO_ZERO_FP32: u32 = 1 << 4;
}

/// bifrost_compile.c:4584-4601 for arch <= 8 with no float controls.
pub fn schedule(s: &mut Shader) -> Result<(), String> {
    schedule_with(s, Options::default())
}

/// bifrost_compile.c:4584-4601 for arch <= 8: `bi_opt_control_flow`,
/// `bi_schedule`, `bi_assign_scoreboard`, `bi_analyze_helper_terminate`,
/// `bi_mark_clauses_td`.
pub fn schedule_with(s: &mut Shader, opts: Options) -> Result<(), String> {
    if s.arch() >= 9 {
        return Err(String::from("the Bifrost scheduler is for arch <= 8"));
    }
    control_flow::opt_control_flow(s);
    sched::schedule(s, opts)?;
    scoreboard::assign_scoreboard(s);
    let flags = helpers::analyze_helper_terminate(s);
    helpers::mark_clauses_td(s, &flags);
    Ok(())
}

/// Records which scheduler paths a program takes (the tests' coverage
/// list of the reference programs); nothing outside the tests.
#[cfg(test)]
pub(crate) fn note(feature: &'static str) {
    tests::note(feature);
}

#[cfg(not(test))]
#[inline(always)]
pub(crate) fn note(_feature: &'static str) {}

/// `bi_null()`: zero-initialised, so its swizzle is `H00` (printed
/// `_.h00`), unlike [`Index::NULL`].
pub(crate) const MESA_NULL: Index = Index { swizzle: Swizzle::H00, ..Index::NULL };

/// `bi_is_equiv`.
pub(crate) fn is_equiv(a: &Index, b: &Index) -> bool {
    a.ty == b.ty && a.value == b.value
}

/// `bi_is_word_equiv`.
pub(crate) fn is_word_equiv(a: &Index, b: &Index) -> bool {
    is_equiv(a, b) && a.offset == b.offset
}

/// `bi_is_staging_src`.
pub(crate) fn is_staging_src(i: &Instr, s: usize) -> bool {
    (s == 0 || s == 4) && i.info().sr_read
}

/// `bi_replace_index`: the replacement with the old operand's abs, neg and
/// swizzle, not discarded.
pub(crate) fn replace_index(old: &Index, mut r: Index) -> Index {
    r.abs = old.abs;
    r.neg = old.neg;
    r.swizzle = old.swizzle;
    r.discard = false;
    r
}

/// `bi_replace_src`.
pub(crate) fn replace_src(i: &mut Instr, s: usize, r: Index) {
    i.src[s] = replace_index(&i.src[s], r);
}

/// `BITFIELD64_BIT`, zero past bit 63.
pub(crate) fn bit64(b: u32) -> u64 {
    1u64.checked_shl(b).unwrap_or(0)
}

/// `BITFIELD64_MASK(n) << shift`, zero bits shifted past 63.
pub(crate) fn mask64(n: u32, shift: u32) -> u64 {
    let m = if n >= 64 { !0 } else { (1u64 << n) - 1 };
    m.checked_shl(shift).unwrap_or(0)
}

/// `bi_num_successors`.
pub(crate) fn num_successors(b: &Block) -> usize {
    if b.successors[1].is_some() {
        2
    } else if b.successors[0].is_some() {
        1
    } else {
        0
    }
}

/// The value of a modifier as its option's name.
pub(crate) fn mod_name(i: &Instr, m: u8) -> &'static str {
    MODIFIERS[m as usize].opts.get(i.mod_value(m, None) as usize).copied().unwrap_or("")
}

/// `bi_set_opcode`: Mesa's `bi_instr` keeps its modifier and immediate
/// fields when the op changes; here they move to the new op's slots of the
/// same names.
pub(crate) fn set_opcode(i: &mut Instr, op: u16) {
    let old = i.clone();
    let oi = old.info();
    i.op = op;
    i.mods = [0; crate::MAX_OP_MODS];
    i.imms = [0; crate::MAX_OP_IMMS];
    for m in oi.mods.iter().filter(|m| !m.table) {
        i.set_mod(m.modifier, m.src, old.mod_value(m.modifier, m.src));
    }
    for name in oi.imms {
        if let Some(k) = i.info().imm_slot(name) {
            i.imms[k] = old.imm(name);
        }
    }
}

/// A new instruction as Mesa's builder makes it (bi_builder.h.py): the op,
/// its operands, every modifier zero.
pub(crate) fn build(op: u16, dest: &[Index], src: &[Index]) -> Instr {
    let mut i = Instr::new(op);
    i.dest = dest.to_vec();
    i.src = src.to_vec();
    i
}

/// bir.c `bi_reconverge_branches`.
pub(crate) fn reconverge_branches(s: &Shader, b: &Block) -> bool {
    if num_successors(b) == 1 {
        let succ = b.successors[0].and_then(|x| s.block_position(x));
        succ.is_some_and(|p| s.blocks[p].predecessors.len() > 1)
    } else {
        true
    }
}

/// bir.c `bi_can_replace_with_csel`.
pub(crate) fn can_replace_with_csel(i: &Instr) -> bool {
    (i.op == opc::MUX_I32 || i.op == opc::MUX_V2I16)
        && mod_name(i, modifier::MUX) != "bit"
        && i.src[0].swizzle == Swizzle::H01
        && i.src[1].swizzle == Swizzle::H01
        && i.src[2].swizzle == Swizzle::H01
}

/// bir.c `bi_csel_from_mux` (`must_sign` false, as the scheduler calls it).
pub(crate) fn csel_from_mux(i: &Instr, must_sign: bool) -> Instr {
    let mux = mod_name(i, modifier::MUX);
    let b32 = i.op == opc::MUX_I32;
    let cmpf = if mux == "neg" { "lt" } else { "eq" };
    let mut csel = build(opc::CSEL_U32, &[i.dest[0]], &[i.src[2], Index::imm(0), i.src[0], i.src[1]]);
    csel.set_mod(modifier::CMPF, None, MODIFIERS[modifier::CMPF as usize].value(cmpf).unwrap_or(0));
    let op = match mux {
        "int_zero" if must_sign => {
            if b32 {
                opc::CSEL_U32
            } else {
                opc::CSEL_V2U16
            }
        }
        "int_zero" => {
            if b32 {
                opc::CSEL_I32
            } else {
                opc::CSEL_V2I16
            }
        }
        "neg" => {
            if b32 {
                opc::CSEL_S32
            } else {
                opc::CSEL_V2S16
            }
        }
        _ => {
            if b32 {
                opc::CSEL_F32
            } else {
                opc::CSEL_V2F16
            }
        }
    };
    set_opcode(&mut csel, op);
    csel
}
