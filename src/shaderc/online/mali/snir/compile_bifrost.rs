// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c
//    (bi_compile_variant_nir :4345-4657 for arch <= 8, bi_pack_clauses
//    :4244-4265, the IDVS variant fields and the preload of
//    bi_compile_variant :4665-4725)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The arch-7 (Bifrost, the Mali-G31) compile of one shader variant: the
//! shader NIR as the arch-7 pipeline leaves it to the program's bytes, the
//! stages of `bi_compile_variant_nir` (bifrost_compile.c:4345-4657) chained:
//!
//! 1. [`select_bifrost::select`]: Mesa's BIR (`emit_cf_list` and the
//!    blocks' numbering), then yakogl-mali-bi-ir's `early::optimize` up to
//!    Mesa's first print (:4538-4539, `prera`);
//! 2. `ra::late_passes`: the helper analysis, the dual-texture fusion,
//!    `bi_lower_fau`, CSE, DCE, the pre-RA schedulers, register allocation
//!    and `bi_opt_post_ra`, up to the second print (:4584-4585, `postra`);
//! 3. `schedule::schedule`: `bi_opt_control_flow`, `bi_schedule`, the
//!    scoreboard and the helper-termination marks, up to the third print
//!    (:4606-4607, `sched`);
//! 4. `to_clause::pack`: `bi_pack_clauses` (:4244-4265), the bytes and the
//!    first clause's waits.
//!
//! The facts the selection knows and Mesa's prints do not hold reach the
//! later stages through the program (yakogl-mali-bi-ir `Shader::ssa_alloc`,
//! `Block::loop_header`, `Instr::scheduling_barrier`,
//! `Shader::float_controls`), not through the guesses the stages make when
//! they read a print.
//!
//! The three prints, as `BIFROST_MESA_DEBUG=shaders` writes them, go to
//! the caller's list when it gives one ([`compile_bifrost`]'s `prints`),
//! each as soon as its stage is done, so that a failing compile has the
//! prints of the stages before the failure.
//!
//! An IDVS varying variant whose NIR writes no varying compiles, as Mesa
//! compiles it, to a program of empty blocks: its three prints are Mesa's
//! and its bytes none (`bi_pack_clauses` pads only a program with bytes,
//! :4259-4265); the driver then leaves the secondary shader disabled
//! (`info->vs.secondary_enable = binary->size > offset`, :4708).
//!
//! Like the selection, this is built for host tests only (snir.rs): the
//! product's compile (product.rs) is Valhall's.

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use yakogl_mali_bi_ir as bi;

use bi::early::MessagePreload;

use super::select_bifrost::{self, Idvs, Options};
use super::{PassError, Shader};

/// Where a compile stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    /// The selection refused the NIR.
    Select(PassError),
    /// Register allocation needs spilling, which is not transcribed.
    Ra(bi::ra::Refusal),
    /// The scheduler failed (an instruction no clause takes).
    Schedule(String),
    /// The packer refused the scheduled program.
    Pack(String),
}

/// What the driver reads of one compiled variant (the fields of Mesa's
/// `pan_shader_info` and `bifrost_shader_info` this compile fills).
#[derive(Clone, Debug)]
pub struct Compiled {
    /// The program, with the prefetcher's zero padding unless empty
    /// (`bi_pack_clauses`).
    pub code: Vec<u8>,
    /// `ctx->info.work_reg_count`: the registers the program uses.
    pub work_reg_count: u32,
    /// `ctx->ubo_mask`: the UBOs still read from memory.
    pub ubo_mask: u32,
    /// `info->tls_size`: the bytes of thread-local storage, the NIR's
    /// scratch (bifrost_nir.c:1289); register allocation adds none, as it
    /// does not spill here.
    pub tls_size: u32,
    /// `info.bifrost->messages`: the messages a fragment shader preloads.
    pub messages: [MessagePreload; 2],
    /// `info.bifrost->wait_6`, `wait_7`: the first clause waits on the
    /// ATEST or BLEND slot.
    pub wait_6: bool,
    pub wait_7: bool,
    /// The variant is an IDVS varying shader with a program
    /// (`info->vs.secondary_enable`, :4708); false for the other variants.
    pub secondary_enable: bool,
    /// The registers the hardware preloads (`info->preload`, or
    /// `info->vs.secondary_preload` of a varying variant, :4686-4714): bit
    /// r is set when register r is live into the program's first block,
    /// [`preload`].
    pub preload: u64,
    /// `info.bifrost->blend[rt].type`: the `nir_alu_type` each render
    /// target's `BLEND` takes (bifrost_compile.c:1703), 0 for a target the
    /// program does not blend to.
    pub blend_types: [u8; 8],
    /// `info.bifrost->blend[rt].return_offset`: where in the program a
    /// blend shader of target rt returns to (bi_pack.c
    /// `bi_collect_blend_ret_addr`), 0 when the target's `BLEND` ends the
    /// program (the blend shader then ends the thread).
    pub blend_returns: [u32; 8],
}

