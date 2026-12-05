// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014 Connor Abbott
// SPDX-FileCopyrightText: 2015, 2019 Red Hat
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2021, 2025 Valve Corporation
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2022, 2026 Amazon.com, Inc. or its affiliates.
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Derived from Mesa 26.2.1 src/compiler/glsl/gl_nir_linker.c,
// gl_nir_link_varyings.c, src/mesa/state_tracker/st_glsl_to_nir.cpp,
// src/gallium/drivers/panfrost/pan_shader.c, pan_nir_lower_res_indices.c,
// pan_blend_cso.c, src/panfrost/compiler/bifrost/bifrost_nir.c,
// bifrost_compile.c, pan_compiler.c, pan_nir_lower_noperspective.c,
// pan_nir_lower_bool_to_bitsize.c, pan_nir_collect_varyings.c,
// pan_nir_resize_varying_io.c, pan_nir_fuse_io_cvt.c and
// src/compiler/nir/nir_inline_sysval.c, nir_opt_dead_cf.c (MIT; holders
// from those files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! Mesa's pass order on the shader NIR, from the NIR the translation makes
//! (the `ssa` point of docs/notes/mali-shader-nir.md section 7.2) to the
//! NIR at selection: step S7 (the vertex shader, [`vertex`]) and S7b (the
//! fragment shader, [`fragment`]), the note's section 5. The order below
//! is the vertex shader's; [`fragment`] lists the fragment shader's.
//!
//! The order is Mesa 26.2.1's for an ES 2 program on panfrost (v10), read
//! from the source and checked against the drm-shim build's
//! `NIR_DEBUG=print_vs` stream, which names every pass in the order it
//! runs:
//!
//! 1. the rest of the link's first `gl_nir_opts` (gl_nir_link_varyings.c:
//!    4175, the loop gl_nir_linker.c:46-130), from its first
//!    `nir_opt_find_array_copies` (the `ssa` point is the NIR before it);
//! 2. the link's IO: the varyings' final places (gl_nir_link_varyings.c:
//!    4180-4303: precisions, the unpaired varyings, unused inputs at
//!    :4225, `assign_final_varying_locations` with
//!    `gl_nir_lower_packed_varyings`),
//!    `nir_lower_io_passes` (nir_lower_io.c:1418-1517) and
//!    `nir_opt_varyings_bulk` (nir_opt_varyings.c:6168-6290);
//! 3. the state tracker: `st_link_glsl_to_nir` (st_glsl_to_nir.cpp:
//!    438-580), `st_finalize_nir` (:723-760) and the variant's
//!    `nir_unlower_io_to_vars` with `gl_nir_opts` (st_program.c:862-874);
//! 4. the driver at create time: `pan_preprocess_nir` (pan_compiler.c:
//!    111-130, `bifrost_preprocess_nir` bifrost_nir.c:400-432) and the IO
//!    lowering of `panfrost_create_shader_state` (pan_shader.c:566-591);
//! 5. the driver at compile time: `panfrost_shader_compile`
//!    (pan_shader.c:96-216): `panfrost_nir_lower_res_indices`,
//!    `bifrost_postprocess_nir` (bifrost_nir.c:864-1093), the sysvals,
//!    then `bifrost_compile_shader_nir` (:1268-1309) with `bi_optimize_late`
//!    (:279-397) and, per IDVS variant, `bi_compile_variant_nir`
//!    (bifrost_compile.c:4374-4400).
//!
//! A blend shader ([`blend`]) takes the driver's part only, as
//! `GENX(pan_blend_get_shader_locked)` runs it (pan_blend_cso.c:93-117):
//! `pan_preprocess_nir`, `pan_postprocess_nir` with `is_blend`, and
//! `pan_shader_compile` up to the selection.
//!
//! Each pass is called where Mesa calls it, with Mesa's options and its
//! `NIR_PASS` progress loops. A pass of the order that is not ported is a
//! guard: it checks on the shader that Mesa's pass finds nothing to do, or
//! refuses with the pass's name ([`PassError::Refused`]). No pass is
//! skipped without one of the two.
//!
//! Every pass that reports progress renumbers the defs
//! ([`Shader::index_ssa_defs`]): the reference build prints the shader
//! after each such pass (`NIR_PASS`, nir.h:5264-5296) and `nir_print_shader`
//! renumbers first (nir_print.c:3173-3178), and some passes order by the
//! def numbers (`nir_opt_vectorize_io`'s sort). A trace callback
//! ([`Trace`]) sees the shader at each of those points, with the names of
//! the passes it stands for, so a test can follow Mesa's stream pass by
//! pass.

use super::io_link::{self, TypeSize, VaryingLink};
use super::io_vs::{self, VaryingSlot};
use super::link_uniforms;
use super::link_varyings;
use super::lower_samplers::{self, Bindings};
use super::nir_builder::scalar_chase_movs;
use super::opt_sink::move_options as mv;
use super::opt_varyings;
use super::{
    deref, io_fs, lower_alu_width, lower_bit_size, lower_flrp, lower_load_const_to_scalar, lower_mediump_io,
    lower_packed_varyings, lower_phis_to_scalar, lower_tex, lower_undef_to_zero, lower_var_copies, lower_vars_to_ssa,
    metadata, mode, opt_constant_folding, opt_copy_prop, opt_copy_prop_vars, opt_cse, opt_dce, opt_dead_cf,
    opt_dead_write_vars, opt_find_array_copies, opt_idiv_const, opt_if, opt_load_store_vectorize, opt_loop,
    opt_loop_unroll, opt_move, opt_peephole_select, opt_phi_precision, opt_phi_to_bool, opt_remove_phis,
    opt_shrink_vectors, opt_sink, opt_undef, opt_vectorize, pan_lower_tex, remove_dead_variables, search, split_vars,
    AluType, Builder, CfKind, Cursor, DerefType, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader,
    Stage, TexSrcType,
};

type R<T> = Result<T, PassError>;

/// The IDVS variant of a vertex shader (`BI_IDVS_POSITION`,
/// `BI_IDVS_VARYING`, bifrost_compile.c): each is compiled from its own
/// copy of the shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Position,
    Varying,
}

/// What the caller knows of the program and the GPU.
#[derive(Clone, Copy, Debug)]
pub struct Options<'o> {
    /// `pan_arch(gpu_id)`: 10 for the Mali-G610.
    pub arch: u32,
    /// What the link does to the vertex shader's varyings.
    pub link: VaryingLink<'o>,
}

/// Called after every pass that changed the shader, with the names of the
/// Mesa passes it stands for (more than one when this port makes their
/// joint result in one step; the last is the one Mesa's stream prints the
/// shader after).
pub type Trace<'t> = Option<&'t mut dyn FnMut(&[&'static str], &mut Shader)>;

struct Run<'t, 'u> {
    trace: &'t mut Trace<'u>,
    /// `nir_shader::num_inputs`, `num_outputs`.
    counts: io_link::IoCounts,
    /// The sampler uniforms' indices the link gave
    /// ([`lower_samplers::opaque_indices`]).
    samplers: Bindings,
}

impl Run<'_, '_> {
    /// `NIR_PASS` of one ported pass.
    fn pass(&mut self, sh: &mut Shader, name: &'static str, f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        self.passes(sh, &[name], f)
    }

    /// Several Mesa passes made in one step (each a `NIR_PASS`).
    fn passes(&mut self, sh: &mut Shader, names: &[&'static str], f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        let progress = f(sh)?;
        if progress {
            sh.index_ssa_defs();
            if let Some(t) = self.trace.as_mut() {
                t(names, sh);
            }
        }
        Ok(progress)
    }

    /// A pass Mesa calls without `NIR_PASS`: no print, so no renumbering;
    /// its change shows in the next print.
    fn silent(&mut self, sh: &mut Shader, f: impl FnOnce(&mut Shader) -> R<bool>) -> R<bool> {
        f(sh)
    }

    /// A pass of the order that is not ported: `check` proves it does
    /// nothing on `sh` or refuses with its name.
    fn guard(&mut self, sh: &mut Shader, name: &'static str, check: fn(&Shader, &'static str) -> R<()>) -> R<bool> {
        check(sh, name)?;
        Ok(false)
    }
}

fn refuse<T>(pass: &'static str, shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass, shape })
}

/// The search passes (search.rs) with the pass error of the others.
fn searched(r: Result<bool, search::SearchError>) -> R<bool> {
    r.map_err(|e| match e {
        search::SearchError::Refused { pass, shape } => PassError::Refused { pass, shape },
        search::SearchError::Mali(m) => PassError::Mali(m),
    })
}

fn algebraic(sh: &mut Shader) -> R<bool> {
    searched(search::nir_opt_algebraic(sh))
}

fn algebraic_late(sh: &mut Shader) -> R<bool> {
    searched(search::nir_opt_algebraic_late(sh))
}

fn bifrost_algebraic_late(sh: &mut Shader) -> R<bool> {
    searched(search::bifrost_nir_lower_algebraic_late(sh))
}

// ---- the loops ----

/// `nir_opt_peephole_select`'s options in `gl_nir_opts`
/// (gl_nir_linker.c:91-104): first limit 8 with indirect loads and
/// expensive ALU allowed, then limit 0 with discards allowed.
const GL_PEEPHOLE_SELECT: opt_peephole_select::Options =
    opt_peephole_select::Options { limit: 8, indirect_load_ok: true, expensive_alu_ok: true, discard_ok: false };
const GL_PEEPHOLE_SELECT_DISCARD: opt_peephole_select::Options =
    opt_peephole_select::Options { limit: 0, indirect_load_ok: false, expensive_alu_ok: false, discard_ok: true };

/// `nir_opt_peephole_select`'s options in `bi_optimize_loop`
/// (bifrost_nir.c:234-239).
const BI_PEEPHOLE_SELECT: opt_peephole_select::Options =
    opt_peephole_select::Options { limit: 64, indirect_load_ok: false, expensive_alu_ok: true, discard_ok: false };

/// `gl_nir_opts` (gl_nir_linker.c:46-130) on panfrost (`lower_to_scalar`
/// off, `max_unroll_iterations` 32, `lower_flrp16`, `lower_flrp32` and
/// `lower_flrp64`, bifrost_compile.h:83-85), from the pass `from`
/// on in its first round: 0 is the whole round, 3 starts at
/// `nir_opt_find_array_copies` (the `ssa` point).
fn gl_nir_opts(run: &mut Run, sh: &mut Shader, from: u32) -> R<()> {
    let mut first = true;
    loop {
        let mut progress = false;
        if !first || from == 0 {
            run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
            progress |= run.pass(sh, "nir_remove_dead_variables", |sh| {
                remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
            })?;
        }
        first = false;
        progress |= run.pass(sh, "nir_opt_find_array_copies", opt_find_array_copies::opt_find_array_copies)?;
        progress |= run.pass(sh, "nir_opt_copy_prop_vars", opt_copy_prop_vars::opt_copy_prop_vars)?;
        progress |= run.pass(sh, "nir_opt_dead_write_vars", opt_dead_write_vars::opt_dead_write_vars)?;
        run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
        run.guard(sh, "nir_lower_pack", no_pack_op)?;
        progress |= run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= run.pass(sh, "nir_opt_remove_phis", opt_remove_phis::opt_remove_phis)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        if run.pass(sh, "nir_opt_loop", opt_loop::opt_loop)? {
            progress = true;
            run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
            run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        }
        progress |= run.pass(sh, "nir_opt_if", |sh| opt_if::opt_if(sh, 0))?;
        progress |= run.pass(sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        progress |= run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= run.pass(sh, "nir_opt_peephole_select", |sh| {
            opt_peephole_select::opt_peephole_select(sh, &GL_PEEPHOLE_SELECT)
        })?;
        progress |= run.pass(sh, "nir_opt_phi_precision", opt_phi_precision::opt_phi_precision)?;
        progress |= run.pass(sh, "nir_opt_algebraic", algebraic)?;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.pass(sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
        progress |= run.pass(sh, "nir_opt_peephole_select", |sh| {
            opt_peephole_select::opt_peephole_select(sh, &GL_PEEPHOLE_SELECT_DISCARD)
        })?;
        progress |= run.pass(sh, "nir_opt_loop_unroll", opt_loop_unroll::opt_loop_unroll)?;
        if !progress {
            break;
        }
    }
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    Ok(())
}

/// `bi_optimize_loop` (bifrost_nir.c:202-276) for v10, with or without
/// `nir_opt_find_array_copies` (`allow_copies`).
fn bi_optimize_loop(run: &mut Run, sh: &mut Shader, allow_copies: bool) -> R<()> {
    loop {
        let mut progress = false;
        progress |= run.pass(sh, "nir_split_array_vars", |sh| split_vars::split_array_vars(sh, mode::FUNCTION_TEMP))?;
        progress |=
            run.pass(sh, "nir_shrink_vec_array_vars", |sh| split_vars::shrink_vec_array_vars(sh, mode::FUNCTION_TEMP))?;
        progress |= run.pass(sh, "nir_opt_deref", deref::opt_deref)?;
        progress |= run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
        progress |= run.guard(sh, "nir_lower_wrmasks", contiguous_write_masks)?;
        if allow_copies {
            progress |= run.pass(sh, "nir_opt_find_array_copies", opt_find_array_copies::opt_find_array_copies)?;
        }
        progress |= run.pass(sh, "nir_opt_copy_prop_vars", opt_copy_prop_vars::opt_copy_prop_vars)?;
        progress |= run.pass(sh, "nir_opt_dead_write_vars", opt_dead_write_vars::opt_dead_write_vars)?;
        progress |= run.guard(sh, "nir_opt_combine_stores", vars_written_once)?;
        progress |= run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
        progress |= run.pass(sh, "nir_opt_vectorize", opt_vectorize::opt_vectorize)?;
        progress |= run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= run.pass(sh, "nir_opt_peephole_select", |sh| {
            opt_peephole_select::opt_peephole_select(sh, &BI_PEEPHOLE_SELECT)
        })?;
        progress |= run.pass(sh, "nir_opt_idiv_const", |sh| opt_idiv_const::opt_idiv_const(sh, 8))?;
        progress |= run.pass(sh, "nir_opt_algebraic", algebraic)?;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.pass(sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        if run.pass(sh, "nir_opt_loop", opt_loop::opt_loop)? {
            progress = true;
            run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
            run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        }
        progress |= run.pass(sh, "nir_opt_if", |sh| {
            opt_if::opt_if(sh, opt_if::OPTIMIZE_PHI_TRUE_FALSE | opt_if::AVOID_64BIT_PHIS)
        })?;
        progress |= run.pass(sh, "nir_opt_phi_to_bool", opt_phi_to_bool::opt_phi_to_bool)?;
        progress |= run.pass(sh, "nir_opt_loop_unroll", opt_loop_unroll::opt_loop_unroll)?;
        progress |= run.pass(sh, "nir_opt_remove_phis", opt_remove_phis::opt_remove_phis)?;
        progress |= run.pass(sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
        if !progress {
            break;
        }
    }
    run.pass(sh, "nir_lower_undef_to_zero", lower_undef_to_zero::lower_undef_to_zero)?;
    run.pass(sh, "nir_remove_dead_variables", |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP)
    })?;
    Ok(())
}

/// The late loop of `bi_optimize_late` (bifrost_nir.c:335-344, :363-371):
/// true when `nir_opt_algebraic_late` progressed in its first round.
fn late_algebraic_round(run: &mut Run, sh: &mut Shader) -> R<bool> {
    let p = run.pass(sh, "nir_opt_algebraic_late", algebraic_late)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
    Ok(p)
}

// ---- the link of the two stages ----

/// The vertex shader `vs`, at the `ssa` point, through its link up to
/// `nir_opt_varyings` ([`vertex`]'s first part, no trace). A caller
/// learns from it whether the vertex shader is refused before the link.
pub fn vertex_at_link(vs: &mut Shader, link: &VaryingLink) -> R<()> {
    let mut trace: Trace = None;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if vs.stage != Stage::Vertex {
        return refuse("pipeline::vertex_at_link", "a fragment shader");
    }
    reachable_only(vs)?;
    vs_link_head(&mut run, vs, link)
}

/// The link's first `gl_nir_opts` on a shader at the `ssa` point, with a
/// trace: what the link of either stage runs first ([`vs_link_head`],
/// [`fs_link_head`]), for a test that follows Mesa's print stream through
/// the loop passes.
#[cfg(test)]
pub fn link_opts(sh: &mut Shader, trace: Trace) -> R<()> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    reachable_only(sh)?;
    gl_nir_opts(&mut run, sh, 3)
}

/// The fragment shader `fs`, at the `ssa` point, through its link up to
/// `nir_opt_varyings` ([`fragment`]'s first part, no trace).
pub fn fragment_at_link(fs: &mut Shader, link: &VaryingLink) -> R<()> {
    let mut trace: Trace = None;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if fs.stage != Stage::Fragment {
        return refuse("pipeline::fragment_at_link", "a vertex shader");
    }
    reachable_only(fs)?;
    fs_link_head(&mut run, fs, link)
}

/// `optimize_varyings` (nir_opt_varyings.c:6145-6162) of the two shaders,
/// each through its link up to `nir_opt_varyings`: the pass
/// ([`opt_varyings::opt_varyings`], no `NIR_PASS` of its own), whose
/// clean-up loop on the fragment shader prints in its stream
/// (:6043-6061), then `gl_nir_opts` on each shader it changed (the
/// caller's tails).
fn link_stages(vs: &mut Shader, frun: &mut Run, fs: &mut Shader) -> R<opt_varyings::Progress> {
    opt_varyings::opt_varyings(vs, fs, &mut |fs| loop {
        let mut progress = false;
        progress |= frun.pass(fs, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= frun.pass(fs, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= frun.pass(fs, "nir_opt_algebraic", algebraic)?;
        progress |= frun.pass(fs, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        if !progress {
            return Ok(());
        }
    })
}

// ---- the vertex shader ----

/// The vertex shader `sh`, at the `ssa` point, through Mesa's passes to
/// the NIR the selection of `variant` takes (`snir::select::vs_variant`).
/// `fs` is the program's fragment shader at its `ssa` point, which the
/// link's `nir_opt_varyings` reads and changes (`None`, or refused before
/// the link: not known, and a generic varying is refused). Both are consumed: the IDVS variants are
/// compiled from two copies, so the caller runs this once per variant,
/// on fresh translations each time (the passes are deterministic, so both
/// runs reach the same shader before the copy).
pub fn vertex(sh: &mut Shader, fs: Option<&mut Shader>, variant: Variant, opts: &Options, trace: Trace) -> R<()> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Vertex {
        return refuse("pipeline::vertex", "a fragment shader");
    }
    reachable_only(sh)?;
    vs_link_head(&mut run, sh, &opts.link)?;
    /* the fragment shader up to the link; a vertex shader with no generic
     * varying links alike with any fragment shader (opt_varyings_alone),
     * so only then does a fragment shader refused before the link not
     * matter */
    let fs = fs.and_then(|fs| fragment_at_link(fs, &opts.link).is_ok().then_some(fs));
    match fs {
        Some(fs) => {
            let mut none: Trace = None;
            let mut frun = Run { trace: &mut none, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
            /* nir_opt_varyings is no NIR_PASS (as run.silent) */
            let progress = link_stages(sh, &mut frun, fs)?;
            vs_link_tail(&mut run, sh, progress.producer)?;
            /* the fragment shader's references after its own link; its
             * refusal there leaves them not known */
            let other = match fs_link_tail(&mut frun, fs, progress.consumer) {
                Ok(()) => Some(link_uniforms::add_var_use_shader(fs)?),
                Err(_) => None,
            };
            link_uniforms_sizes(&mut run, sh, other.as_ref().map(|u| u.as_slice()))?;
        }
        None => {
            let progress = run.silent(sh, |sh| Ok(opt_varyings::opt_varyings_alone(sh)?.producer))?;
            vs_link_tail(&mut run, sh, progress)?;
            link_uniforms_sizes(&mut run, sh, None)?;
        }
    }
    vs_state_tracker(&mut run, sh)?;
    let layout = vs_driver_create(&mut run, sh)?;
    vs_compile(&mut run, sh, opts, &layout[..], variant)
}

/// A blend shader as `GENX(pan_blend_create_shader)` builds it
/// (`blend_nir::build_snir`), through the passes
/// `GENX(pan_blend_get_shader_locked)` runs on it (pan_blend_cso.c:93-117):
/// `pan_preprocess_nir`, `pan_postprocess_nir` with `inputs.is_blend` and
/// no varying layout, and `pan_shader_compile` up to the selection (one
/// variant, `BI_IDVS_NONE`), on v10. The NIR left is what
/// `blend::shader_snir` selects.
pub fn blend(sh: &mut Shader, trace: Trace) -> R<()> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::blend", "a vertex shader");
    }
    reachable_only(sh)?;
    let run = &mut run;

    /* pan_preprocess_nir (pan_compiler.c:111-130): bifrost_preprocess_nir
     * (bifrost_nir.c:400-432), then nir_lower_tex */
    run.guard(sh, "nir_split_var_copies", no_copy_deref)?;
    run.guard(sh, "nir_lower_terminate_to_demote", not_in_the_table)?;
    run.guard(sh, "nir_lower_halt_to_return", no_halt)?;
    run.pass(sh, "nir_lower_returns", lower_returns)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    run.pass(sh, "nir_lower_tex", |sh| lower_tex::lower_tex(sh, &lower_tex::Options::PAN))?;

    /* pan_postprocess_nir: bifrost_postprocess_nir (bifrost_nir.c:864-1093)
     * on a fragment shader, inputs.is_blend, no varying layout (so no
     * pan_nir_resize_varying_io) */
    run.guard(sh, "pan_nir_lower_image_64bit", not_in_the_table)?;
    run.guard(sh, "nir_lower_image_atomics_to_global", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_buf_image_access", not_in_the_table)?;
    let move_all = mv::CONST_UNDEF | mv::LOAD_UBO | mv::COMPARISONS | mv::COPIES | mv::LOAD_SSBO;
    run.pass(sh, "nir_opt_sink", |sh| opt_sink::opt_sink(sh, move_all))?;
    run.pass(sh, "nir_opt_move", |sh| opt_move::opt_move(sh, move_all))?;
    run.guard(sh, "nir_lower_is_helper_invocation", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_helper_invocation", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_sample_pos", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_noperspective_fs", no_noperspective_load)?;
    run.guard(sh, "nir_lower_frag_coord_to_pixel_coord", no_frag_coord)?;
    run.guard(sh, "pan_nir_lower_var_special_pan", not_in_the_table)?;
    /* bi_fp32_varying_mask: a blend shader has no input */
    run.pass(sh, "nir_lower_mediump_io", |sh| {
        lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !0)
    })?;
    run.guard(sh, "bifrost_nir_lower_load_output", not_in_the_table)?;
    /* pan_varying_collect_formats reads the inputs and outputs: none; with
     * is_blend no pan_nir_lower_fs_inputs */
    run.pass(sh, "pan_nir_lower_fs_outputs", |sh| io_fs::pan_nir_lower_fs_outputs(sh, false))?;
    /* a blend shader is compiled on v10 */
    postprocess_tail(run, sh, 10)?;

    /* pan_shader_compile (pan_compiler.c:325-341) */
    run.guard(sh, "nir_inline_sysval", not_in_the_table)?;
    /* bifrost_compile_shader_nir (bifrost_nir.c:1268-1309) */
    bi_optimize_late(run, sh)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Bifrost)
    })?;
    run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    /* bi_compile_variant_nir with BI_IDVS_NONE: no specialisation */
    Ok(())
}

/// The link up to `nir_opt_varyings`: `gl_nir_link_varyings` from its
/// `gl_nir_opts` on (gl_nir_link_varyings.c:4175-4331), with
/// `gl_nir_lower_optimize_varyings` (gl_nir_linker.c:1478-1525) to the
/// scalar outputs that `nir_opt_varyings_bulk` makes and optimizes
/// (nir_opt_varyings.c:6191-6215).
fn vs_link_head(run: &mut Run, sh: &mut Shader, link: &VaryingLink) -> R<()> {
    gl_nir_opts(run, sh, 3)?;
    /* nir_link_varying_precision (:4180), no NIR_PASS */
    if io_link::link_varying_precision(sh, link).is_none() {
        return refuse("nir_link_varying_precision", "the fragment shader's input precisions are not known");
    }
    /* remove_unused_shader_inputs_and_outputs (:4212-4216) */
    run.silent(sh, |sh| {
        link_varyings::remove_unused_shader_inputs_and_outputs(sh, io_link::lower_global_vars_to_local)
    })?;
    /* not separable: the first stage's unused inputs (:4224-4225) */
    run.pass(sh, "nir_remove_dead_variables", |sh| remove_dead_variables::remove_dead_variables(sh, mode::SHADER_IN))?;
    final_places(run, sh, link.places)?;

    /* nir_lower_io_passes(nir, true), nir_lower_io.c:1418-1517 */
    run.silent(sh, |sh| io_link::sort_variables_by_location(sh, mode::SHADER_OUT))?;
    run.passes(
        sh,
        &["nir_lower_io_vars_to_temporaries", "nir_split_var_copies", "nir_lower_var_copies"],
        io_vs::lower_outputs_to_temporaries,
    )?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    run.pass(sh, "nir_lower_io", |sh| io_link::lower_io(sh, TypeSize::Vec4))?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.guard(sh, "nir_lower_io_indirect_loads", constant_io_offsets)?;
    run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    run.pass(sh, "nir_remove_dead_variables", |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP)
    })?;
    run.pass(sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* nir_opt_varyings_bulk with the fragment shader (:6191-6270) */
    run.pass(sh, "nir_lower_io_to_scalar", |sh| io_link::lower_io_to_scalar(sh, mode::SHADER_OUT))?;
    gl_nir_opts(run, sh, 0)
}

/// The link after `nir_opt_varyings` changed the vertex shader or not
/// (`progress`): `optimize_varyings`' `gl_nir_opts` (:6155-6156), the
/// final clean-ups of `nir_opt_varyings_bulk` (:6247-6262), then
/// `gl_nir_link_glsl`'s removal of the unused uniforms
/// (gl_nir_linker.c:4146-4152).
fn vs_link_tail(run: &mut Run, sh: &mut Shader, progress: bool) -> R<()> {
    if progress {
        gl_nir_opts(run, sh, 0)?;
    }
    run.pass(sh, "nir_opt_vectorize_io", |sh| io_link::opt_vectorize_io(sh, mode::SHADER_OUT))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* gl_nir_link_glsl (gl_nir_linker.c:4141-4144, no NIR_PASS) */
    run.guard(sh, "nir_lower_const_arrays_to_uniforms", no_constant_local_array)?;
    /* gl_nir_link_glsl: the unused uniforms (gl_nir_linker.c:4146-4152,
     * no NIR_PASS) */
    run.silent(sh, |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::UNIFORM | mode::MEM_UBO | mode::SYSTEM_VALUE)
    })?;
    Ok(())
}

