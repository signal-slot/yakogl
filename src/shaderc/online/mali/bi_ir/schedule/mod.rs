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
//! 4. [`helper_invocations::analyze_helper_terminate`] and
//!    [`helper_invocations::mark_clauses_td`] (bi_helper_invocations.c):
//!    which clauses end the helper invocations.
//!
//! What Mesa prints after these (`BIFROST_MESA_DEBUG=shaders`, the second
//! `bi_print_shader`) is what [`crate::print::shader`] prints of the result,
//! and [`crate::to_clause::shader`] of the result packs to Mesa's bytes.
//!
//! Mesa works on pointers into lists; here a block's instructions are an
//! arena and a tuple holds indices into it until the clause is done, which
//! keeps Mesa's order of every step (the worklist scan, the tie rules, the
//! rewrites) without its aliasing. The float controls of the NIR shader,
//! which decide the flush-to-zero mode, are the program's
//! ([`Shader::float_controls`]).
//!
//! Mesa's helper analysis before register allocation
//! (`bi_analyze_helper_requirements`, which sets the `skip` modifier of
//! texture instructions) runs in [`crate::ra::late_passes`]; its result is
//! in the post-RA program already.

use alloc::string::String;

use crate::bir::{mod_name, num_successors, set_opcode};
use crate::early::build::new as build;
use crate::{helper_invocations, modifier, opc, Block, Index, Instr, Shader, Swizzle, MODIFIERS};

pub mod control_flow;
pub mod sched;
pub mod scoreboard;

#[cfg(test)]
mod tests;

/// `FLOAT_CONTROLS_DENORM_PRESERVE_FP16` and the bits after it
/// (shader_enums.h).
pub mod float_controls {
    pub const DENORM_PRESERVE_FP16: u32 = 1 << 0;
    pub const DENORM_PRESERVE_FP32: u32 = 1 << 1;
    pub const DENORM_FLUSH_TO_ZERO_FP16: u32 = 1 << 3;
    pub const DENORM_FLUSH_TO_ZERO_FP32: u32 = 1 << 4;
}

/// bifrost_compile.c:4584-4601 for arch <= 8: `bi_opt_control_flow`,
/// `bi_schedule`, `bi_assign_scoreboard`, `bi_analyze_helper_terminate`,
/// `bi_mark_clauses_td`. The float controls are the program's
/// ([`Shader::float_controls`]).
pub fn schedule(s: &mut Shader) -> Result<(), String> {
    if s.arch() >= 9 {
        return Err(String::from("the Bifrost scheduler is for arch <= 8"));
    }
    control_flow::opt_control_flow(s);
    sched::schedule(s)?;
    scoreboard::assign_scoreboard(s);
    let flags = helper_invocations::analyze_helper_terminate(s);
    helper_invocations::mark_clauses_td(s, &flags);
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