/// `first_block->reg_live_in` as `bi_compile_variant` reads it (:4686-4687):
/// the registers live into the first block by `bi_postra_liveness`. Mesa's
/// last `bi_postra_liveness` is the one `bi_opt_dce_post_ra` runs inside
/// `bi_schedule`, on the scheduled program (bifrost/bi_schedule.c:
/// 2189-2201, bi_opt_dce.c:137-139); nothing after it computes the
/// liveness again. This one runs on the finished program instead, which
/// reads and writes the same registers: `bi_opt_dce_post_ra` nulls only a
/// destination that is not live after its instruction (whose write
/// therefore killed nothing that was live), `bi_add_nop_for_atest`, the
/// scoreboard and the helper-termination marks touch no register operand.
/// The one exception is `DTSEL_IMM`, whose destination the DCE nulls even
/// when it is live (bi_opt_dce.c:144-145): a program with one is refused
/// here rather than given a preload set that may differ.
fn preload(s: &bi::Shader) -> Result<u64, CompileError> {
    let dtsel = s.blocks.iter().any(|b| bi::liveness::block_instrs(b).iter().any(|i| i.op == bi::opc::DTSEL_IMM));
    if dtsel {
        return Err(CompileError::Pack(String::from(
            "the preload of a program with a DTSEL_IMM (its destination is nulled while live)",
        )));
    }
    let (live_in, _) = bi::liveness::postra_liveness(s);
    Ok(live_in.first().copied().unwrap_or(0))
}

/// One variant from the shader NIR as the arch-7 pipeline leaves it
/// (`pipeline::fragment`, or `pipeline::vertex` of the variant): its BIR
/// through every stage to its bytes. `opts` are the selection's (the GPU,
/// the IDVS variant, the fragment shader's outputs, the FAU layout); its
/// FAU layout is the shader's `info.fau`, which Mesa shares between a
/// vertex shader's two IDVS variants (bifrost_compile.c:4351-4352): the
/// compile leaves in it what this variant pushed, for the varying variant
/// after the position one, also when a later stage fails. With `prints`,
/// each of Mesa's three prints is pushed to it as its stage ends.
pub fn compile_bifrost(
    sh: &mut Shader,
    opts: &mut Options,
    mut prints: Option<&mut Vec<String>>,
) -> Result<Compiled, CompileError> {
    let fragment = sh.stage == super::Stage::Fragment;
    let tls_size = sh.scratch_size;
    let mut ctx = select_bifrost::select(sh, opts).map_err(CompileError::Select)?;
    bi::early::optimize(&mut ctx, fragment);
    opts.fau = ctx.fau.clone();
    let mut print = |s: &bi::Shader| {
        if let Some(p) = prints.as_deref_mut() {
            p.push(bi::print::shader(s));
        }
    };
    print(&ctx.shader);
    let mut s = core::mem::take(&mut ctx.shader);
    let work_reg_count = bi::ra::late_passes(&mut s).map_err(CompileError::Ra)?;
    print(&s);
    bi::schedule::schedule(&mut s).map_err(CompileError::Schedule)?;
    print(&s);
    let preload = preload(&s)?;
    let packed = bi::to_clause::pack(&s).map_err(CompileError::Pack)?;
    Ok(Compiled {
        secondary_enable: opts.idvs == Idvs::Varying && !packed.code.is_empty(),
        code: packed.code,
        work_reg_count,
        ubo_mask: ctx.ubo_mask,
        tls_size,
        messages: ctx.messages,
        wait_6: packed.wait_6,
        wait_7: packed.wait_7,
        preload,
        blend_types: ctx.blend_types,
        blend_returns: {
            let mut r = [0u32; 8];
            for &(rt, offset) in &packed.blend_returns {
                r[usize::from(rt)] = offset as u32;
            }
            r
        },
    })
}