/// The final places of the stage's varyings: `assign_final_varying_locations`
/// (gl_nir_link_varyings.c:4299-4303, after the unused varyings are gone)
/// with `gl_nir_lower_packed_varyings` and `nir_lower_pack` on the stage
/// after it (:3895-3912), none a `NIR_PASS`
/// ([`link_varyings::assign_final_varying_locations`],
/// [`lower_packed_varyings::gl_nir_lower_packed_varyings`]). Without
/// `places` the first refuses a varying, so the packing has none to do.
fn final_places(run: &mut Run, sh: &mut Shader, places: Option<&[link_varyings::Place]>) -> R<()> {
    run.silent(sh, |sh| link_varyings::assign_final_varying_locations(sh, places))?;
    if let Some(places) = places {
        run.silent(sh, |sh| lower_packed_varyings::gl_nir_lower_packed_varyings(sh, places))?;
    }
    /* gl_nir_lower_packed_varyings.c:1048-1049 */
    run.silent(sh, io_link::lower_global_vars_to_local)?;
    run.guard(sh, "nir_lower_pack", no_pack_op)?;
    Ok(())
}

/// The state tracker: `st_link_glsl_to_nir` (st_glsl_to_nir.cpp:516-569),
/// `st_glsl_to_nir_post_opts` (:236-366), `st_finalize_nir` (:723-760)
/// and the variant's IO (st_program.c:862-874).
fn vs_state_tracker(run: &mut Run, sh: &mut Shader) -> R<()> {
    run.pass(sh, "nir_remove_dead_variables", |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::SHADER_IN | mode::SHADER_OUT)
    })?;
    run.guard(sh, "gl_nir_lower_buffers", no_deref_left_but_uniform)?;
    /* st_nir_lower_wpos_ytransform (st_glsl_to_nir.cpp:393-436) acts on a
     * fragment shader only */
    run.guard(sh, "st_nir_lower_wpos_ytransform", no_wpos_ytransform_trigger)?;
    run.pass(sh, "nir_lower_system_values", super::lower_system_values::lower_system_values)?;
    /* nir_lower_compute_system_values returns at once on a stage without
     * workgroups (nir_lower_system_values.c:815-816) */
    run.guard(sh, "gl_nir_lower_atomics", not_in_the_table)?;
    /* the 64-bit lowering (:270-330): no 64-bit value yet */
    run.guard(sh, "nir_lower_alu_to_scalar", no_64bit_value)?;
    let revectorize = run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Default)
    })?;
    run.guard(sh, "nir_lower_frexp", no_64bit_value)?;
    run.guard(sh, "nir_lower_doubles", no_64bit_value)?;
    run.guard(sh, "nir_lower_int64", no_64bit_value)?;
    /* :329-333: panfrost sets vectorize_vec2_16bit (bifrost_compile.h:127),
     * so no nir_opt_vectorize; gl_nir_opts after a scalarized phi */
    if revectorize {
        gl_nir_opts(run, sh, 0)?;
    }
    run.silent(sh, |sh| remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP))?;
    run.guard(sh, "nir_lower_atomics_to_ssbo", not_in_the_table)?;
    run.guard(sh, "nir_opt_intrinsics", not_in_the_table)?;
    /* st_finalize_nir in the variant (st_program.c:854) */
    run.pass(sh, "nir_lower_tex", |sh| lower_tex::lower_tex(sh, &lower_tex::Options::ST))?;
    let (io, ubo) = io_link::lower_uniforms(sh)?;
    if io {
        run.passes(sh, &["nir_lower_io", "nir_lower_uniforms_to_ubo"], |_| Ok(ubo))?;
    }
    let samplers = run.samplers;
    run.pass(sh, "gl_nir_lower_samplers", |sh| lower_samplers::gl_nir_lower_samplers(sh, &samplers))?;
    /* panfrost has no nir_images_as_deref (pan_screen.c:869) */
    run.guard(sh, "gl_nir_lower_images", not_in_the_table)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    let mut counts = run.counts;
    run.pass(sh, "nir_unlower_io_to_vars", |sh| io_link::unlower_io_to_vars(sh, &mut counts))?;
    run.counts = counts;
    gl_nir_opts(run, sh, 0)
}

/// The driver at create time (pan_shader.c:550-591): `pan_preprocess_nir`
/// and the IO lowering; returns the vertex varying layout
/// (`pan_build_varying_layout_compact`).
fn vs_driver_create(run: &mut Run, sh: &mut Shader) -> R<[Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS]> {
    /* bifrost_preprocess_nir (bifrost_nir.c:400-432) */
    run.guard(sh, "nir_split_var_copies", no_copy_deref)?;
    run.guard(sh, "nir_lower_halt_to_return", no_halt)?;
    run.pass(sh, "nir_lower_returns", lower_returns)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    /* pan_preprocess_nir's nir_lower_tex (pan_compiler.c:118-129) */
    run.pass(sh, "nir_lower_tex", |sh| lower_tex::lower_tex(sh, &lower_tex::Options::PAN))?;
    run.guard(sh, "nir_lower_indirect_derefs_to_if_else_trees", no_array_deref)?;
    run.pass(sh, "nir_lower_io", |sh| io_link::lower_io(sh, TypeSize::Glsl))?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    /* pan_varying_collect_formats, pan_build_varying_layout_compact
     * (pan_shader.c:583-591) */
    varying_layout(sh)
}

/// The driver at compile time on the vertex shader, to the given variant.
fn vs_compile(
    run: &mut Run,
    sh: &mut Shader,
    opts: &Options,
    layout: &[Option<VaryingSlot>],
    variant: Variant,
) -> R<()> {
    /* panfrost_shader_compile clones the shader (pan_shader.c:105) */
    sh.clone_uses_order();
    run.pass(sh, "panfrost_nir_lower_res_indices", lower_res_indices)?;

    postprocess_head(run, sh, layout)?;
    run.pass(sh, "nir_lower_viewport_transform", io_vs::lower_viewport_transform)?;
    run.pass(sh, "nir_lower_point_size", |sh| io_vs::lower_point_size(sh, 1.0, 0.0))?;
    /* bi_should_idvs: IDVS on v10 for a shader that writes a position */
    run.guard(sh, "bifrost_nir_lower_vs_atomics", not_in_the_table)?;
    run.pass(sh, "pan_nir_lower_noperspective_vs", lower_noperspective_vs)?;
    run.pass(sh, "pan_nir_lower_vs_outputs", |sh| {
        let any = has_intrinsic(sh, NirIntrinsic::StoreOutput);
        io_vs::lower_vs_outputs(sh, opts.arch, layout, true)?;
        Ok(any)
    })?;
    postprocess_tail(run, sh, opts.arch)?;

    /* panfrost_shader_compile after pan_postprocess_nir (pan_shader.c:
     * 184-194): key->vs.noperspective_varyings is 0 */
    run.pass(sh, "nir_inline_sysval", |sh| inline_sysval(sh, Sysval::NoperspectiveVaryings, 0))?;
    vs_lower_sysvals(run, sh)?;

    /* bifrost_compile_shader_nir (bifrost_nir.c:1268-1309) */
    bi_optimize_late(run, sh)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Bifrost)
    })?;
    run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;

    /* bi_compile_variant_nir (bifrost_compile.c:4374-4400): the position
     * variant is a clone (offset 0), the varying variant the shader itself */
    if variant == Variant::Position {
        sh.clone_uses_order();
    }
    const POSITION_BIT: u64 = 1 << 0;
    const ATTRIB_BIT: u64 = 1 << 1;
    const VARY_BIT: u64 = 1 << 2;
    let outputs = if variant == Variant::Position { POSITION_BIT | ATTRIB_BIT } else { VARY_BIT };
    run.pass(sh, "nir_inline_sysval", |sh| inline_sysval(sh, Sysval::ShaderOutput, outputs))?;
    loop {
        let mut progress = false;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= run.pass(sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        progress |= run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
        if !progress {
            break;
        }
    }
    Ok(())
}

/// `bifrost_postprocess_nir` (bifrost_nir.c:864-1093) up to the stage's
/// own passes: the image passes, the code motion, the varying sizes.
fn postprocess_head(run: &mut Run, sh: &mut Shader, layout: &[Option<VaryingSlot>]) -> R<()> {
    run.guard(sh, "pan_nir_lower_image_64bit", not_in_the_table)?;
    run.guard(sh, "nir_lower_image_atomics_to_global", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_buf_image_access", not_in_the_table)?;
    let move_all = mv::CONST_UNDEF | mv::LOAD_UBO | mv::COMPARISONS | mv::COPIES | mv::LOAD_SSBO;
    run.pass(sh, "nir_opt_sink", |sh| opt_sink::opt_sink(sh, move_all))?;
    run.pass(sh, "nir_opt_move", |sh| opt_move::opt_move(sh, move_all))?;
    run.pass(sh, "pan_nir_resize_varying_io", |sh| resize_varying_io(sh, layout))?;
    Ok(())
}

/// `bifrost_postprocess_nir` after the stage's own passes
/// (bifrost_nir.c:957-1093): textures, locals, memory access sizes, the
/// integer and bit-size lowering, then `bi_optimize_loop`. `arch` is
/// `pan_arch(gpu_id)`.
fn postprocess_tail(run: &mut Run, sh: &mut Shader, arch: u32) -> R<()> {
    run.pass(sh, "pan_nir_lower_tex", |sh| pan_lower_tex::pan_nir_lower_tex(sh, arch))?;
    run.guard(sh, "pan_nir_lower_image", not_in_the_table)?;
    run.guard(sh, "nir_lower_scratch_to_var", not_in_the_table)?;
    if has_local_variables(sh) {
        run.guard(sh, "nir_lower_indirect_derefs_to_if_else_trees", no_array_deref)?;
        run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
        run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        run.pass(sh, "nir_remove_dead_variables", |sh| {
            remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP)
        })?;
        run.guard(sh, "nir_lower_vars_to_explicit_types", no_local_variables)?;
        run.guard(sh, "nir_lower_explicit_io", no_local_variables)?;
    }
    run.pass(sh, "nir_lower_mem_access_bit_sizes", io_vs::lower_mem_access_bit_sizes)?;
    run.guard(sh, "nir_lower_ssbo", not_in_the_table)?;
    run.guard(sh, "nir_lower_subgroups", not_in_the_table)?;
    run.guard(sh, "nir_shader_intrinsics_pass", not_in_the_table)?;
    run.pass(sh, "nir_opt_idiv_const", |sh| opt_idiv_const::opt_idiv_const(sh, 8))?;
    run.guard(sh, "nir_lower_64bit_phis", no_wide_phi)?;
    run.guard(sh, "nir_lower_int64", int64_native)?;
    run.guard(sh, "nir_lower_idiv", no_int_division)?;
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
    run.pass(sh, "nir_lower_bit_size", lower_bit_size::lower_bit_size)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Bifrost)
    })?;
    bi_optimize_loop(run, sh, false)
}

/// `panfrost_nir_lower_sysvals` (pan_nir_lower_sysvals.c:223-268): its
/// clean-up loop, then the sysval loads become UBO 1 loads.
fn vs_lower_sysvals(run: &mut Run, sh: &mut Shader) -> R<()> {
    let mut sysvals = io_vs::Sysvals { sysvals: [0; io_vs::MAX_SYSVAL_COUNT], count: 0 };
    let mut changed = false;
    loop {
        let mut progress = false;
        progress |= run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        changed |= progress;
        if !progress {
            break;
        }
    }
    let lowered = run.silent(sh, |sh| io_vs::lower_sysvals(sh, &mut sysvals))?;
    run.passes(sh, &["panfrost_nir_lower_sysvals"], |_| Ok(changed || lowered))?;
    Ok(())
}

/// `bi_optimize_late` (bifrost_nir.c:279-397) for v10.
fn bi_optimize_late(run: &mut Run, sh: &mut Shader) -> R<()> {
    run.guard(sh, "nir_opt_shrink_stores", full_store_masks)?;
    bi_optimize_loop(run, sh, false)?;
    run.pass(sh, "nir_opt_shrink_vectors", opt_shrink_vectors::opt_shrink_vectors)?;
    run.pass(sh, "nir_opt_load_store_vectorize", opt_load_store_vectorize::opt_load_store_vectorize)?;
    run.pass(sh, "pan_nir_fuse_io_cvt", fuse_io_cvt)?;
    while run.pass(sh, "nir_opt_algebraic", algebraic)? {}
    run.guard(sh, "nir_lower_int64", int64_native)?;
    run.pass(sh, "nir_lower_bit_size", lower_bit_size::lower_bit_size)?;
    let mut late = true;
    while late {
        late = late_algebraic_round(run, sh)?;
    }
    run.pass(sh, "pan_nir_lower_bool_to_bitsize", lower_bool_to_bitsize)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_opt_vectorize", opt_vectorize::opt_vectorize)?;
    let mut late = false;
    while run.pass(sh, "bifrost_nir_lower_algebraic_late", bifrost_algebraic_late)? {
        late = true;
    }
    while late {
        late = late_algebraic_round(run, sh)?;
    }
    let move_all = mv::CONST_UNDEF
        | mv::LOAD_UBO
        | mv::LOAD_INPUT
        | mv::LOAD_FRAG_COORD
        | mv::COMPARISONS
        | mv::COPIES
        | mv::LOAD_SSBO;
    run.pass(sh, "nir_opt_sink", |sh| opt_sink::opt_sink(sh, move_all))?;
    run.pass(sh, "nir_opt_move", |sh| opt_move::opt_move(sh, move_all))?;
    /* bi_lower_divergent_indirects: no indirect IO (any_indirects false) */
    Ok(())
}

// ---- the fragment shader ----

/// What the caller knows of the program and the GPU, for the fragment
/// shader.
#[derive(Clone, Copy, Debug)]
pub struct FragmentOptions<'o> {
    /// `pan_arch(gpu_id)`: 10 for the Mali-G610.
    pub arch: u32,
    /// What the link knows of the vertex shader.
    pub link: VaryingLink<'o>,
    /// `key->fs.nr_cbufs_for_fragcolor`: the framebuffer's colour buffers
    /// when the shader writes gl_FragColor (pan_shader.c:139-142).
    pub nr_cbufs_for_fragcolor: u32,
}

/// The fragment shader `sh`, at the `ssa` point, through Mesa's passes to
/// the NIR the fragment selection takes (`snir::select::fs_variant`), and
/// the shader info that selection reads with it (`outputs_written`,
/// `num_outputs`, as `nir_lower_fragcolor` left them; the reference
/// build's print at selection shows the same header).
///
/// Mesa 26.2.1's order for the fragment shader of an ES 2 program on
/// panfrost (v10), read from the source and checked against the
/// drm-shim's `NIR_DEBUG=print_fs` stream:
///
/// 1. the link (gl_nir_link_varyings.c:4175-4331): the rest of its first
///    `gl_nir_opts`, `nir_link_varying_precision` (:4180),
///    `remove_unused_shader_inputs_and_outputs` (:4212-4216), the last
///    stage's unused outputs (:4227), `nir_lower_io_passes`
///    (nir_lower_io.c:1418-1517) and the consumer's side of
///    `nir_opt_varyings_bulk` (nir_opt_varyings.c:6191-6270:
///    `nir_opt_move_to_top`, scalar inputs, `gl_nir_opts`,
///    `nir_opt_varyings`, `nir_opt_vectorize_io`, the bases);
/// 2. the state tracker as for the vertex shader, with
///    `st_nir_lower_wpos_ytransform` (st_glsl_to_nir.cpp:554);
/// 3. the driver at create time (pan_shader.c:555-578): `nir_lower_fragcolor`,
///    `pan_preprocess_nir`, `nir_lower_io`;
/// 4. the driver at compile time (pan_shader.c:96-216):
///    `panfrost_nir_remove_fragcolor_stores`, `lower_sample_mask_writes`,
///    `panfrost_nir_lower_res_indices`, `bifrost_postprocess_nir`'s
///    fragment branch (bifrost_nir.c:902-941: helper invocations,
///    `nir_lower_mediump_io`, the inputs and outputs), the sysvals,
///    `pan_shader_compile`'s `nir_inline_sysval` (pan_compiler.c:330) and
///    `bifrost_compile_shader_nir` (bifrost_nir.c:1268-1309) with no IDVS
///    variant.
///
/// `vs` is the program's vertex shader at its `ssa` point: the link's
/// `nir_opt_varyings` reads and changes it, and its varying layout at
/// create time (`pan_build_varying_layout_compact`, pan_shader.c:583-591)
/// is what the fragment shader loads from. `None`: not known, and a
/// varying is refused. Both are consumed.
pub fn fragment(sh: &mut Shader, vs: Option<&mut Shader>, opts: &FragmentOptions, trace: Trace) -> R<io_fs::FsInfo> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::fragment", "a vertex shader");
    }
    reachable_only(sh)?;
    fs_link_head(&mut run, sh, &opts.link)?;
    let layout = match vs {
        Some(vs) => {
            let mut none: Trace = None;
            let mut vrun = Run { trace: &mut none, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
            if vs.stage != Stage::Vertex {
                return refuse("pipeline::fragment", "a vertex shader that is not one");
            }
            reachable_only(vs)?;
            vs_link_head(&mut vrun, vs, &opts.link)?;
            let p = link_stages(vs, &mut run, sh)?;
            vs_link_tail(&mut vrun, vs, p.producer)?;
            fs_link_tail(&mut run, sh, p.consumer)?;
            let other = link_uniforms::add_var_use_shader(vs)?;
            link_uniforms_sizes(&mut run, sh, Some(other.as_slice()))?;
            vs_state_tracker(&mut vrun, vs)?;
            Some(vs_driver_create(&mut vrun, vs)?)
        }
        None => {
            if has_intrinsic(sh, NirIntrinsic::LoadInterpolatedInput) || has_intrinsic(sh, NirIntrinsic::LoadInput) {
                return refuse("nir_opt_varyings", "the vertex shader is not known");
            }
            fs_link_tail(&mut run, sh, false)?;
            link_uniforms_sizes(&mut run, sh, None)?;
            None
        }
    };
    vs_state_tracker(&mut run, sh)?;
    let info = fs_driver_create(&mut run, sh)?;
    fs_compile(&mut run, sh, opts, layout.as_ref().map(|l| &l[..]))?;
    Ok(info)
}

/// The link on the fragment shader up to `nir_opt_varyings`:
/// `gl_nir_link_varyings` from its `gl_nir_opts` on, then its side of
/// `nir_opt_varyings_bulk` up to the pass (as [`vs_link_head`]).
fn fs_link_head(run: &mut Run, sh: &mut Shader, link: &VaryingLink) -> R<()> {
    gl_nir_opts(run, sh, 3)?;
    /* nir_link_varying_precision (:4180), no NIR_PASS */
    if io_link::link_varying_precision_fs(sh, link).is_none() {
        return refuse("nir_link_varying_precision", "the vertex shader's output precisions are not known");
    }
    /* remove_unused_shader_inputs_and_outputs (:4212-4216) */
    run.silent(sh, |sh| {
        link_varyings::remove_unused_shader_inputs_and_outputs(sh, io_link::lower_global_vars_to_local)
    })?;
    /* not separable: the last stage's unused outputs (:4226-4227) */
    run.pass(sh, "nir_remove_dead_variables", |sh| remove_dead_variables::remove_dead_variables(sh, mode::SHADER_OUT))?;
    final_places(run, sh, link.places)?;

    /* nir_lower_io_passes(nir, true), nir_lower_io.c:1418-1517 */
    run.silent(sh, |sh| io_link::sort_variables_by_location(sh, mode::SHADER_IN))?;
    run.passes(
        sh,
        &["nir_lower_io_vars_to_temporaries", "nir_split_var_copies", "nir_lower_var_copies"],
        io_vs::lower_outputs_to_temporaries,
    )?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    run.pass(sh, "nir_lower_io", |sh| io_link::lower_io(sh, TypeSize::Vec4))?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.guard(sh, "nir_lower_io_indirect_loads", constant_io_offsets)?;
    run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    run.pass(sh, "nir_remove_dead_variables", |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP)
    })?;
    run.pass(sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* nir_opt_varyings_bulk with the vertex shader (:6191-6270) */
    run.guard(sh, "nir_opt_move_to_top", input_loads_in_the_start_block)?;
    run.pass(sh, "nir_lower_io_to_scalar", |sh| io_link::lower_io_to_scalar(sh, mode::SHADER_IN))?;
    gl_nir_opts(run, sh, 0)
}

/// The link on the fragment shader after `nir_opt_varyings` (as
/// [`vs_link_tail`]).
fn fs_link_tail(run: &mut Run, sh: &mut Shader, progress: bool) -> R<()> {
    if progress {
        gl_nir_opts(run, sh, 0)?;
    }
    run.pass(sh, "nir_opt_vectorize_io", |sh| io_link::opt_vectorize_io(sh, mode::SHADER_IN))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* gl_nir_link_glsl (gl_nir_linker.c:4141-4144, no NIR_PASS) */
    run.guard(sh, "nir_lower_const_arrays_to_uniforms", no_constant_local_array)?;
    /* gl_nir_link_glsl: the unused uniforms (gl_nir_linker.c:4146-4152,
     * no NIR_PASS) */
    run.silent(sh, |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::UNIFORM | mode::MEM_UBO | mode::SYSTEM_VALUE)
    })?;
    Ok(())
}

/// `gl_nir_link_uniforms` (gl_nir_linker.c:4177) as far as it changes a
/// stage: the uniform arrays' sizes (gl_nir_link_uniforms.c:1638-1661, no
/// `NIR_PASS`): the stage's references ([`link_uniforms::add_var_use_shader`])
/// and `update_array_sizes` with the other stage's (`other`, gathered
/// from it after its own link; `None`: not known). `gl_nir_link_glsl`
/// runs it once both stages are through `gl_nir_link_varyings` and the
/// removal of the unused uniforms (gl_nir_linker.c:4115-4178), so after
/// [`vs_link_tail`] and [`fs_link_tail`]. Only the stage a pipeline
/// compiles is resized: what it takes of the other one (the stores, the
/// varying layout, the references) does not depend on the other's sizes.
fn link_uniforms_sizes(run: &mut Run, sh: &mut Shader, other: Option<&[(&str, u32)]>) -> R<()> {
    let own = link_uniforms::add_var_use_shader(sh)?;
    run.silent(sh, |sh| link_uniforms::update_array_sizes(sh, &own, other))?;
    /* the samplers' units (gl_nir_link_uniforms.c:1700-1720) */
    run.samplers = lower_samplers::opaque_indices(sh)?;
    Ok(())
}

/// The driver at create time on the fragment shader (pan_shader.c:
/// 555-578): `nir_lower_fragcolor`, `pan_preprocess_nir` and the IO
/// lowering. Returns the shader info `nir_lower_fragcolor` keeps.
fn fs_driver_create(run: &mut Run, sh: &mut Shader) -> R<io_fs::FsInfo> {
    /* the shader info nir_shader_gather_info keeps (nir_gather_info.c:
     * 482-493, 920-923): a demote (glsl_to_nir's discard, panfrost's
     * discard_is_demote) sets uses_discard, a ddx or ddy (QUADGROUP) or a
     * look-up with an implicit derivative (gather_tex_info, :963-971) the
     * coarse quad helpers */
    let mut info = io_fs::FsInfo {
        outputs_written: outputs_written(sh),
        num_outputs: run.counts.num_outputs,
        uses_discard: has_intrinsic(sh, NirIntrinsic::Demote) || has_intrinsic(sh, NirIntrinsic::DemoteIf),
        needs_coarse_quad_helper_invocations: has_intrinsic(sh, NirIntrinsic::Ddx)
            || has_intrinsic(sh, NirIntrinsic::Ddy)
            || has_implicit_derivative_look_up(sh),
    };
    if info.outputs_written & (1 << io_fs::FRAG_RESULT_COLOR) != 0 {
        /* color_is_dual_source is false: 8 draw buffers */
        run.pass(sh, "nir_lower_fragcolor", |sh| io_fs::nir_lower_fragcolor(sh, 8, &mut info))?;
    }
    /* bifrost_preprocess_nir (bifrost_nir.c:400-432) */
    run.guard(sh, "nir_split_var_copies", no_copy_deref)?;
    run.guard(sh, "nir_lower_terminate_to_demote", not_in_the_table)?;
    run.guard(sh, "nir_lower_halt_to_return", no_halt)?;
    run.pass(sh, "nir_lower_returns", lower_returns)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    /* pan_preprocess_nir's nir_lower_tex (pan_compiler.c:118-129) */
    run.pass(sh, "nir_lower_tex", |sh| lower_tex::lower_tex(sh, &lower_tex::Options::PAN))?;
    run.guard(sh, "nir_lower_indirect_derefs_to_if_else_trees", no_array_deref)?;
    run.pass(sh, "nir_lower_io", |sh| io_link::lower_io(sh, TypeSize::Glsl))?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    /* pan_nir_collect_noperspective_varyings_fs (pan_shader.c:575-577)
     * reads the shader and changes nothing */
    Ok(info)
}

/// The driver at compile time on the fragment shader.
fn fs_compile(
    run: &mut Run,
    sh: &mut Shader,
    opts: &FragmentOptions,
    varying_layout: Option<&[Option<VaryingSlot>]>,
) -> R<()> {
    /* panfrost_shader_compile clones the shader (pan_shader.c:105) */
    sh.clone_uses_order();
    if opts.nr_cbufs_for_fragcolor != 0 {
        run.pass(sh, "panfrost_nir_remove_fragcolor_stores", |sh| {
            io_fs::panfrost_nir_remove_fragcolor_stores(sh, opts.nr_cbufs_for_fragcolor)
        })?;
    }
    /* key->fs.sprite_coord_enable (nir_lower_texcoord_replace_late) acts
     * on gl_PointCoord; clip planes and line smoothing are not ES 2 state */
    run.guard(sh, "nir_lower_texcoord_replace_late", no_builtin_input)?;
    /* lower_sample_mask_writes (pan_shader.c:66-91) */
    run.guard(sh, "nir_shader_intrinsics_pass", no_sample_mask_store)?;
    run.pass(sh, "panfrost_nir_lower_res_indices", lower_res_indices)?;

    let layout = match varying_layout {
        Some(l) => l,
        None if has_intrinsic(sh, NirIntrinsic::LoadInterpolatedInput) => {
            return refuse("pan_nir_resize_varying_io", "the vertex shader's varying layout is not known")
        }
        None => &[],
    };
    postprocess_head(run, sh, layout)?;
    /* bifrost_postprocess_nir's fragment branch (bifrost_nir.c:902-941) */
    run.guard(sh, "nir_lower_is_helper_invocation", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_helper_invocation", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_sample_pos", not_in_the_table)?;
    run.guard(sh, "pan_nir_lower_noperspective_fs", no_noperspective_load)?;
    run.guard(sh, "nir_lower_frag_coord_to_pixel_coord", no_frag_coord)?;
    run.guard(sh, "pan_nir_lower_var_special_pan", not_in_the_table)?;
    /* bi_fp32_varying_mask: the flat inputs (none here) and the texture
     * coordinates stay 32-bit */
    let fp32 = texcoord_varyings(sh);
    run.pass(sh, "nir_lower_mediump_io", |sh| {
        lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !fp32)
    })?;
    run.guard(sh, "bifrost_nir_lower_load_output", not_in_the_table)?;
    /* pan_varying_collect_formats (bifrost_nir.c:920-924): see
     * io_fs::pan_nir_lower_fs_inputs */
    run.pass(sh, "pan_nir_lower_fs_inputs", |sh| io_fs::pan_nir_lower_fs_inputs(sh, opts.arch, Some(layout)))?;
    run.pass(sh, "pan_nir_lower_fs_outputs", |sh| io_fs::pan_nir_lower_fs_outputs(sh, false))?;
    postprocess_tail(run, sh, opts.arch)?;

    /* panfrost_shader_compile after pan_postprocess_nir (pan_shader.c:
     * 184-194) */
    vs_lower_sysvals(run, sh)?;
    /* pan_shader_compile (pan_compiler.c:330): no printf here */
    run.guard(sh, "nir_inline_sysval", not_in_the_table)?;

    /* bifrost_compile_shader_nir (bifrost_nir.c:1268-1309); no IDVS */
    bi_optimize_late(run, sh)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Bifrost)
    })?;
    run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    Ok(())
}

/// `info.outputs_written` as `nir_shader_gather_info` finds it before
/// `nir_lower_fragcolor`: a bit `FRAG_RESULT_*` per output a store
/// reaches (a `store_deref` of its variable, IO is variables again).
fn outputs_written(sh: &Shader) -> u64 {
    let mut written = 0u64;
    let _ = each(sh, &mut |i| {
        if let Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } = sh.instr(i).kind {
            if let Kind::Deref(dr) = sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, 0)))).kind {
                let v = sh.var(dr.var);
                if v.mode == mode::SHADER_OUT && (0..64).contains(&v.location) {
                    written |= 1 << v.location;
                }
            }
        }
        Ok(())
    });
    written
}

// ---- passes ported here (until they have files of their own) ----

/// The sysvals `nir_inline_sysval` is called with on a vertex shader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sysval {
    NoperspectiveVaryings,
    ShaderOutput,
}

/// `nir_inline_sysval` (nir_inline_sysval.c:13-31): every load of the
/// sysval becomes a constant of its size made before it.
fn inline_sysval(sh: &mut Shader, which: Sysval, value: u64) -> R<bool> {
    let op = match which {
        Sysval::NoperspectiveVaryings => NirIntrinsic::LoadNoperspectiveVaryingsPan,
        Sysval::ShaderOutput => NirIntrinsic::LoadShaderOutputPan,
    };
    super::nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op: o, .. } = sh.instr(i).kind else { return Ok(false) };
        if o != op {
            return Ok(false);
        }
        let d = sh.instr(i).def;
        let bits = sh.def(d).bits;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let c = b.imm(bits, value)?;
        /* nir_def_replace */
        sh.def_rewrite_uses(d, c);
        sh.instr_remove(i);
        Ok(true)
    })
}

/// `PAN_TABLE_ATTRIBUTE`, `PAN_TABLE_SAMPLER`, `PAN_TABLE_TEXTURE`
/// (pan_context.h:335-345).
const PAN_TABLE_ATTRIBUTE: i32 = 1;
const PAN_TABLE_SAMPLER: u32 = 3;
const PAN_TABLE_TEXTURE: u32 = 4;

/// `pan_res_handle` (pan_compiler.h:626-633).
fn pan_res_handle(table: u32, index: u32) -> u32 {
    table << 24 | index
}

/// `panfrost_nir_lower_res_indices` on v9 and up (`va_lower_res_indices`,
/// pan_nir_lower_res_indices.c:243-249): an input load's base becomes the
/// attribute table's handle (`va_lower_input_intrin`, :180-196), and a
/// `load_ubo`'s index the UBO table's (`va_lower_load_ubo_intrin`,
/// :198-209: `pan_nir_res_handle` of table 0 at index 0 is the index
/// itself, `nir_iadd_imm` and `nir_ior_imm` of 0 make nothing, yet the
/// source is rewritten, which moves it to the end of its def's uses),
/// and a texture look-up's indices the texture and sampler tables'
/// handles (`va_lower_tex`, :125-155; a look-up without a sampler takes
/// sampler 0). Refused: a texture or sampler index at a run-time offset,
/// which gl_nir_lower_samplers refuses first.
fn lower_res_indices(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "panfrost_nir_lower_res_indices";
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match sh.instr(i).kind {
        Kind::Tex(n) => {
            if sh.tex_src_index(i, TexSrcType::TextureOffset).is_some()
                || sh.tex_src_index(i, TexSrcType::SamplerOffset).is_some()
            {
                return refuse(PASS, "a texture or sampler index at a run-time offset");
            }
            let need_sampler = lower_tex::need_sampler(sh.tex(n).op);
            let tex = sh.tex_mut(n);
            tex.texture_index = pan_res_handle(PAN_TABLE_TEXTURE, tex.texture_index);
            tex.sampler_index = pan_res_handle(PAN_TABLE_SAMPLER, if need_sampler { tex.sampler_index } else { 0 });
            Ok(true)
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput, .. } => {
            let base = sh.index(i, NirIndex::Base).unwrap_or(0);
            sh.set_index(i, NirIndex::Base, PAN_TABLE_ATTRIBUTE << 24 | base);
            Ok(true)
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadUbo, .. } => {
            let s = sh.instr_src(i, 0);
            let d = sh.src_def(s);
            sh.src_rewrite(s, d);
            Ok(true)
        }
        _ => Ok(false),
    })
}

/// `pan_nir_resize_varying_io` (pan_nir_resize_varying_io.c:9-120): a
/// vertex shader's store or a fragment shader's input load whose layout
/// slot has its bit size loses its mediump mark (and progresses only
/// then); `layout` is the vertex shader's. A vertex shader's 32-bit float
/// store whose slot is 16-bit (the point size's) stores its `f2f16`
/// (:80-100). Refused: a store the layout has no slot for, a load it has
/// none for (Mesa makes it a zero), a load of another size than its slot
/// (Mesa converts it after the load) and other store conversions.
fn resize_varying_io(sh: &mut Shader, layout: &[Option<VaryingSlot>]) -> R<bool> {
    const PASS: &str = "pan_nir_resize_varying_io";
    super::nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
        let is_load = match (op, sh.stage) {
            (NirIntrinsic::StoreOutput, Stage::Vertex) => false,
            (NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput, Stage::Fragment) => true,
            _ => return Ok(false),
        };
        let mut sem = sh.io_semantics(i).unwrap_or_default();
        let Some(slot) = layout.iter().flatten().find(|s| s.location == sem.location) else {
            if is_load {
                return refuse(PASS, "an input the varying layout has no slot for (a zero)");
            }
            return refuse(PASS, "an output the varying layout has no slot for");
        };
        /* the data type: the load's dest_type, the store's src_type */
        let ty = sh.index(i, if is_load { NirIndex::DestType } else { NirIndex::SrcType }).unwrap_or(0);
        let data_type = AluType(ty as u8);
        let slot_bits = slot.alu_type.size();
        if slot_bits == data_type.size() {
            if !sem.medium_precision {
                return Ok(false);
            }
            sem.medium_precision = false;
            sh.set_io_semantics(i, sem);
            return Ok(true);
        }
        if is_load {
            return refuse(PASS, "an input load of another size than its slot (a conversion)");
        }
        /* the base type stays, the bit size is the slot's: a 32-bit float
         * becomes f2f16 (nir_type_convert, rounding undef), the point
         * size's 16-bit slot */
        if data_type.base() != AluType::FLOAT || data_type.size() != 32 || slot_bits != 16 {
            return refuse(PASS, "an output conversion other than a 32-bit float to 16 bits");
        }
        sem.medium_precision = false;
        sh.set_io_semantics(i, sem);
        let value = sh.src_def(sh.instr_src(i, 0));
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let data = b.alu(NirOp::F2f16, &[value.into()])?;
        let s = sh.instr_src(i, 0);
        sh.src_rewrite(s, data);
        sh.set_index(i, NirIndex::SrcType, AluType::FLOAT16.0 as i32);
        Ok(true)
    })
}

/// `pan_nir_lower_noperspective_vs` (pan_nir_lower_noperspective.c:
/// 91-214): after the position store (it is after
/// `nir_lower_viewport_transform`, so its W is 1/W) W is made again
/// (`frcp`), every output store before it moves after it (each to just
/// after it, so they end in reverse order: `move_output_stores_after`),
/// `load_noperspective_varyings_pan` follows, and before each varying
/// store the value is selected between itself and itself times W on the
/// varying's bit of that load (`is_noperspective_output`: `iand`, then
/// `nir_i2b`, an `ine` with 0). A shader without a position W store is
/// left alone. Refused: a 16-bit varying (its `f2f16` of W, M3).
fn lower_noperspective_vs(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "pan_nir_lower_noperspective_vs";
    /* find_pos_store: in the impl's last block (the stores are at the end) */
    let CfKind::Block(last) = sh.cf(sh.imp.body.last).kind else {
        return refuse(PASS, "a body that ends in control flow");
    };
    let mut pos_store = InstrId::NONE;
    for i in sh.block_instrs(last) {
        if let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. } = sh.instr(i).kind {
            if sh.io_semantics(i).unwrap_or_default().location == io_vs::slot::POS {
                pos_store = i;
                break;
            }
        }
    }
    if pos_store.is_none() || sh.index(pos_store, NirIndex::WriteMask).unwrap_or(0) & 8 == 0 {
        return Ok(false);
    }
    let value = sh.src_def(sh.instr_src(pos_store, 0));
    let mut b = Builder::at(sh, Cursor::AfterInstr(pos_store));
    let w_recip = super::nir_builder::channel(&mut b, value, 3)?;
    let pos_w = b.alu(NirOp::Frcp, &[w_recip.into()])?;
    let after = sh.def_instr(pos_w);
    /* move_output_stores_after */
    let mut i = sh.block_first_instr(last);
    while !i.is_none() && i != after {
        let next = sh.instr_next(i);
        if let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. } = sh.instr(i).kind {
            sh.instr_move(Cursor::AfterInstr(after), i)?;
        }
        i = next;
    }
    let mut b = Builder::at(sh, Cursor::AfterInstr(after));
    let outputs = b.intrinsic(NirIntrinsic::LoadNoperspectiveVaryingsPan, 1, 32, &[], &[])?;
    super::nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW | metadata::LOOP_ANALYSIS, &mut |sh, i| {
        let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. } = sh.instr(i).kind else { return Ok(false) };
        let loc = sh.io_semantics(i).unwrap_or_default().location;
        if loc < io_link::VARYING_SLOT_VAR0 {
            return Ok(false);
        }
        let old = sh.src_def(sh.instr_src(i, 0));
        if sh.def(old).bits != 32 {
            return refuse(PASS, "a 16-bit varying (the f2f16 of W)");
        }
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        let bit = b.imm(32, 1u64 << (loc - io_link::VARYING_SLOT_VAR0))?;
        let masked = b.alu(NirOp::Iand, &[outputs.into(), bit.into()])?;
        let zero = b.imm(32, 0)?;
        let is_noperspective = b.alu(NirOp::Ine, &[masked.into(), zero.into()])?;
        let scaled = b.alu(NirOp::Fmul, &[old.into(), pos_w.into()])?;
        let new = b.alu(NirOp::Bcsel, &[is_noperspective.into(), scaled.into(), old.into()])?;
        let s = sh.instr_src(i, 0);
        sh.src_rewrite(s, new);
        Ok(true)
    })?;
    Ok(true)
}

/// `resize_bool_alu_source` (pan_nir_lower_bool_to_bitsize.c:42-64):
/// source `k` of `alu`, a boolean of another size than `bits`, becomes an
/// `i2iN` of it (of its swizzled `mov` when the swizzle is not the
/// identity, `nir_ssa_for_alu_src`), read with the identity swizzle.
fn resize_bool_alu_source(sh: &mut Shader, alu: InstrId, k: u32, bits: u8) -> R<()> {
    let s = sh.instr_src(alu, k);
    let d = sh.src_def(s);
    if sh.def(d).bits == bits {
        return Ok(());
    }
    let op = match bits {
        32 => NirOp::I2i32,
        16 => NirOp::I2i16,
        8 => NirOp::I2i8,
        _ => return refuse("pan_nir_lower_bool_to_bitsize", "a boolean of another size than 8, 16 or 32 bits"),
    };
    let comps = sh.ssa_alu_instr_src_components(alu, k) as u8;
    let swizzle = sh.src(s).swizzle;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    let v = super::nir_builder::mov_alu(&mut b, super::AluSrc { def: d, swizzle }, comps)?;
    let new = b.alu(op, &[v.into()])?;
    sh.src_rewrite(s, new);
    let mut identity = [0u8; 16];
    for (j, c) in identity.iter_mut().enumerate() {
        *c = j as u8;
    }
    sh.src_mut(s).swizzle = identity;
    Ok(())
}

/// `lower_phi_instr` (pan_nir_lower_bool_to_bitsize.c:233-267): a 1-bit
/// phi takes the size of its first source that is not 1 bit (one already
/// visited); every source of another size becomes an `i2iN` of it at the
/// end of its predecessor (`nir_before_src`). With no such source Mesa
/// reaches `UNREACHABLE` (`get_bool_convert_opcode`); the port refuses.
fn lower_bool_phi(sh: &mut Shader, phi: InstrId) -> R<bool> {
    const PASS: &str = "pan_nir_lower_bool_to_bitsize";
    let def = sh.instr(phi).def;
    if sh.def(def).bits != 1 {
        return Ok(false);
    }
    let dst_bits = sh.instr_srcs(phi).map(|s| sh.def(sh.src_def(s)).bits).find(|&b| b != 1).unwrap_or(0);
    let op = match dst_bits {
        32 => NirOp::I2i32,
        16 => NirOp::I2i16,
        8 => NirOp::I2i8,
        _ => return refuse(PASS, "a phi of no source of 8, 16 or 32 bits"),
    };
    let mut s = sh.instr_srcs(phi).next();
    while let Some(src) = s {
        s = sh.instr_srcs_after(src);
        let d = sh.src_def(src);
        if sh.def(d).bits != dst_bits {
            let at = sh.before_src(src);
            let mut b = Builder::at(sh, at);
            let new = b.alu(op, &[d.into()])?;
            sh.src_rewrite(src, new);
        }
    }
    sh.def_mut(def).bits = dst_bits;
    Ok(true)
}

/// `pan_nir_lower_bool_to_bitsize` (pan_nir_lower_bool_to_bitsize.c:
/// 112-318): every 1-bit def becomes 32-bit, a compare its `_pan` twin
/// (whose result is the canonical boolean of its sources' size), `bcsel`
/// `bcsel_pan`, `b2b1` a `mov`, `b2b32` an `i2i32`, a 1-bit constant 0 or
/// ~0. A boolean source of another size than the canonical one (or than
/// a `bcsel`'s value) is converted first (`resize_bool_alu_source`). A
/// 1-bit phi takes its first source of another size, the others are
/// converted (`lower_phi_instr`).
fn lower_bool_to_bitsize(sh: &mut Shader) -> R<bool> {
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, .. } => {
            let def = sh.instr(i).def;
            let n = op.info().num_inputs as u32;
            let src_bits = |sh: &Shader, k: u32| sh.def(sh.src_def(sh.instr_src(i, k))).bits;
            /* make_sources_canonical (:66-86): the first non-constant
             * source's size */
            let canonical = |sh: &mut Shader, start: u32| -> R<()> {
                let is_const = |sh: &Shader, k| {
                    matches!(sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, k)))).kind, Kind::LoadConst { .. })
                };
                let bits =
                    (start..n).find(|&k| !is_const(sh, k)).map(|k| src_bits(sh, k)).unwrap_or(src_bits(sh, start));
                for k in start..n {
                    resize_bool_alu_source(sh, i, k, bits)?;
                }
                Ok(())
            };
            match op {
                NirOp::Mov
                | NirOp::Vec2
                | NirOp::Vec3
                | NirOp::Vec4
                | NirOp::Inot
                | NirOp::Iand
                | NirOp::Ior
                | NirOp::Ixor => {
                    if sh.def(def).bits > 1 {
                        return Ok(false);
                    }
                    canonical(sh, 0)?;
                }
                NirOp::Ieq | NirOp::Ine => canonical(sh, 0)?,
                NirOp::Bcsel => {
                    if sh.def(def).bits == 1 {
                        canonical(sh, 0)?;
                    } else {
                        let bits = sh.def(def).bits;
                        resize_bool_alu_source(sh, i, 0, bits)?;
                    }
                }
                _ => {}
            }
            let mut bits = src_bits(sh, 0);
            let new_op = match op {
                NirOp::Mov
                | NirOp::Vec2
                | NirOp::Vec3
                | NirOp::Vec4
                | NirOp::Inot
                | NirOp::Iand
                | NirOp::Ior
                | NirOp::Ixor => op,
                NirOp::B2b1 => NirOp::Mov,
                NirOp::B2b32 => NirOp::I2i32,
                NirOp::Bcsel => {
                    bits = src_bits(sh, 1);
                    NirOp::BcselPan
                }
                NirOp::Flt => NirOp::FltPan,
                NirOp::Fge => NirOp::FgePan,
                NirOp::Feq => NirOp::FeqPan,
                NirOp::Fneu => NirOp::FneuPan,
                NirOp::Ilt => NirOp::IltPan,
                NirOp::Ige => NirOp::IgePan,
                NirOp::Ieq => NirOp::IeqPan,
                NirOp::Ine => NirOp::InePan,
                NirOp::Ult => NirOp::UltPan,
                NirOp::Uge => NirOp::UgePan,
                _ => return Ok(false),
            };
            if let Kind::Alu { ref mut op, ref mut fp_math_ctrl, .. } = sh.instr_mut(i).kind {
                *op = new_op;
                *fp_math_ctrl &= new_op.info().valid_fp_math_ctrl;
            }
            let _ = fp_math_ctrl;
            if sh.def(def).bits == 1 {
                sh.def_mut(def).bits = bits;
            }
            Ok(true)
        }
        Kind::LoadConst { .. } => {
            let def = sh.instr(i).def;
            if sh.def(def).bits > 1 {
                return Ok(false);
            }
            for v in sh.const_values_mut(i).iter_mut() {
                *v = if *v != 0 { 0xffff_ffff } else { 0 };
            }
            sh.def_mut(def).bits = 32;
            Ok(true)
        }
        Kind::Phi => lower_bool_phi(sh, i),
        Kind::Undef | Kind::Intrinsic { .. } => {
            let def = sh.instr(i).def;
            if !def.is_none() && sh.def(def).bits == 1 {
                sh.def_mut(def).bits = 32;
                return Ok(true);
            }
            Ok(false)
        }
        _ => Ok(false),
    })
}

/// `pan_varying_collect_formats(.., trust_varying_flat_highp_types false,
/// lower_mediump false)` and `pan_build_varying_layout_compact`
/// (pan_nir_collect_varyings.c:339-448) of a vertex shader: each output
/// location's slot at its driver location (`pan_res_handle_get_index` of
/// the store's base), the hardware ones (position, point size) as
/// `hw_varying_slots`, a generic one with the components its stores
/// reach and its offset packed by size (each aligned to its size's next
/// power of two). The walk also sets a generic output's store type to
/// `uint32` (`untrusted_type`: a vertex store counts as flat).
fn varying_layout(sh: &mut Shader) -> R<[Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS]> {
    const PASS: &str = "pan_varying_collect_formats";
    /* slot_info per location: (type, index, count) */
    let mut slots = [(0i32, 0u32, 0u8); 64];
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, num_components, .. } = sh.instr(i).kind {
                let sem = sh.io_semantics(i).unwrap_or_default();
                if sem.no_varying {
                    i = sh.instr_next(i);
                    continue;
                }
                if sem.num_slots != 1 || sem.location as usize >= slots.len() {
                    return refuse(PASS, "an output of more than one slot");
                }
                let mut ty = sh.index(i, NirIndex::SrcType).unwrap_or(0);
                let size = AluType(ty as u8).size() as i32;
                if sem.location >= io_link::VARYING_SLOT_VAR0 && !sem.medium_precision {
                    /* untrusted_type: a store is flat, a 32-bit one uint */
                    ty = if size == 32 { AluType::UINT.0 as i32 | 32 } else { AluType::FLOAT.0 as i32 | size };
                    sh.set_index(i, NirIndex::SrcType, ty);
                }
                let count = num_components + sh.index(i, NirIndex::Component).unwrap_or(0) as u8;
                let index = (sh.index(i, NirIndex::Base).unwrap_or(0) as u32) & 0xff_ffff;
                let s = &mut slots[sem.location as usize];
                if s.0 != 0 && (s.0 != ty || s.1 != index) {
                    return refuse(PASS, "two stores of one output with other types or bases");
                }
                *s = (ty, index, s.2.max(count));
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut layout = [None; io_vs::PAN_MAX_VARYINGS];
    let mut count = 0;
    for (loc, &(ty, index, n)) in slots.iter().enumerate() {
        if ty == 0 {
            continue;
        }
        let index = index as usize;
        if index >= layout.len() || layout[index].is_some() {
            return refuse(PASS, "two outputs at one driver location");
        }
        count = count.max(index + 1);
        let loc = loc as u8;
        layout[index] = Some(match loc {
            io_vs::slot::POS => VaryingSlot {
                location: loc,
                alu_type: AluType::FLOAT32,
                ncomps: 4,
                section: io_vs::VaryingSection::Position,
                offset: 0,
            },
            io_vs::slot::PSIZ => VaryingSlot {
                location: loc,
                alu_type: AluType::FLOAT16,
                ncomps: 1,
                section: io_vs::VaryingSection::Attribs,
                offset: 0,
            },
            l if l >= io_link::VARYING_SLOT_VAR0 => VaryingSlot {
                location: loc,
                alu_type: AluType(ty as u8),
                ncomps: n,
                section: io_vs::VaryingSection::Generic,
                offset: -1,
            },
            _ => return refuse(PASS, "a hardware output other than the position or the point size"),
        });
    }
    /* pan_build_varying_layout_compact */
    let mut generic_size = 0i32;
    for s in layout[..count].iter_mut().flatten() {
        if s.section != io_vs::VaryingSection::Generic {
            continue;
        }
        let size = s.ncomps as i32 * (s.alu_type.size() as i32 / 8);
        let alignment = (size as u32).next_power_of_two() as i32;
        let offset = (generic_size + alignment - 1) / alignment * alignment;
        generic_size = offset + size;
        s.offset = offset;
    }
    Ok(layout)
}

// ---- guards ----

/// Every ALU operation is one of `REACHABLE` (opcodes.rs): the generated
/// rule tables of `nir_opt_algebraic` and its late twins hold only the
/// transforms whose patterns can match such operations
/// (tools/mali/gen_nir_tables.py), so an operation outside the set
/// (`bit_count`) could meet a transform the tables left out.
fn reachable_only(sh: &Shader) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Alu { op, .. } if !op.is_reachable() => {
            refuse("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
        }
        _ => Ok(()),
    })
}

/// Every instruction in program order.
fn each(sh: &Shader, f: &mut dyn FnMut(InstrId) -> R<()>) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            f(i)?;
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

fn has_intrinsic(sh: &Shader, op: NirIntrinsic) -> bool {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: o, .. } if o == op => Err(PassError::Refused { pass: "", shape: "" }),
        _ => Ok(()),
    })
    .is_err()
}

/// The texture coordinates' part of `bi_fp32_varying_mask`
/// (bifrost_nir.c:449-503): the varyings a look-up reads as its whole
/// coordinate, a bit per location (`bi_gather_texcoords`, :449-483: the
/// coordinate's first two components resolve to one
/// `load_interpolated_input`), which the hardware can then sample
/// directly (VAR_TEX).
fn texcoord_varyings(sh: &Shader) -> u64 {
    let mut mask = 0u64;
    let _ = each(sh, &mut |i| {
        if !matches!(sh.instr(i).kind, Kind::Tex(_)) {
            return Ok(());
        }
        let Some(k) = sh.tex_src_index(i, TexSrcType::Coord) else { return Ok(()) };
        let d = sh.src_def(sh.instr_src(i, k));
        let (x, _) = scalar_chase_movs(sh, d, 0);
        let (y, _) = scalar_chase_movs(sh, d, 1);
        if x != y {
            return Ok(());
        }
        let p = sh.def_instr(x);
        if let Kind::Intrinsic { op: NirIntrinsic::LoadInterpolatedInput, .. } = sh.instr(p).kind {
            mask |= 1u64 << sh.io_semantics(p).unwrap_or_default().location;
        }
        Ok(())
    });
    mask
}

/// A texture look-up with an implicit derivative
/// ([`lower_tex::has_implicit_derivative`]).
fn has_implicit_derivative_look_up(sh: &Shader) -> bool {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Tex(n) if lower_tex::has_implicit_derivative(sh, n) => Err(PassError::Refused { pass: "", shape: "" }),
        _ => Ok(()),
    })
    .is_err()
}

fn has_local_variables(sh: &Shader) -> bool {
    (0..sh.num_vars()).any(|v| sh.var(super::VarId(v)).mode == mode::FUNCTION_TEMP)
}

/// The array and copy passes find nothing: every deref is of a whole
/// variable.
fn no_array_deref(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Deref(super::Deref { deref_type: DerefType::Struct(_), .. }) => {
            refuse(pass, "a deref of a structure member")
        }
        Kind::Deref(dr) if dr.deref_type != DerefType::Var => refuse(pass, "a deref of an array or matrix element"),
        _ => Ok(()),
    })
}

/// `nir_opt_copy_prop_vars`, `nir_opt_dead_write_vars` and
/// `nir_opt_combine_stores` find nothing: no variable they track (an
/// output, a temporary) is stored twice or stored and loaded. Loads of
/// inputs and uniforms (read-only modes, nir_opt_copy_prop_vars.c:
/// 1133-1139) do not count.
fn vars_written_once(sh: &Shader, pass: &'static str) -> R<()> {
    let n = sh.num_vars() as usize;
    if n > 256 {
        return refuse(pass, "more than 256 variables");
    }
    let mut stores = [0u8; 256];
    let mut loads = [0u8; 256];
    each(sh, &mut |i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
        if op != NirIntrinsic::LoadDeref && op != NirIntrinsic::StoreDeref {
            return Ok(());
        }
        let d = sh.src_def(sh.instr_src(i, 0));
        let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind else {
            return refuse(pass, "an access through a non-deref");
        };
        if dr.modes & (mode::SHADER_IN | mode::UNIFORM) != 0 {
            return Ok(());
        }
        let v = dr.var.0 as usize;
        if op == NirIntrinsic::StoreDeref {
            stores[v] = stores[v].saturating_add(1);
        } else {
            loads[v] = loads[v].saturating_add(1);
        }
        if stores[v] > 1 {
            return refuse(pass, "a variable stored twice");
        }
        if stores[v] > 0 && loads[v] > 0 {
            return refuse(pass, "a variable stored and loaded");
        }
        Ok(())
    })
}

/// `nir_lower_const_arrays_to_uniforms` (nir_lower_const_arrays_to_uniforms.c:
/// 237-405; called at gl_nir_linker.c:4141-4144, `GLSLLowerConstArrays`
/// is `prefer_imm_arrays_as_constbuf`, true by default, u_screen.c:121)
/// finds nothing: no function temporary array of 32-bit elements
/// (:144-152) is constant in its sense (:296-357): every store a
/// constant at a constant index, all in one block, before any load, and
/// no complex use of the variable's deref. Such an array becomes a
/// hidden uniform with an initializer (issue #11939, not ported). With
/// more than one block the dominance of its loads (:346-350) is not
/// modelled, so a candidate there is refused under its own name.
fn no_constant_local_array(sh: &Shader, pass: &'static str) -> R<()> {
    #[derive(Clone, Copy)]
    struct Info {
        constant: bool,
        found_read: bool,
        block: super::BlockId,
    }
    let n = sh.num_vars() as usize;
    if n > 256 {
        return refuse(pass, "more than 256 variables");
    }
    let mut info = [Info { constant: true, found_read: false, block: super::BlockId::NONE }; 256];
    let mut blocks = 0usize;
    let mut b = sh.start_block();
    while !b.is_none() {
        blocks += 1;
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Deref(dr) => {
                    if dr.deref_type == DerefType::Var
                        && dr.modes == mode::FUNCTION_TEMP
                        && lower_vars_to_ssa::deref_instr_has_complex_use(sh, i)
                    {
                        info[dr.var.0 as usize].constant = false;
                    }
                }
                Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } => {
                    let d = sh.src_def(sh.instr_src(i, 0));
                    let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind else {
                        return refuse(pass, "an access through a non-deref");
                    };
                    if dr.modes != mode::FUNCTION_TEMP {
                        continue;
                    }
                    let v = &mut info[dr.var.0 as usize];
                    if !v.constant {
                        continue;
                    }
                    if op == NirIntrinsic::StoreDeref {
                        if v.block.is_none() {
                            v.block = b;
                        }
                        let value = sh.src_def(sh.instr_src(i, 1));
                        let is_const = matches!(sh.instr(sh.def_instr(value)).kind, Kind::LoadConst { .. });
                        if !is_const || v.found_read || b != v.block || deref_has_indirect(sh, d) {
                            v.constant = false;
                        }
                    } else {
                        /* in one block, the store block dominates the
                         * load's when there is one */
                        if v.block.is_none() {
                            v.constant = false;
                        }
                        v.found_read = true;
                    }
                }
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    for (k, v) in info.iter().enumerate().take(n) {
        let var = sh.var(super::VarId(k as u32));
        if var.mode != mode::FUNCTION_TEMP || var.ty.array == 0 || !v.constant {
            continue;
        }
        if !matches!(var.ty.base, super::BaseType::Float | super::BaseType::Int | super::BaseType::Uint) {
            continue;
        }
        if blocks > 1 {
            return refuse(pass, "a local array that may be constant, in a shader with control flow");
        }
        return refuse(pass, "a constant local array (it becomes a hidden uniform, issue #11939)");
    }
    Ok(())
}

/// `nir_deref_instr_has_indirect` (nir_deref.c): an array step of the
/// path with an index that is not a `load_const`.
fn deref_has_indirect(sh: &Shader, mut d: super::DefId) -> bool {
    while let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind {
        let i = sh.def_instr(d);
        match dr.deref_type {
            DerefType::Var => return false,
            DerefType::Array | DerefType::PtrAsArray => {
                let index = sh.src_def(sh.instr_src(i, 1));
                if !matches!(sh.instr(sh.def_instr(index)).kind, Kind::LoadConst { .. }) {
                    return true;
                }
            }
            DerefType::Cast => return true,
            _ => {}
        }
        d = sh.src_def(sh.instr_src(i, 0));
    }
    true
}

fn alu_op(sh: &Shader, i: InstrId) -> Option<NirOp> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Some(op),
        _ => None,
    }
}

/// `nir_lower_alu` on panfrost lowers `umul_high` and `imul_high`
/// (`lower_mul_high`, bifrost_compile.h:120; nir_lower_alu.c:119-159);
/// the lowering is not ported. `nir_opt_idiv_const` makes a `umul_high`
/// for an unsigned division by a constant; `imul_high` is outside
/// `REACHABLE`. The bit-count and bit-reverse operations are refused too
/// (panfrost does not lower them; the check is kept from before).
fn no_lower_alu_op(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(NirOp::BitfieldReverse) | Some(NirOp::FindLsb) | Some(NirOp::UfindMsb) => {
            refuse(pass, "a bit-count or bit-reverse operation")
        }
        Some(NirOp::UmulHigh) => refuse(pass, "a umul_high (the lowering of a multiply-high is not ported)"),
        _ => Ok(()),
    })
}

/// `nir_lower_pack` acts on the pack and unpack operations.
fn no_pack_op(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(op) if op.info().name.starts_with("pack_") || op.info().name.starts_with("unpack_") => {
            refuse(pass, "a pack or unpack operation")
        }
        _ => Ok(()),
    })
}

/// No phi wider than 32 bits: `nir_lower_64bit_phis` splits only those
/// (nir_lower_bit_size.c:413-427).
fn no_wide_phi(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Phi if sh.def(sh.instr(i).def).bits > 32 => refuse(pass, "a phi wider than 32 bits"),
        _ => Ok(()),
    })
}

/// No `halt`: `nir_lower_halt_to_return` turns only those into returns
/// (nir_lower_halt_to_return.c:9-22).
fn no_halt(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Jump { kind: super::JumpKind::Halt, .. } => refuse(pass, "a halt"),
        _ => Ok(()),
    })
}

/// `nir_lower_returns` (nir_lower_returns.c:298-311): `nir_opt_remove_phis`
/// first, then the impl's returns. Without a `return` and without code
/// after an unreachable block (`lower_returns_in_block`, :163-183), the
/// impl's part does nothing; either is refused by name.
fn lower_returns(sh: &mut Shader) -> R<bool> {
    let progress = opt_remove_phis::opt_remove_phis(sh)?;
    let start = sh.start_block();
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Jump { kind: super::JumpKind::Return, .. } => refuse("nir_lower_returns", "a return"),
        _ => Ok(()),
    })?;
    let mut b = start;
    while !b.is_none() {
        if b != start && sh.block_preds(b).is_empty() {
            let c = sh.block(b).cf;
            if !sh.cf(c).next.is_none() || !sh.block_first_instr(b).is_none() {
                return refuse("nir_lower_returns", "code after an unreachable block");
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(progress)
}

/// A pass whose triggers are intrinsics outside the generated table
/// (atomics, images, SSBO, scratch, subgroup and the intrinsics
/// `nir_opt_intrinsics` rewrites; `bi_lower_subgroups` is the
/// `nir_shader_intrinsics_pass` of bifrost_nir.c:1068): the core cannot
/// make one ([`NirIntrinsic`] has 26), so no shader here holds one, and
/// the pass finds nothing. A widened table must give each such pass a
/// real guard.
fn not_in_the_table(_sh: &Shader, _pass: &'static str) -> R<()> {
    Ok(())
}

/// The copy passes find nothing: no `copy_deref` is left.
fn no_copy_deref(sh: &Shader, pass: &'static str) -> R<()> {
    if has_intrinsic(sh, NirIntrinsic::CopyDeref) {
        return refuse(pass, "a copy_deref");
    }
    Ok(())
}

/// Every IO offset is a constant (`nir_lower_io_indirect_loads`).
fn constant_io_offsets(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
        let n = match op {
            NirIntrinsic::LoadInput => 0,
            NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::StoreOutput => 1,
            _ => return Ok(()),
        };
        match super::nir_builder::src_as_const(sh, sh.instr_src(i, n)) {
            Some(_) => Ok(()),
            None => refuse(pass, "an IO access at a run-time offset"),
        }
    })
}

/// No deref left but of uniforms and IO (`gl_nir_lower_buffers` acts on
/// UBO and SSBO derefs).
fn no_deref_left_but_uniform(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Deref(dr)
            if dr.modes & (mode::UNIFORM | mode::FUNCTION_TEMP | mode::SHADER_TEMP | mode::SYSTEM_VALUE) == 0 =>
        {
            refuse(pass, "a deref of a block or IO variable")
        }
        _ => Ok(()),
    })
}

fn no_64bit_value(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let d = sh.instr(i).def;
        if !d.is_none() && sh.def(d).bits == 64 {
            return refuse(pass, "a 64-bit value");
        }
        Ok(())
    })
}

/// The operations of a lowering class of `nir_lower_int64_op_to_options_mask`
/// (nir_lower_int64.c:903-994) but `iadd64`'s (`iadd`, `isub`).
#[rustfmt::skip]
const INT64_LOWERED: &[&str] = &[
    "imul", "amul", "imul_2x32_64", "umul_2x32_64", "imul_high", "umul_high", "isign",
    "udiv", "idiv", "umod", "imod", "irem",
    "b2i64", "i2i8", "i2i16", "i2i32", "i2i64", "u2u8", "u2u16", "u2u32", "u2u64",
    "i2f64", "u2f64", "i2f32", "u2f32", "i2f16", "u2f16", "f2i64", "f2u64",
    "bcsel", "ieq", "ine", "ult", "ilt", "uge", "ige", "imin", "imax", "umin", "umax",
    "iabs", "ineg", "iand", "ior", "ixor", "inot", "bitfield_select", "ishl", "ishr", "ushr",
    "extract_u8", "extract_i8", "extract_u16", "extract_i16", "ufind_msb", "find_lsb",
    "bit_count", "bitfield_reverse", "ibitfield_extract", "ubitfield_extract",
];

/// `nir_lower_int64` with `~nir_lower_iadd64` on v10
/// (bifrost_compile.h:119): refused where it would lower an ALU
/// instruction (`should_lower_int64_alu_instr`, nir_lower_int64.c:
/// 1118-1181): an operation of a lowering class
/// (`nir_lower_int64_op_to_options_mask`, :903-994) other than `iadd` and
/// `isub`, on 64 bits (its source for the conversions and compares, its
/// value otherwise; `has_imul24` is not set, so `amul` too). A 64-bit
/// `mov`, `vec` or pack and unpack operation has no class and stays, as
/// the combined 64-bit `load_ubo`'s channels do. The pass looks at ALU
/// instructions and at subgroup intrinsics (none in the table); a 64-bit
/// intrinsic such as the fragment shader's `load_blend_descriptor_pan`
/// is no concern of it.
fn int64_native(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Alu { op, .. } = sh.instr(i).kind else { return Ok(()) };
        let src_bits = |k: u32| sh.def(sh.src_def(sh.instr_src(i, k))).bits;
        let name = op.info().name;
        let wide = match name {
            "i2i8" | "i2i16" | "i2i32" | "u2u8" | "u2u16" | "u2u32" | "i2f64" | "u2f64" | "i2f32" | "u2f32"
            | "i2f16" | "u2f16" | "ieq" | "ine" | "ult" | "ilt" | "uge" | "ige" | "ufind_msb" | "find_lsb"
            | "bit_count" => src_bits(0) == 64,
            "bcsel" => src_bits(1) == 64,
            _ => sh.def(sh.instr(i).def).bits == 64,
        };
        let lowered = INT64_LOWERED.contains(&name);
        if wide && lowered {
            return refuse(pass, "a 64-bit operation it lowers (only iadd and isub stay on v10)");
        }
        Ok(())
    })
}

fn no_int_division(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(op) if matches!(op.info().name, "idiv" | "udiv" | "imod" | "umod" | "irem") => {
            refuse(pass, "an integer division")
        }
        _ => Ok(()),
    })
}

/// `nir_opt_move_to_top` with `nir_move_to_entry_block_only` moves no load
/// that is in the start block already (nir_opt_move_to_top.c:133-135).
fn input_loads_in_the_start_block(sh: &Shader, pass: &'static str) -> R<()> {
    let start = sh.start_block();
    let mut b = start;
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op: NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::LoadInput, .. } =
                sh.instr(i).kind
            {
                if b != start {
                    return refuse(pass, "an input load outside the start block");
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// No fragment input at a built-in location (gl_FragCoord,
/// gl_PointCoord, gl_FrontFacing), as a variable or a load: what
/// `st_nir_lower_wpos_ytransform` and `nir_lower_texcoord_replace_late`
/// act on.
fn no_builtin_input(sh: &Shader, pass: &'static str) -> R<()> {
    const SHAPE: &str = "a built-in input (gl_FragCoord, gl_PointCoord, gl_FrontFacing)";
    if sh.stage != Stage::Fragment {
        return Ok(());
    }
    for v in (0..sh.num_vars()).map(super::VarId) {
        let var = sh.var(v);
        if var.mode == mode::SHADER_IN && (0..io_link::VARYING_SLOT_VAR0 as i32).contains(&var.location) {
            return refuse(pass, SHAPE);
        }
    }
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::LoadInput, .. }
            if sh.io_semantics(i).unwrap_or_default().location < io_link::VARYING_SLOT_VAR0 =>
        {
            refuse(pass, SHAPE)
        }
        _ => Ok(()),
    })
}

/// No input [`no_builtin_input`] refuses, and none of the intrinsics
/// `st_nir_lower_wpos_ytransform` (st_glsl_to_nir.cpp:393-436) rewrites in
/// a fragment shader: `nir_lower_wpos_ytransform`'s loads of gl_FragCoord
/// and gl_SamplePosition, `load_frag_coord` and `ddy`
/// (nir_lower_wpos_ytransform.c:270-314), `nir_lower_pntc_ytransform`'s
/// load of gl_PointCoord (nir_lower_pntc_ytransform.c:94-107). The pass is
/// not ported.
fn no_wpos_ytransform_trigger(sh: &Shader, pass: &'static str) -> R<()> {
    use super::lower_system_values::{
        SYSTEM_VALUE_FRAG_COORD, SYSTEM_VALUE_FRAG_COORD_XY, SYSTEM_VALUE_POINT_COORD, SYSTEM_VALUE_SAMPLE_POS,
    };
    no_builtin_input(sh, pass)?;
    if sh.stage != Stage::Fragment {
        return Ok(());
    }
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
            let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(()) };
            if dr.modes != mode::SYSTEM_VALUE {
                return Ok(());
            }
            match sh.var(dr.var).location {
                SYSTEM_VALUE_FRAG_COORD | SYSTEM_VALUE_FRAG_COORD_XY => refuse(pass, "a load of gl_FragCoord"),
                SYSTEM_VALUE_SAMPLE_POS => refuse(pass, "a load of gl_SamplePosition"),
                SYSTEM_VALUE_POINT_COORD => refuse(pass, "a load of gl_PointCoord"),
                _ => Ok(()),
            }
        }
        Kind::Intrinsic { op: NirIntrinsic::LoadFragCoord, .. } => refuse(pass, "a load_frag_coord"),
        Kind::Intrinsic { op: NirIntrinsic::Ddy, .. } => refuse(pass, "a ddy (its source takes the y transform)"),
        _ => Ok(()),
    })
}

/// No `load_frag_coord`: `nir_lower_frag_coord_to_pixel_coord`
/// (nir_lower_frag_coord_to_pixel_coord.c:10-36) would build
/// `load_pixel_coord`, `load_frag_coord_z` and `load_frag_coord_w` for it;
/// the pass is not ported.
fn no_frag_coord(sh: &Shader, pass: &'static str) -> R<()> {
    if has_intrinsic(sh, NirIntrinsic::LoadFragCoord) {
        return refuse(pass, "a load_frag_coord (gl_FragCoord)");
    }
    Ok(())
}

/// No store to `FRAG_RESULT_SAMPLE_MASK` (`lower_sample_mask_writes`,
/// pan_shader.c:66-91).
fn no_sample_mask_store(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. }
            if sh.io_semantics(i).unwrap_or_default().location == io_fs::FRAG_RESULT_SAMPLE_MASK =>
        {
            refuse(pass, "a sample mask output")
        }
        _ => Ok(()),
    })
}

/// `INTERP_MODE_NOPERSPECTIVE` (shader_enums.h).
const INTERP_MODE_NOPERSPECTIVE: i32 = 3;

/// `pan_nir_lower_noperspective_fs` (pan_nir_lower_noperspective.c:
/// 216-262) finds no load with a `noperspective` barycentric.
fn no_noperspective_load(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel, .. }
            if sh.index(i, NirIndex::InterpMode) == Some(INTERP_MODE_NOPERSPECTIVE) =>
        {
            refuse(pass, "a noperspective input")
        }
        _ => Ok(()),
    })
}

/// `uses_are_all_cvt` (pan_nir_fuse_io_cvt.c:30-39) with
/// `nir_src_float_cvt_bits` (:7-28): whether every use of `d` converts it
/// to `bits` (`f2f16` or `f2fmp` to 16, `f2f32` to 32), and whether one
/// of them is an `f2fmp`.
fn uses_are_all_cvt(sh: &Shader, d: super::DefId, bits: u8) -> (bool, bool) {
    let mut is_mp = false;
    for s in sh.foreach_use_including_if(d) {
        let b = match sh.src_parent(s) {
            super::Parent::Instr(u) => match alu_op(sh, u) {
                Some(NirOp::F2f16) => 16,
                Some(NirOp::F2fmp) => {
                    is_mp = true;
                    16
                }
                Some(NirOp::F2f32) => 32,
                _ => 0,
            },
            _ => 0,
        };
        if b != bits {
            return (false, is_mp);
        }
    }
    (true, is_mp)
}

/// `pan_nir_fuse_io_cvt` (pan_nir_fuse_io_cvt.c:81-175): a float texture
/// look-up whose every use converts it to the other size takes that size
/// (`fuse_tex_instr`, :125-145; after an `f2fmp` use an `f2f32` is put
/// back, `reinsert_mp_cvt`, :44-53). Refused before any change: a
/// mediump `load_var_pan` or `load_var_buf_pan` whose every use converts
/// it (`fuse_io_instr`, :81-123, not ported; `load_var_flat_pan` is not
/// in the table).
fn fuse_io_cvt(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "pan_nir_fuse_io_cvt";
    each(sh, &mut |i| {
        if let Kind::Intrinsic { op: NirIntrinsic::LoadVarPan | NirIntrinsic::LoadVarBufPan, .. } = sh.instr(i).kind {
            let d = sh.instr(i).def;
            let other = if sh.def(d).bits == 32 { 16 } else { 32 };
            if sh.io_semantics(i).is_some_and(|io| io.medium_precision) && uses_are_all_cvt(sh, d, other).0 {
                return refuse(PASS, "a mediump varying load whose every use converts it");
            }
        }
        Ok(())
    })?;
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Tex(n) = sh.instr(i).kind else { return Ok(false) };
        if sh.tex(n).dest_type.base() != AluType::FLOAT {
            return Ok(false);
        }
        let d = sh.instr(i).def;
        let other = if sh.def(d).bits == 32 { 16 } else { 32 };
        let (all, is_mp) = uses_are_all_cvt(sh, d, other);
        if !all {
            return Ok(false);
        }
        sh.def_mut(d).bits = other;
        sh.tex_mut(n).dest_type = AluType(AluType::FLOAT.0 | other);
        if is_mp {
            let up = Builder::at(sh, Cursor::AfterInstr(i)).alu(NirOp::F2f32, &[d.into()])?;
            sh.def_rewrite_uses_after(d, up);
        }
        Ok(true)
    })
}

/// `nir_lower_wrmasks` splits a store whose write mask has a hole.
fn contiguous_write_masks(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Some(m) = sh.index(i, super::NirIndex::WriteMask) else { return Ok(()) };
        let m = m as u32;
        if m != 0 && (m >> m.trailing_zeros()).count_ones() != 32 - (m >> m.trailing_zeros()).leading_zeros() {
            return refuse(pass, "a store with a hole in its write mask");
        }
        Ok(())
    })
}

/// `nir_opt_shrink_stores` shrinks a store whose value has more
/// components than its mask writes.
fn full_store_masks(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
        if op != NirIntrinsic::StoreGlobal && op != NirIntrinsic::StoreOutput {
            return Ok(());
        }
        let m = sh.index(i, super::NirIndex::WriteMask).unwrap_or(0) as u32;
        let comps = sh.def(sh.src_def(sh.instr_src(i, 0))).comps as u32;
        if m != (1 << comps) - 1 {
            return refuse(pass, "a store of more components than it writes");
        }
        Ok(())
    })
}

fn no_local_variables(sh: &Shader, pass: &'static str) -> R<()> {
    if has_local_variables(sh) {
        return refuse(pass, "a local variable left after nir_lower_vars_to_ssa");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::super::io_link::VaryingLink;
    use super::super::tests::{load, store, var};
    use super::super::{mode, parse, Builder, Ix, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage};
    use super::*;
    use crate::shaderc::online::arena::Arena;

    /// `panfrost_nir_lower_res_indices` gives a look-up the texture and
    /// sampler tables' handles; a `txf` and a `txs` (no sampler) take
    /// sampler 0, which they do not print. texmore_2 and texmore_48
    /// (fragment), Mesa's prints before and after the pass.
    #[test]
    fn look_ups_take_the_tables_handles() {
        parse::check(Stage::Fragment, RES_TWO_BEFORE, Some(RES_TWO_AFTER), &mut lower_res_indices);
        parse::check(Stage::Fragment, RES_TXF_BEFORE, Some(RES_TXF_AFTER), &mut lower_res_indices);
    }

    /// A varying a look-up reads as its coordinate stays 32-bit
    /// (`bi_fp32_varying_mask`); the mediump colour output does not.
    /// texmore_2 (fragment), Mesa's print before and after
    /// `nir_lower_mediump_io`.
    #[test]
    fn a_texture_coordinate_stays_32_bit() {
        parse::check(Stage::Fragment, MEDIUMP_BEFORE, Some(MEDIUMP_AFTER), &mut |sh| {
            let fp32 = texcoord_varyings(sh);
            lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !fp32)
        });
    }

    const MEDIUMP_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex1 (1, 1, 1)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    16x4   %4 = (float16)tex %3 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16     %5 = load_const (0x3800 = 0.500000)
    16x2   %6 = fmul %4.xy, %5 (0.500000).xx
    16     %7 = fmul %4.z, %5 (0.500000)
    16x4   %8 = (float16)tex %3 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16     %9 = load_const (0x3400 = 0.250000)
    16x2  %10 = fmul %8.xy, %9 (0.250000).xx
    16    %11 = fmul %8.z, %9 (0.250000)
    16x2  %12 = fadd %6, %10
    16    %13 = fadd %7, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %18 = load_const (0x00000000)
    32    %19 = load_const (0x3f800000 = 1.000000)
    32x4  %20 = vec4 %14, %15, %16, %19 (0x3f800000)
                @store_output (%20, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %25 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %26 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %27 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
    const MEDIUMP_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    16x4   %4 = (float16)tex %3 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16     %5 = load_const (0x3800 = 0.500000)
    16x2   %6 = fmul %4.xy, %5 (0.500000).xx
    16     %7 = fmul %4.z, %5 (0.500000)
    16x4   %8 = (float16)tex %3 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16     %9 = load_const (0x3400 = 0.250000)
    16x2  %10 = fmul %8.xy, %9 (0.250000).xx
    16    %11 = fmul %8.z, %9 (0.250000)
    16x2  %12 = fadd %6, %10
    16    %13 = fadd %7, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %18 = load_const (0x00000000)
    32    %19 = load_const (0x3f800000 = 1.000000)
    32x4  %20 = vec4 %14, %15, %16, %19 (0x3f800000)
    16x4  %21 = f2fmp %20
                @store_output (%21, %18 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %22 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %25 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %26 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %27 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %28 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %29 = load_const (0x00000000 = 0.000000)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = load_const (0x00000000 = 0.000000)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = load_const (0x00000000 = 0.000000)
    32    %34 = load_const (0x00000000 = 0.000000)
    32    %35 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
    /// A 16-bit look-up whose every use is an `f2f32` becomes a 32-bit
    /// one (`fuse_tex_instr`); the conversions stay for
    /// nir_opt_algebraic. gm2_fclane_2 (fragment), Mesa's print before and
    /// after `pan_nir_fuse_io_cvt`.
    #[test]
    fn a_look_up_takes_the_size_its_uses_convert_to() {
        parse::check(Stage::Fragment, FUSE_BEFORE, Some(FUSE_AFTER), &mut fuse_io_cvt);
    }

    const FUSE_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D s0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D s1 (1, 1, 1)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec4 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xyzw, 1, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR2 (VARYING_SLOT_VAR2.xy, 2, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000020 = 0.000000 = 32)
    32x2   %4 = @load_var_buf_pan (%3 (0x20), %0) (src_type=float32, io location=34 slots=1)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x4   %6 = @load_var_buf_pan (%5 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32x2   %7 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x2   %8 = vec2 %6.x, %6.y
    16x4   %9 = (float16)tex %7 (0x20001800, 0x0) (texture_handle), %8 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    32    %10 = f2f32 %9.x
    32    %11 = f2f32 %9.y
    32    %12 = f2f32 %9.z
    32    %13 = f2f32 %9.w
    32    %14 = fadd %2.w, %2.x
    32    %15 = fadd %4.x, %2.y
    32    %16 = fadd %4.y, %2.z
    32x2  %17 = load_const (0x20011801, 0x00000000) = (536942593, 0)
    32x2  %18 = vec2 %6.z, %6.w
    16x4  %19 = (float16)tex %17 (0x20011801, 0x0) (texture_handle), %18 (backend1), 67108865 (texture), 50331649 (sampler), backend_flags=0x20, 2D
    32    %20 = f2f32 %19.x
    32    %21 = f2f32 %19.y
    32    %22 = f2f32 %19.z
    32    %23 = fadd %14, %20
    32    %24 = fadd %15, %21
    32    %25 = fadd %16, %22
    32    %26 = fmul %23, %10
    32    %27 = fmul %24, %11
    32    %28 = fmul %25, %12
    32    %29 = fmul %2.x, %2.x
    32    %30 = load_const (0xbe99999a = -0.300000)
    32    %31 = fadd %13, %30 (-0.300000)
    32    %32 = fadd %31, %29
    16    %33 = f2fmp %26
    16    %34 = f2fmp %27
    16    %35 = f2fmp %28
    16    %36 = f2fmp %32
    32    %37 = @load_cumulative_coverage_pan
    32    %38 = @atest_pan (%37, %36)
    16x4  %39 = vec4 %33, %34, %35, %36
    64    %40 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%38, %40, %39) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const FUSE_AFTER: &str = r"impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x4   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000020 = 0.000000 = 32)
    32x2   %4 = @load_var_buf_pan (%3 (0x20), %0) (src_type=float32, io location=34 slots=1)
    32     %5 = load_const (0x00000000 = 0.000000)
    32x4   %6 = @load_var_buf_pan (%5 (0x0), %0) (src_type=float32, io location=32 slots=1)
    32x2   %7 = load_const (0x20001800, 0x00000000) = (536877056, 0)
    32x2   %8 = vec2 %6.x, %6.y
    32x4   %9 = (float32)tex %7 (0x20001800, 0x0) (texture_handle), %8 (backend1), 67108864 (texture), 50331648 (sampler), backend_flags=0x20, 2D
    32    %10 = f2f32 %9.x
    32    %11 = f2f32 %9.y
    32    %12 = f2f32 %9.z
    32    %13 = f2f32 %9.w
    32    %14 = fadd %2.w, %2.x
    32    %15 = fadd %4.x, %2.y
    32    %16 = fadd %4.y, %2.z
    32x2  %17 = load_const (0x20011801, 0x00000000) = (536942593, 0)
    32x2  %18 = vec2 %6.z, %6.w
    32x4  %19 = (float32)tex %17 (0x20011801, 0x0) (texture_handle), %18 (backend1), 67108865 (texture), 50331649 (sampler), backend_flags=0x20, 2D
    32    %20 = f2f32 %19.x
    32    %21 = f2f32 %19.y
    32    %22 = f2f32 %19.z
    32    %23 = fadd %14, %20
    32    %24 = fadd %15, %21
    32    %25 = fadd %16, %22
    32    %26 = fmul %23, %10
    32    %27 = fmul %24, %11
    32    %28 = fmul %25, %12
    32    %29 = fmul %2.x, %2.x
    32    %30 = load_const (0xbe99999a = -0.300000)
    32    %31 = fadd %13, %30 (-0.300000)
    32    %32 = fadd %31, %29
    16    %33 = f2fmp %26
    16    %34 = f2fmp %27
    16    %35 = f2fmp %28
    16    %36 = f2fmp %32
    32    %37 = @load_cumulative_coverage_pan
    32    %38 = @atest_pan (%37, %36)
    16x4  %39 = vec4 %33, %34, %35, %36
    64    %40 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%38, %40, %39) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
    const RES_TWO_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex1 (1, 1, 1)
decl_var shader_in INTERP_MODE_SMOOTH none mediump vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    16x4   %6 = (float16)tex %5 (coord), 0 (texture), 0 (sampler), 2D
    16x2   %7 = fmul %6.xy, %0 (0.500000).xx
    16     %8 = fmul %6.z, %0 (0.500000)
    16x4   %9 = (float16)tex %5 (coord), 1 (texture), 1 (sampler), 2D
    16x2  %10 = fmul %9.xy, %1 (0.250000).xx
    16    %11 = fmul %9.z, %1 (0.250000)
    16x2  %12 = fadd %7, %10
    16    %13 = fadd %8, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = load_const (0x3f800000 = 1.000000)
    32x4  %18 = vec4 %14, %15, %16, %17 (0x3f800000)
    32    %19 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %20 = load_const (0x00000000)
                @store_output (%18, %20 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = load_const (0x00000000 = 0.000000)
    32    %25 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
    const RES_TWO_AFTER: &str = r"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    32     %2 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec2)
    32     %3 = load_const (0x00000000)
    32x2   %4 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %5 = @load_interpolated_input (%4, %3 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)  // VARYING_SLOT_VAR0
    16x4   %6 = (float16)tex %5 (coord), 67108864 (texture), 50331648 (sampler), 2D
    16x2   %7 = fmul %6.xy, %0 (0.500000).xx
    16     %8 = fmul %6.z, %0 (0.500000)
    16x4   %9 = (float16)tex %5 (coord), 67108865 (texture), 50331649 (sampler), 2D
    16x2  %10 = fmul %9.xy, %1 (0.250000).xx
    16    %11 = fmul %9.z, %1 (0.250000)
    16x2  %12 = fadd %7, %10
    16    %13 = fadd %8, %11
    32    %14 = f2f32 %12.x
    32    %15 = f2f32 %12.y
    32    %16 = f2f32 %13
    32    %17 = load_const (0x3f800000 = 1.000000)
    32x4  %18 = vec4 %14, %15, %16, %17 (0x3f800000)
    32    %19 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32    %20 = load_const (0x00000000)
                @store_output (%18, %20 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
    32    %21 = deref_var &gl_FragData[1] (shader_out vec4)
    32    %22 = load_const (0x00000000 = 0.000000)
    32    %23 = deref_var &gl_FragData[2] (shader_out vec4)
    32    %24 = load_const (0x00000000 = 0.000000)
    32    %25 = deref_var &gl_FragData[3] (shader_out vec4)
    32    %26 = load_const (0x00000000 = 0.000000)
    32    %27 = deref_var &gl_FragData[4] (shader_out vec4)
    32    %28 = load_const (0x00000000 = 0.000000)
    32    %29 = deref_var &gl_FragData[5] (shader_out vec4)
    32    %30 = load_const (0x00000000 = 0.000000)
    32    %31 = deref_var &gl_FragData[6] (shader_out vec4)
    32    %32 = load_const (0x00000000 = 0.000000)
    32    %33 = deref_var &gl_FragData[7] (shader_out vec4)
    32    %34 = load_const (0x00000000 = 0.000000)
                // succs: b1
    block b1:
}
";
    const RES_TXF_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none highp sampler3D vol (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp float zz (1, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 fragColor (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f000000 = 0.500000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = load_const (0x00000000, 0x00000000)
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32     %7 = fmul %6.x, %0 (0.500000)
    32     %8 = fmul %6.y, %0 (0.500000)
    32     %9 = fadd %7, %0 (0.500000)
    32    %10 = fadd %8, %0 (0.500000)
    32    %11 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x3  %12 = (int32)txs %1 (0x0) (lod), 0 (texture), 3D
    32    %13 = i2f32 %12.z
    32    %14 = fmul %11, %13
    32    %15 = f2i32 %14
    32x3  %16 = vec3 %9, %10, %11
    32x4  %17 = (float32)tex %16 (coord), 0 (texture), 0 (sampler), 3D
    32x4  %18 = (float32)txl %16 (coord), %1 (0.000000) (lod), 0 (texture), 0 (sampler), 3D
    32x3  %19 = vec3 %2 (0x0, 0x0).x, %2 (0x0, 0x0).y, %15
    32x4  %20 = (float32)txf %19 (coord), %1 (0x0) (lod), 0 (texture), 3D
    32    %21 = load_const (0x3b808081 = 0.003922)
    32    %22 = fmul %13, %21 (0.003922)
    32x4  %23 = vec4 %17.x, %18.x, %20.z, %22
    32    %24 = deref_var &fragColor (shader_out highp vec4)
    32    %25 = load_const (0x00000000)
                @store_output (%23, %25 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
                // succs: b1
    block b1:
}
";
    const RES_TXF_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x3f000000 = 0.500000)
    32     %1 = load_const (0x00000000 = 0.000000)
    32x2   %2 = load_const (0x00000000, 0x00000000)
    32     %3 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    32     %7 = fmul %6.x, %0 (0.500000)
    32     %8 = fmul %6.y, %0 (0.500000)
    32     %9 = fadd %7, %0 (0.500000)
    32    %10 = fadd %8, %0 (0.500000)
    32    %11 = @load_ubo (%1 (0x0), %1 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32x3  %12 = (int32)txs %1 (0x0) (lod), 67108864 (texture), 3D
    32    %13 = i2f32 %12.z
    32    %14 = fmul %11, %13
    32    %15 = f2i32 %14
    32x3  %16 = vec3 %9, %10, %11
    32x4  %17 = (float32)tex %16 (coord), 67108864 (texture), 50331648 (sampler), 3D
    32x4  %18 = (float32)txl %16 (coord), %1 (0.000000) (lod), 67108864 (texture), 50331648 (sampler), 3D
    32x3  %19 = vec3 %2 (0x0, 0x0).x, %2 (0x0, 0x0).y, %15
    32x4  %20 = (float32)txf %19 (coord), %1 (0x0) (lod), 67108864 (texture), 3D
    32    %21 = load_const (0x3b808081 = 0.003922)
    32    %22 = fmul %13, %21 (0.003922)
    32x4  %23 = vec4 %17.x, %18.x, %20.z, %22
    32    %24 = deref_var &fragColor (shader_out highp vec4)
    32    %25 = load_const (0x00000000)
                @store_output (%23, %25 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1, xfb())  // fragColor
                // succs: b1
    block b1:
}
";

    /// The vertex shader `gl_Position = a_pos;` at the `ssa` point, as
    /// Mesa prints it (algfold_189_half), with `extra` lines before the
    /// store and `decls` more declarations.
    fn vs(decls: &str, extra: &str) -> &'static str {
        let t = std::format!(
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
{decls}impl main {{
    block b0:  // preds:
    32    %0 = deref_var &gl_Position (shader_out highp vec4)
    32    %1 = deref_var &a_pos (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
{extra}               @store_deref (%0, %2) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
        );
        std::boxed::Box::leak(t.into_boxed_str())
    }

    /// The places of two varyings the link leaves where they are: VAR0 and
    /// VAR1, each a vec4 of its own slot.
    const IN_PLACE: [link_varyings::Place; 2] = [in_place(0), in_place(1)];

    const fn in_place(n: i32) -> link_varyings::Place {
        let location = link_varyings::VARYING_SLOT_VAR0 + n;
        link_varyings::Place {
            temp: location,
            fin: link_varyings::Final { location, frac: 0, comps: 4, packed: false },
        }
    }

    /// The fragment shader `gl_FragColor = <expr>;` at the `ssa` point
    /// (alu_fsat's print with its input declared), reading the highp
    /// varyings `v` (VAR0) and, with `w`, `w` (VAR1): `expr` is the value
    /// stored, `%2` the load of `v` and `%4` the load of `w`.
    fn fs(w: bool, extra: &str, value: &str) -> &'static str {
        let decl_w = if w {
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)\n"
        } else {
            ""
        };
        let load_w = if w {
            "    32    %3 = deref_var &w (shader_in highp vec4)\n    32x4  %4 = @load_deref (%3) (access=none)\n"
        } else {
            ""
        };
        let t = std::format!(
            "decl_var shader_in INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
{decl_w}decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {{
    block b0:  // preds:
    32    %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32    %1 = deref_var &v (shader_in highp vec4)
    32x4  %2 = @load_deref (%1) (access=none)
{load_w}{extra}               @store_deref (%0, {value}) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
        );
        std::boxed::Box::leak(t.into_boxed_str())
    }

    /// `gl_FragColor = v;`
    fn fs_v() -> &'static str {
        fs(false, "", "%2")
    }

    /// The link facts of a program whose varyings are highp vec4s at VAR0
    /// and VAR1 in both stages, or with `None` the precisions not known.
    fn opts<'o>(fs_precision: Option<&'o [(u8, u8)]>) -> Options<'o> {
        const VS_PRECISION: [(u8, u8, u8); 2] = [(32, 0, 1), (33, 0, 1)];
        Options {
            arch: 10,
            link: VaryingLink { fs_precision, vs_precision: Some(&VS_PRECISION), places: Some(&IN_PLACE) },
        }
    }

    const HIGHP: Option<&[(u8, u8)]> = Some(&[(32, 1), (33, 1)]);

    fn run(text: &'static str, fs: Option<&'static str>, o: &Options) -> Result<(), PassError> {
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, text);
        let mut fbuf = vec![0u8; 1 << 22];
        let farena = Arena::new(&mut fbuf);
        let mut fsh = fs.map(|t| parse::shader(&farena, Stage::Fragment, t));
        vertex(&mut sh, fsh.as_mut(), Variant::Position, o, None)
    }

    fn refused(pass: &'static str, shape: &'static str) -> Result<(), PassError> {
        Err(PassError::Refused { pass, shape })
    }

    #[test]
    fn the_plain_position_goes_through() {
        assert_eq!(run(vs("", ""), None, &opts(HIGHP)), Ok(()));
    }

    #[test]
    fn an_op_outside_reachable_is_refused() {
        let t = vs("", "    32x4  %3 = bit_count %2\n");
        assert_eq!(
            run(t, None, &opts(HIGHP)),
            refused("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
        );
    }

    /// The same store twice: `nir_opt_copy_prop_vars` removes the second
    /// (the output already holds the value), and the shader is the plain
    /// position's.
    #[test]
    fn an_output_stored_twice_goes_through() {
        let t = vs("", "               @store_deref (%0, %2) (wrmask=xyzw, access=none)\n");
        assert_eq!(run(t, None, &opts(HIGHP)), Ok(()));
    }

    /// A varying the fragment shader does not declare keeps location -1
    /// (`remove_unused_shader_inputs_and_outputs` would make it a
    /// temporary).
    /// An output the link does not pair (location -1, printed `~0`)
    /// becomes a temporary (`remove_unused_shader_inputs_and_outputs`)
    /// whose store goes: the shader is the plain position's.
    #[test]
    fn an_unpaired_output_goes_away() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (~0, 0, 0)\n",
            "    32    %3 = deref_var &v (shader_out highp vec4)\n               @store_deref (%3, %2) (wrmask=xyzw, access=none)\n",
        );
        let printed = |text: &'static str| {
            let mut buf = vec![0u8; 1 << 22];
            let arena = Arena::new(&mut buf);
            let mut sh = parse::shader(&arena, Stage::Vertex, text);
            vertex(&mut sh, None, Variant::Position, &opts(HIGHP), None).map(|_| parse::printed(&mut sh))
        };
        let plain = printed(vs("", "")).expect("the plain position goes through");
        assert_eq!(printed(t), Ok(plain));
    }

    fn varying(extra: &str) -> &'static str {
        vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)\n",
            &std::format!("    32    %3 = deref_var &v (shader_out highp vec4)\n{extra}"),
        )
    }

    const STORE_V: &str = "               @store_deref (%3, %2) (wrmask=xyzw, access=none)\n";

    #[test]
    fn unknown_fragment_precisions_are_refused() {
        assert_eq!(
            run(varying(STORE_V), Some(fs_v()), &opts(None)),
            refused("nir_link_varying_precision", "the fragment shader's input precisions are not known")
        );
    }

    #[test]
    fn an_unknown_fragment_shader_is_refused() {
        assert_eq!(
            run(varying(STORE_V), None, &opts(HIGHP)),
            refused("nir_opt_varyings", "the fragment shader is not known")
        );
    }

    #[test]
    fn a_varying_of_the_position_goes_through() {
        assert_eq!(run(varying(STORE_V), Some(fs_v()), &opts(HIGHP)), Ok(()));
    }

    #[test]
    fn unknown_final_places_are_refused() {
        let mut o = opts(HIGHP);
        o.link.places = None;
        assert_eq!(
            run(varying(STORE_V), Some(fs_v()), &o),
            refused("gl_nir_link_varyings", "a varying whose final place is not known")
        );
    }

    /// The final places sort the outputs again: a vec3 and a vec4 the link
    /// paired in that order (VAR0, VAR1) end vec4 first (VAR0, VAR1:
    /// gm2_nbshrf_8, Mesa's prints at the `ssa` point and after
    /// `nir_lower_io_vars_to_temporaries`), and `nir_lower_io_passes`'
    /// `nir_sort_variables_by_location` puts them in that order, the derefs
    /// with them.
    #[test]
    fn the_final_places_sort_the_outputs() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec3 vn (VARYING_SLOT_VAR0.xyz, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 vp (VARYING_SLOT_VAR1.xyzw, 0, 0)\n",
            "    32    %3 = deref_var &vn (shader_out highp vec3)
    32x3  %4 = mov %2.xyz
               @store_deref (%3, %4) (wrmask=xyz, access=none)
    32    %5 = deref_var &vp (shader_out highp vec4)
               @store_deref (%5, %2) (wrmask=xyzw, access=none)\n",
        );
        let place = |temp, location, comps| link_varyings::Place {
            temp,
            fin: link_varyings::Final { location, frac: 0, comps, packed: false },
        };
        let places = [place(32, 33, 3), place(33, 32, 4)];
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, t);
        assert_eq!(link_varyings::assign_final_varying_locations(&mut sh, Some(&places)), Ok(true));
        assert_eq!(io_link::sort_variables_by_location(&mut sh, mode::SHADER_OUT), Ok(true));
        let outputs: std::vec::Vec<(&str, i32)> = (0..sh.num_vars())
            .map(super::super::VarId)
            .filter(|&v| sh.var(v).mode == mode::SHADER_OUT)
            .map(|v| (sh.var(v).name, sh.var(v).location))
            .collect();
        assert_eq!(outputs, [("gl_Position", 0), ("vp", 32), ("vn", 33)]);
        assert_eq!(io_link::sort_variables_by_location(&mut sh, mode::SHADER_OUT), Ok(false));
        /* every deref names a variable still in the list */
        for i in sh.block_instrs(sh.start_block()) {
            if let super::super::Kind::Deref(d) = sh.instr(i).kind {
                assert_eq!(sh.var(d.var).mode, d.modes, "{}", sh.var(d.var).name);
            }
        }
    }

    /// A scalar product of a varying by a constant moves into the vertex
    /// shader (`backward_inter_shader_code_motion`): the vertex shader
    /// stores the product, which `nir_opt_algebraic` makes `x + x`.
    #[test]
    fn link_motion_moves_a_product() {
        let f = fs(
            false,
            "    32    %3 = load_const (0x40000000 = 2.000000)\n    32    %4 = fmul %2.x, %3 (2.000000)\n    32x4  %5 = vec4 %4, %4, %4, %4\n",
            "%5",
        );
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, varying(STORE_V));
        let mut fbuf = vec![0u8; 1 << 22];
        let farena = Arena::new(&mut fbuf);
        let mut fsh = parse::shader(&farena, Stage::Fragment, f);
        assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
        let text = parse::printed(&mut sh);
        assert!(text.contains(" = fadd %1.x, %1.x"), "{text}");
    }

    /// A varying of a constant moves into the fragment shader
    /// (`propagate_uniform_expressions`): the vertex shader stores the
    /// position only.
    #[test]
    fn a_constant_varying_leaves_the_vertex_shader() {
        let t = varying(
            "    32x4  %4 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)\n               @store_deref (%3, %4) (wrmask=xyzw, access=none)\n",
        );
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, t);
        let mut fbuf = vec![0u8; 1 << 22];
        let farena = Arena::new(&mut fbuf);
        let mut fsh = parse::shader(&farena, Stage::Fragment, fs_v());
        assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
        let text = parse::printed(&mut sh);
        assert!(!text.contains("VARYING_SLOT_VAR0"), "{text}");
    }

    /// A varying of a uniform is the same in every vertex: it becomes
    /// flat (`tidy_up_convergent_varyings`, `compact_varyings`), which
    /// leaves the vertex shader's store as it is.
    #[test]
    fn a_varying_the_same_in_every_vertex_goes_through() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var uniform INTERP_MODE_NONE none highp vec4 u (~0, 0, 0)\n",
            "    32    %3 = deref_var &v (shader_out highp vec4)
    32    %4 = deref_var &u (uniform highp vec4)
    32x4  %5 = @load_deref (%4) (access=none)
               @store_deref (%3, %5) (wrmask=xyzw, access=none)\n",
        );
        assert_eq!(run(t, Some(fs_v()), &opts(HIGHP)), Ok(()));
    }

    /// Two varyings of the same value (`deduplicate_outputs`): the second
    /// one's store goes, its load reads the first.
    #[test]
    fn two_varyings_of_one_value_become_one() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)\n",
            "    32    %3 = deref_var &v (shader_out highp vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
    32    %4 = deref_var &w (shader_out highp vec4)
               @store_deref (%4, %2) (wrmask=xyzw, access=none)\n",
        );
        let f = fs(true, "    32x4  %5 = fadd %2, %4\n", "%5");
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, t);
        let mut fbuf = vec![0u8; 1 << 22];
        let farena = Arena::new(&mut fbuf);
        let mut fsh = parse::shader(&farena, Stage::Fragment, f);
        assert_eq!(vertex(&mut sh, Some(&mut fsh), Variant::Varying, &opts(HIGHP), None), Ok(()));
        let text = parse::printed(&mut sh);
        assert!(!text.contains("VARYING_SLOT_VAR1"), "{text}");
    }

    /// The point size passes `nir_opt_varyings` untouched and is stored
    /// through an `f2f16` (its slot is 16-bit in the layout,
    /// `pan_nir_resize_varying_io`), which the late passes fold into a
    /// 16-bit constant for the position variant's point size store (as
    /// Mesa's prints of psiz_copy_const).
    #[test]
    fn a_point_size_is_stored_in_16_bits() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp float gl_PointSize (VARYING_SLOT_PSIZ.x, 0, 0)\n",
            "    32    %3 = deref_var &gl_PointSize (shader_out highp float)
    32    %4 = load_const (0x3f800000 = 1.000000)
               @store_deref (%3, %4) (wrmask=x, access=none)\n",
        );
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, t);
        assert_eq!(vertex(&mut sh, None, Variant::Position, &opts(HIGHP), None), Ok(()));
        let text = parse::printed(&mut sh);
        assert!(text.contains("16    %31 = load_const (0x3c00 = 1.000000 = 15360)"), "{text}");
        assert!(text.contains("@store_global_psiz_pan (%31 (0x3c00), %30)"), "{text}");
    }

    // ---- the guards a whole run meets later than an earlier refusal; each
    // called on a shader with its trigger ----

    fn with_shader(f: &mut dyn FnMut(&mut Shader)) {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        f(&mut sh);
    }

    /// A local `float t[2]` filled with constants at constant indices and
    /// read at an index known at run time: Mesa's link makes it a hidden
    /// uniform (`nir_lower_const_arrays_to_uniforms`), which is refused; a
    /// store of a value that is not a constant keeps it a temporary.
    #[test]
    fn a_constant_local_array_is_refused() {
        let text = |value: &str| {
            let t = std::format!(
                "decl_var shader_in INTERP_MODE_NONE none highp vec4 a_pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {{
    decl_var  INTERP_MODE_NONE none highp float[2] t
    block b0:  // preds:
    32    %0 = deref_var &a_pos (shader_in highp vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    32    %2 = load_const (0x00000000 = 0.000000)
    32    %3 = load_const (0x3f800000 = 1.000000)
{value}    32    %5 = deref_var &t (function_temp highp float[2])
    32    %6 = deref_array &(*%5)[0] (function_temp highp float)  // &t[0]
               @store_deref (%6, %4) (wrmask=x, access=none)
    32    %7 = f2i32 %1.x
    32    %8 = deref_array &(*%5)[%7] (function_temp highp float)  // &t[%7]
    32    %9 = @load_deref (%8) (access=none)
    32x4 %10 = vec4 %9, %9, %9, %9
    32   %11 = deref_var &gl_Position (shader_out highp vec4)
               @store_deref (%11, %10) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}}
"
            );
            std::boxed::Box::leak(t.into_boxed_str())
        };
        let guard = |t: &'static str| {
            let mut buf = vec![0u8; 1 << 20];
            let arena = Arena::new(&mut buf);
            let sh = parse::shader(&arena, Stage::Vertex, t);
            no_constant_local_array(&sh, "nir_lower_const_arrays_to_uniforms")
        };
        assert_eq!(
            guard(text("    32    %4 = load_const (0x40000000 = 2.000000)\n")),
            refused(
                "nir_lower_const_arrays_to_uniforms",
                "a constant local array (it becomes a hidden uniform, issue #11939)"
            )
        );
        assert_eq!(guard(text("    32    %4 = fmul %1.y, %3\n")), Ok(()));
    }

    #[test]
    fn the_deref_guards_name_their_triggers() {
        with_shader(&mut |sh| {
            let u = var(sh, mode::UNIFORM, 4, 1, "u");
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let d = b.deref_var(u).unwrap();
            let k = b.imm(32, 0).unwrap();
            let e = b.sh.deref_array_create(d, k).unwrap();
            b.insert(e).unwrap();
            assert_eq!(
                no_array_deref(sh, "nir_lower_indirect_derefs_to_if_else_trees"),
                refused("nir_lower_indirect_derefs_to_if_else_trees", "a deref of an array or matrix element")
            );
        });
        with_shader(&mut |sh| {
            let t = var(sh, mode::FUNCTION_TEMP, 4, 1, "t");
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let d = b.deref_var(t).unwrap();
            let c = b.load_const(32, &[0; 4]).unwrap();
            store(&mut b, d, c, 4, 0xf);
            load(&mut b, d, 4);
            assert_eq!(
                vars_written_once(sh, "nir_opt_dead_write_vars"),
                refused("nir_opt_dead_write_vars", "a variable stored and loaded")
            );
            assert_eq!(
                no_local_variables(sh, "nir_lower_explicit_io"),
                refused("nir_lower_explicit_io", "a local variable left after nir_lower_vars_to_ssa")
            );
            assert_eq!(
                no_deref_left_but_uniform(sh, "gl_nir_lower_buffers"),
                Ok(()),
                "a temporary's deref is not a block's"
            );
        });
        with_shader(&mut |sh| {
            let v = var(sh, mode::SYSTEM_VALUE, 1, 0, "gl_VertexID");
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            b.deref_var(v).unwrap();
            assert_eq!(
                no_deref_left_but_uniform(sh, "gl_nir_lower_buffers"),
                Ok(()),
                "a system value's deref is not a block's"
            );
        });
    }

    /// gl_FragCoord, its later `load_frag_coord` and a `ddy` stop the
    /// guards of the passes that rewrite them in a fragment shader.
    #[test]
    fn the_frag_coord_guards_name_their_triggers() {
        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let sh = &mut sh;
        let v = var(sh, mode::SYSTEM_VALUE, 4, 0, "gl_FragCoord");
        sh.var_mut(v).location = super::super::lower_system_values::SYSTEM_VALUE_FRAG_COORD;
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let d = b.deref_var(v).unwrap();
        b.intrinsic(NirIntrinsic::LoadDeref, 4, 32, &[d], &[Ix::Set(NirIndex::Access, 0)]).unwrap();
        assert_eq!(
            no_wpos_ytransform_trigger(sh, "st_nir_lower_wpos_ytransform"),
            refused("st_nir_lower_wpos_ytransform", "a load of gl_FragCoord")
        );
        assert_eq!(super::super::lower_system_values::lower_system_values(sh), Ok(true));
        assert_eq!(
            no_wpos_ytransform_trigger(sh, "st_nir_lower_wpos_ytransform"),
            refused("st_nir_lower_wpos_ytransform", "a load_frag_coord")
        );
        assert_eq!(
            no_frag_coord(sh, "nir_lower_frag_coord_to_pixel_coord"),
            refused("nir_lower_frag_coord_to_pixel_coord", "a load_frag_coord (gl_FragCoord)")
        );

        let mut buf = vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let sh = &mut sh;
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x = b.imm_f32(1.0).unwrap();
        b.intrinsic(NirIntrinsic::Ddy, 1, 32, &[x], &[]).unwrap();
        assert_eq!(
            no_wpos_ytransform_trigger(sh, "st_nir_lower_wpos_ytransform"),
            refused("st_nir_lower_wpos_ytransform", "a ddy (its source takes the y transform)")
        );
        assert_eq!(no_frag_coord(sh, "nir_lower_frag_coord_to_pixel_coord"), Ok(()));
    }

    #[test]
    fn the_alu_guards_name_their_triggers() {
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let x = b.imm(32, 1).unwrap();
            let y = b.imm(32, 2).unwrap();
            let v = b.alu(NirOp::Vec2, &[x.into(), y.into()]).unwrap();
            b.alu(NirOp::Pack64_2x32, &[v.into()]).unwrap();
            assert_eq!(no_pack_op(sh, "nir_lower_pack"), refused("nir_lower_pack", "a pack or unpack operation"));
            assert_eq!(no_64bit_value(sh, "nir_lower_int64"), refused("nir_lower_int64", "a 64-bit value"));
            assert_eq!(int64_native(sh, "nir_lower_int64"), Ok(()));
        });
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let x = b.imm(64, 1).unwrap();
            /* a 64-bit mov has no lowering class: it stays */
            b.alu(NirOp::Mov, &[x.into()]).unwrap();
            assert_eq!(int64_native(sh, "nir_lower_int64"), Ok(()));
            let mut b = Builder::at(sh, at);
            b.alu(NirOp::Imul, &[x.into(), x.into()]).unwrap();
            assert_eq!(
                int64_native(sh, "nir_lower_int64"),
                refused("nir_lower_int64", "a 64-bit operation it lowers (only iadd and isub stay on v10)")
            );
        });
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let x = b.imm(32, 1).unwrap();
            b.alu(NirOp::BitfieldReverse, &[x.into()]).unwrap();
            assert_eq!(
                no_lower_alu_op(sh, "nir_lower_alu"),
                refused("nir_lower_alu", "a bit-count or bit-reverse operation")
            );
        });
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let x = b.imm(32, 7).unwrap();
            b.alu(NirOp::UmulHigh, &[x.into(), x.into()]).unwrap();
            assert_eq!(
                no_lower_alu_op(sh, "nir_lower_alu"),
                refused("nir_lower_alu", "a umul_high (the lowering of a multiply-high is not ported)")
            );
        });
    }

    #[test]
    fn a_mediump_varying_load_is_refused_by_the_fusion_when_every_use_converts_it() {
        let load = |b: &mut Builder| {
            let off = b.imm(32, 0).unwrap();
            let bary = b.intrinsic(NirIntrinsic::LoadBarycentricPixel, 0, 32, &[], &[]).unwrap();
            let io =
                super::super::IoSemantics { location: 32, num_slots: 1, medium_precision: true, ..Default::default() };
            b.intrinsic(NirIntrinsic::LoadVarBufPan, 4, 32, &[off, bary], &[Ix::Io(io)]).unwrap()
        };
        /* a use other than a conversion: uses_are_all_cvt is false
         * (pan_nir_fuse_io_cvt.c:30-39) */
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let v = load(&mut b);
            b.alu(NirOp::Fadd, &[v.into(), v.into()]).unwrap();
            assert_eq!(fuse_io_cvt(sh), Ok(false));
        });
        /* its only use an f2f16: Mesa loads at 16 bits */
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let v = load(&mut b);
            b.alu(NirOp::F2f16, &[v.into()]).unwrap();
            assert_eq!(
                fuse_io_cvt(sh).map(|_| ()),
                refused("pan_nir_fuse_io_cvt", "a mediump varying load whose every use converts it")
            );
        });
    }

    #[test]
    fn the_store_guards_name_their_triggers() {
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let v = b.load_const(32, &[0; 4]).unwrap();
            let a = b.imm(64, 0).unwrap();
            b.intrinsic(
                NirIntrinsic::StoreGlobal,
                4,
                0,
                &[v, a],
                &[Ix::Set(NirIndex::WriteMask, 0b101), Ix::Set(NirIndex::AlignMul, 4)],
            )
            .unwrap();
            assert_eq!(
                contiguous_write_masks(sh, "nir_lower_wrmasks"),
                refused("nir_lower_wrmasks", "a store with a hole in its write mask")
            );
            assert_eq!(
                full_store_masks(sh, "nir_opt_shrink_stores"),
                refused("nir_opt_shrink_stores", "a store of more components than it writes")
            );
        });
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let x = b.imm(32, 1).unwrap();
            let off = b.alu(NirOp::Iadd, &[x.into(), x.into()]).unwrap();
            let v = b.imm(32, 0).unwrap();
            b.intrinsic(NirIntrinsic::StoreOutput, 1, 0, &[v, off], &[Ix::Set(NirIndex::WriteMask, 1)]).unwrap();
            assert_eq!(
                constant_io_offsets(sh, "nir_lower_io_indirect_loads"),
                refused("nir_lower_io_indirect_loads", "an IO access at a run-time offset")
            );
        });
    }

    /// An `if` with nothing in it that has an effect goes
    /// (`node_is_dead`, nir_opt_dead_cf.c:160-260): the blocks around it
    /// become one.
    #[test]
    fn an_if_without_effect_goes() {
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let o = b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 1, 32, &[], &[]).unwrap();
            let z = b.imm(32, 0).unwrap();
            let c = b.alu(NirOp::Ine, &[o.into(), z.into()]).unwrap();
            let nif = b.push_if(c).unwrap();
            b.pop_if(nif);
            assert_eq!(opt_dead_cf::opt_dead_cf(sh), Ok(true));
            assert!(sh.one_block("test").is_ok());
        });
    }

    /// A 1-bit loop header phi: its source from before the loop, a
    /// constant already made 32-bit, gives the size; the back-edge
    /// source, still 1-bit, becomes an `i2i32` of it at the end of the
    /// loop body (`lower_phi_instr`, pan_nir_lower_bool_to_bitsize.c:
    /// 233-267), which then reads the 32-bit `ieq_pan`. Traced by hand
    /// through Mesa 26.2.1's source.
    #[test]
    fn a_boolean_loop_phi_takes_its_first_sized_source() {
        const BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    1     %1 = load_const (false)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        1     %2 = phi b0: %1 (false), b4: %3
                   // succs: b2 b3
        if %2 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        1     %3 = ieq %0 (0x0), %0 (0x0)
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
        const AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000000)
    32    %1 = load_const (0x00000000)
               // succs: b1
    loop {
        block b1:  // preds: b0 b4
        32    %2 = phi b0: %1 (0x0), b4: %4
                   // succs: b2 b3
        if %2 {
            block b2:// preds: b1
            break
            // succs: b5
        } else {
            block b3:  // preds: b1, succs: b4
        }
        block b4:  // preds: b3
        32    %3 = ieq_pan %0 (0x0), %0 (0x0)
        32    %4 = i2i32 %3
                   // succs: b1
    }
    block b5:  // preds: b2, succs: b6
    block b6:
}
";
        parse::check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_bool_to_bitsize);
    }

    /// An `if` of a constant becomes the side it takes, the blocks before
    /// and after it one block (the IDVS variant's `nir_opt_dead_cf`,
    /// algfold_189_half).
    #[test]
    fn a_constant_if_becomes_its_side() {
        const BEFORE: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = load_const (0xffffffff = -nan = -1 = 4294967295)
               // succs: b1 b2
    if %1 (0xffffffff) {
        block b1:  // preds: b0
        32    %2 = @load_idvs_output_buf_index_pan
        32    %3 = iadd %2, %0 (0x1)
                   // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2
    32    %4 = load_const (0x00000002 = 0.000000)
               // succs: b4
    block b4:
}
";
        const AFTER: &str = r"impl main {
    block b0:  // preds:
    32    %0 = load_const (0x00000001)
    32    %1 = load_const (0xffffffff = -nan = -1 = 4294967295)
    32    %2 = @load_idvs_output_buf_index_pan
    32    %3 = iadd %2, %0 (0x1)
    32    %4 = load_const (0x00000002 = 0.000000)
               // succs: b1
    block b1:
}
";
        parse::check(Stage::Vertex, BEFORE, Some(AFTER), &mut opt_dead_cf::opt_dead_cf);
    }

    /// A 32-bit `bcsel` of a 16-bit comparison takes an `i2i32` of it
    /// (`resize_bool_alu_source`). deqp_arith_op_selection_select_fs_highp
    /// (fragment), its pan_nir_lower_bool_to_bitsize.
    #[test]
    fn a_bcsel_condition_takes_the_size_of_its_value() {
        const BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xy, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x2   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x4   %4 = @load_var_buf_pan (%3 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %5 = f2f16 %4.z
    16     %6 = load_const (0x0000 = 0.000000)
    1      %7 = flt %6 (0.000000), %5 // preserve:inf
    32     %8 = bcsel %7, %2.x, %2.y
    16     %9 = f2f16 %8
    16    %10 = load_const (0x3c00 = 1.000000)
    16x2  %11 = vec2 %9, %6 (0x0)
    16    %12 = load_const (0x3800 = 0.500000)
    16x2  %13 = ffma %11, %12 (0.500000).xx, %12 (0.500000).xx
    32    %14 = @load_cumulative_coverage_pan
    32    %15 = @atest_pan (%14, %10 (1.000000))
    16x4  %16 = vec4 %13.x, %13.y, %12 (0x3800), %10 (0x3c00)
    64    %17 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%15, %17, %16) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
        const AFTER: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR1 (VARYING_SLOT_VAR1.xy, 1, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %1 = load_const (0x00000010 = 0.000000 = 16)
    32x2   %2 = @load_var_buf_pan (%1 (0x10), %0) (src_type=float32, io location=33 slots=1)
    32     %3 = load_const (0x00000000 = 0.000000)
    32x4   %4 = @load_var_buf_pan (%3 (0x0), %0) (src_type=float32, io location=32 slots=1)
    16     %5 = f2f16 %4.z
    16     %6 = load_const (0x0000 = 0.000000)
    16     %7 = flt_pan %6 (0.000000), %5 // preserve:inf
    32     %8 = i2i32 %7
    32     %9 = bcsel_pan %8, %2.x, %2.y
    16    %10 = f2f16 %9
    16    %11 = load_const (0x3c00 = 1.000000)
    16x2  %12 = vec2 %10, %6 (0x0)
    16    %13 = load_const (0x3800 = 0.500000)
    16x2  %14 = ffma %12, %13 (0.500000).xx, %13 (0.500000).xx
    32    %15 = @load_cumulative_coverage_pan
    32    %16 = @atest_pan (%15, %11 (1.000000))
    16x4  %17 = vec4 %14.x, %14.y, %13 (0x3800), %11 (0x3c00)
    64    %18 = @load_blend_descriptor_pan (base=0)
                @blend_pan (%16, %18, %17) (io location=FRAG_RESULT_DATA0 slots=1, src_type=float16)
                // succs: b1
    block b1:
}
";
        parse::check(Stage::Fragment, BEFORE, Some(AFTER), &mut lower_bool_to_bitsize);
    }
}
