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
use super::link_uniforms::{self, UniformArrays};
use super::link_varyings;
use super::lower_samplers::{self, Bindings};
use super::nir_builder::scalar_chase_movs;
use super::opt_sink::move_options as mv;
use super::{
    io_fs, lower_alu_width, lower_bit_size, lower_flrp, lower_load_const_to_scalar, lower_mediump_io,
    lower_packed_varyings, lower_tex, lower_undef_to_zero, lower_vars_to_ssa, metadata, mode, opt_constant_folding,
    opt_copy_prop, opt_cse, opt_dce, opt_load_store_vectorize, opt_move, opt_shrink_vectors, opt_sink, opt_undef,
    opt_vectorize, pan_lower_tex, remove_dead_variables, search, AluType, Builder, CfKind, Cursor, DerefType, InstrId,
    Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage, TexSrcType,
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
        progress |= run.guard(sh, "nir_opt_find_array_copies", no_array_store)?;
        progress |= run.guard(sh, "nir_opt_copy_prop_vars", vars_written_once)?;
        progress |= run.guard(sh, "nir_opt_dead_write_vars", vars_written_once)?;
        run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
        run.guard(sh, "nir_lower_pack", no_pack_op)?;
        progress |= run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= run.guard(sh, "nir_opt_remove_phis", no_phi)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        /* nir_opt_loop made no progress: its clean-up is not run */
        progress |= run.guard(sh, "nir_opt_loop", no_loop)?;
        progress |= run.guard(sh, "nir_opt_if", no_if)?;
        progress |= run.guard(sh, "nir_opt_dead_cf", no_if)?;
        progress |= run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= run.guard(sh, "nir_opt_peephole_select", no_if)?;
        progress |= run.guard(sh, "nir_opt_phi_precision", no_phi)?;
        progress |= run.pass(sh, "nir_opt_algebraic", algebraic)?;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.pass(sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
        progress |= run.guard(sh, "nir_opt_peephole_select", no_if)?;
        progress |= run.guard(sh, "nir_opt_loop_unroll", no_loop)?;
        if !progress {
            break;
        }
    }
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.guard(sh, "nir_lower_var_copies", no_copy_deref)?;
    Ok(())
}

/// `bi_optimize_loop` (bifrost_nir.c:202-276) for v10, with or without
/// `nir_opt_find_array_copies` (`allow_copies`).
fn bi_optimize_loop(run: &mut Run, sh: &mut Shader, allow_copies: bool) -> R<()> {
    loop {
        let mut progress = false;
        progress |= run.guard(sh, "nir_split_array_vars", no_array_deref)?;
        progress |= run.guard(sh, "nir_shrink_vec_array_vars", no_array_deref)?;
        progress |= run.guard(sh, "nir_opt_deref", no_array_deref)?;
        progress |= run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
        progress |= run.guard(sh, "nir_lower_wrmasks", contiguous_write_masks)?;
        if allow_copies {
            progress |= run.guard(sh, "nir_opt_find_array_copies", no_array_store)?;
        }
        progress |= run.guard(sh, "nir_opt_copy_prop_vars", vars_written_once)?;
        progress |= run.guard(sh, "nir_opt_dead_write_vars", vars_written_once)?;
        progress |= run.guard(sh, "nir_opt_combine_stores", vars_written_once)?;
        progress |= run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
        progress |= run.pass(sh, "nir_opt_vectorize", opt_vectorize::opt_vectorize)?;
        progress |= run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= run.pass(sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= run.guard(sh, "nir_opt_peephole_select", idvs_ifs_only)?;
        progress |= run.guard(sh, "nir_opt_idiv_const", no_int_division)?;
        progress |= run.pass(sh, "nir_opt_algebraic", algebraic)?;
        progress |= run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= run.guard(sh, "nir_opt_dead_cf", no_constant_if)?;
        progress |= run.guard(sh, "nir_opt_loop", no_loop)?;
        progress |= run.guard(sh, "nir_opt_if", idvs_ifs_only)?;
        progress |= run.guard(sh, "nir_opt_phi_to_bool", no_phi)?;
        progress |= run.guard(sh, "nir_opt_loop_unroll", no_loop)?;
        progress |= run.guard(sh, "nir_opt_remove_phis", no_phi)?;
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

// ---- the fragment shader's side of the link ----

/// The most varyings a fragment shader reads here.
pub const MAX_READS: usize = 32;

/// What the link's `nir_opt_varyings` reads of a fragment shader
/// ([`fragment_reads`]).
#[derive(Clone, Copy, Debug)]
pub struct FragmentReads {
    /// The components of each varying it loads: (`VARYING_SLOT_*`, mask),
    /// the first `n`.
    pub reads: [(u8, u8); MAX_READS],
    pub n: usize,
    /// Whether the link may move one of its instructions into the vertex
    /// shader ([`io_link::may_move_backward`]).
    pub may_move: bool,
}

/// What the link's `nir_opt_varyings` reads of the fragment shader `sh`
/// (at the `ssa` point), for the vertex shader's [`VaryingLink::reads`]:
/// the fragment shader's link passes up to `nir_opt_varyings` as far as
/// they decide which input components stay loaded: the rest of its link
/// `gl_nir_opts` (gl_nir_link_varyings.c:4175), the final places of its
/// varyings (`places`, [`final_places`]), `nir_lower_io` with its
/// clean-up (`nir_lower_io_passes`, nir_lower_io.c:1468-1484), then
/// `nir_lower_io_to_scalar` of the inputs and `gl_nir_opts` again
/// (nir_opt_varyings_bulk, nir_opt_varyings.c:6201-6215). Left out:
/// `nir_lower_io_vars_to_temporaries` of the colour output and
/// `nir_opt_move_to_top` of the input loads, which move instructions but
/// keep or drop none. The reads are the components of the
/// `load_interpolated_input`s left: (`VARYING_SLOT_*`, mask) pairs at the
/// final places, where the vertex shader's outputs are too, and
/// whether the link may move an instruction of it into the vertex shader
/// (`backward_inter_shader_code_motion`). `sh` is changed. Refused: an
/// operation outside `REACHABLE` (an int conversion), whose transforms
/// the tables leave out ([`reachable_only`]).
pub fn fragment_reads(sh: &mut Shader, places: Option<&[link_varyings::Place]>) -> R<FragmentReads> {
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::fragment_reads", "a vertex shader");
    }
    reachable_only(sh)?;
    let mut trace: Trace = None;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    gl_nir_opts(&mut run, sh, 3)?;
    final_places(&mut run, sh, places)?;
    io_link::lower_io(sh, TypeSize::Vec4)?;
    opt_constant_folding::opt_constant_folding(sh)?;
    lower_vars_to_ssa::lower_vars_to_ssa(sh)?;
    opt_dce::opt_dce(sh)?;
    io_link::lower_io_to_scalar(sh, mode::SHADER_IN)?;
    gl_nir_opts(&mut run, sh, 0)?;
    let (reads, n) = varying_components(sh, NirIntrinsic::LoadInterpolatedInput)?;
    let may_move = io_link::may_move_backward(sh)?;
    Ok(FragmentReads { reads, n, may_move })
}

/// The varying components the `op` intrinsics of `sh` (input loads or
/// output stores) access: (`VARYING_SLOT_*`, mask) pairs by location, in
/// program order; built-in locations are left out.
fn varying_components(sh: &Shader, op: NirIntrinsic) -> R<([(u8, u8); MAX_READS], usize)> {
    let mut out = [(0u8, 0u8); MAX_READS];
    let mut n = 0;
    let mut full = false;
    each(sh, &mut |i| {
        let Kind::Intrinsic { op: o, num_components, .. } = sh.instr(i).kind else { return Ok(()) };
        if o != op {
            return Ok(());
        }
        let loc = sh.io_semantics(i).unwrap_or_default().location;
        if loc < io_link::VARYING_SLOT_VAR0 {
            return Ok(());
        }
        let c = sh.index(i, NirIndex::Component).unwrap_or(0);
        let mask = if op == NirIntrinsic::StoreOutput {
            (sh.index(i, NirIndex::WriteMask).unwrap_or(0) << c) as u8
        } else {
            (((1u32 << num_components) - 1) << c) as u8
        };
        match out[..n].iter_mut().find(|x| x.0 == loc) {
            Some(x) => x.1 |= mask,
            None if n < MAX_READS => {
                out[n] = (loc, mask);
                n += 1;
            }
            None => full = true,
        }
        Ok(())
    })?;
    if full {
        return refuse("pipeline::fragment_reads", "more than 32 varyings");
    }
    Ok((out, n))
}

// ---- the vertex shader ----

/// The vertex shader `sh`, at the `ssa` point, through Mesa's passes to
/// the NIR the selection of `variant` takes (`snir::select::vs_variant`).
/// `sh` is consumed: the IDVS variants are compiled from two copies, so the
/// caller runs this once per variant, on a fresh translation each time (the
/// passes are deterministic, so both runs reach the same shader before the
/// copy).
pub fn vertex(sh: &mut Shader, variant: Variant, opts: &Options, trace: Trace) -> R<()> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Vertex {
        return refuse("pipeline::vertex", "a fragment shader");
    }
    reachable_only(sh)?;
    vs_link(&mut run, sh, opts, None, None)?;
    vs_state_tracker(&mut run, sh)?;
    let layout = vs_driver_create(&mut run, sh)?;
    vs_compile(&mut run, sh, opts, &layout[..], variant)
}

/// What the vertex shader gives the fragment shader's link and compile
/// ([`vertex_link`]).
#[derive(Clone, Copy, Debug)]
pub struct VertexLink<'n> {
    /// The varying components it stores at `nir_opt_varyings` (before the
    /// link's compaction, at the locations the fragment shader's `ssa`
    /// print names): (`VARYING_SLOT_*`, mask), the first `n`.
    pub writes: [(u8, u8); MAX_READS],
    pub n: usize,
    /// Its varying layout (`pan_build_varying_layout_compact`,
    /// pan_shader.c:583-591), which the fragment shader loads from.
    pub layout: [Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS],
    /// Its references of its uniform arrays at `gl_nir_link_uniforms`
    /// ([`link_uniforms::add_var_use_shader`]), for the fragment shader's
    /// `update_array_sizes` ([`io_link::FragmentLink::uniforms`]).
    pub uniforms: UniformArrays<'n>,
}

/// The vertex shader `sh`, at the `ssa` point, through the passes of
/// [`vertex`] up to its varying layout at create time: what the fragment
/// shader's pipeline needs of it ([`FragmentOptions`]). `sh` is changed.
/// The uniform arrays keep their sizes (`opts.link.uniforms` is not read):
/// the stores, the layout and the references do not depend on them.
pub fn vertex_link<'n>(sh: &mut Shader<'_, 'n>, opts: &Options) -> R<VertexLink<'n>> {
    let mut trace: Trace = None;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Vertex {
        return refuse("pipeline::vertex_link", "a fragment shader");
    }
    reachable_only(sh)?;
    let mut writes = ([(0u8, 0u8); MAX_READS], 0usize);
    let mut uniforms = UniformArrays::NONE;
    vs_link(&mut run, sh, opts, Some(&mut writes), Some(&mut uniforms))?;
    vs_state_tracker(&mut run, sh)?;
    let layout = vs_driver_create(&mut run, sh)?;
    Ok(VertexLink { writes: writes.0, n: writes.1, layout, uniforms })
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
    run.guard(sh, "nir_lower_halt_to_return", no_jump)?;
    run.guard(sh, "nir_lower_returns", no_jump)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.guard(sh, "nir_lower_var_copies", no_copy_deref)?;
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
    run.guard(sh, "nir_lower_frag_coord_to_pixel_coord", not_in_the_table)?;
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
    run.guard(sh, "nir_lower_phis_to_scalar", no_phi)?;
    run.pass(sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
    /* bi_compile_variant_nir with BI_IDVS_NONE: no specialisation */
    Ok(())
}

/// The link: `gl_nir_link_varyings` from its `gl_nir_opts` on
/// (gl_nir_link_varyings.c:4175-4331), then `gl_nir_link_glsl`'s removal
/// of the unused uniforms (gl_nir_linker.c:4146-4152) and the uniform
/// arrays' sizes ([`link_uniforms_sizes`]; `uniforms`: the references only).
fn vs_link<'n>(
    run: &mut Run,
    sh: &mut Shader<'_, 'n>,
    opts: &Options,
    writes: Option<&mut ([(u8, u8); MAX_READS], usize)>,
    uniforms: Option<&mut UniformArrays<'n>>,
) -> R<()> {
    gl_nir_opts(run, sh, 3)?;
    /* nir_link_varying_precision (:4180), no NIR_PASS */
    if io_link::link_varying_precision(sh, &opts.link).is_none() {
        return refuse("nir_link_varying_precision", "the fragment shader's input precisions are not known");
    }
    /* remove_unused_shader_inputs_and_outputs (:4212-4216) */
    run.silent(sh, |sh| {
        link_varyings::remove_unused_shader_inputs_and_outputs(sh, io_link::lower_global_vars_to_local)
    })?;
    /* not separable: the first stage's unused inputs (:4224-4225) */
    run.pass(sh, "nir_remove_dead_variables", |sh| remove_dead_variables::remove_dead_variables(sh, mode::SHADER_IN))?;
    final_places(run, sh, opts.link.places)?;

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
    gl_nir_opts(run, sh, 0)?;
    if let Some(w) = writes {
        *w = varying_components(sh, NirIntrinsic::StoreOutput)?;
    }
    /* optimize_varyings (:6145-6162): nir_opt_varyings is no NIR_PASS */
    if run.silent(sh, |sh| io_link::opt_varyings(sh, &opts.link))? {
        gl_nir_opts(run, sh, 0)?;
    }
    run.pass(sh, "nir_opt_vectorize_io", |sh| io_link::opt_vectorize_io(sh, mode::SHADER_OUT))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* gl_nir_link_glsl: the unused uniforms (gl_nir_linker.c:4146-4152,
     * no NIR_PASS) */
    run.silent(sh, |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::UNIFORM | mode::MEM_UBO | mode::SYSTEM_VALUE)
    })?;
    link_uniforms_sizes(run, sh, opts.link.uniforms, uniforms)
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
     * fragment shader's gl_FragCoord and gl_PointCoord only */
    run.guard(sh, "st_nir_lower_wpos_ytransform", no_builtin_input)?;
    run.guard(sh, "nir_lower_system_values", no_system_value)?;
    run.guard(sh, "nir_lower_compute_system_values", no_system_value)?;
    run.guard(sh, "gl_nir_lower_atomics", not_in_the_table)?;
    /* the 64-bit lowering (:270-330): no 64-bit value yet */
    run.guard(sh, "nir_lower_alu_to_scalar", no_64bit_value)?;
    run.guard(sh, "nir_lower_phis_to_scalar", no_phi)?;
    run.guard(sh, "nir_lower_frexp", no_64bit_value)?;
    run.guard(sh, "nir_lower_doubles", no_64bit_value)?;
    run.guard(sh, "nir_lower_int64", no_64bit_value)?;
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
    run.guard(sh, "nir_lower_halt_to_return", no_jump)?;
    run.guard(sh, "nir_lower_returns", no_jump)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.guard(sh, "nir_lower_var_copies", no_copy_deref)?;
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
    run.guard(sh, "nir_lower_phis_to_scalar", no_phi)?;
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
        progress |= run.pass(sh, "nir_opt_dead_cf", opt_dead_cf)?;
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
    run.guard(sh, "nir_opt_idiv_const", no_int_division)?;
    run.guard(sh, "nir_lower_64bit_phis", no_phi)?;
    run.guard(sh, "nir_lower_int64", int64_native)?;
    run.guard(sh, "nir_lower_idiv", no_int_division)?;
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
    run.pass(sh, "nir_lower_bit_size", lower_bit_size::lower_bit_size)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.guard(sh, "nir_lower_phis_to_scalar", no_phi)?;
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
    pub link: io_link::FragmentLink<'o>,
    /// The vertex shader's varying layout ([`VertexLink::layout`]), which
    /// `pan_nir_resize_varying_io` and `pan_nir_lower_fs_inputs` read.
    /// `None`: not known, and a varying load is refused.
    pub varying_layout: Option<&'o [Option<VaryingSlot>]>,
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
pub fn fragment(sh: &mut Shader, opts: &FragmentOptions, trace: Trace) -> R<io_fs::FsInfo> {
    let mut trace = trace;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::fragment", "a vertex shader");
    }
    reachable_only(sh)?;
    fs_link(&mut run, sh, opts, None)?;
    vs_state_tracker(&mut run, sh)?;
    let info = fs_driver_create(&mut run, sh)?;
    fs_compile(&mut run, sh, opts)?;
    Ok(info)
}

/// The fragment shader `sh`, at the `ssa` point, through its link to
/// `gl_nir_link_uniforms`: its references of its uniform arrays, for the
/// vertex shader's `update_array_sizes` ([`VaryingLink::uniforms`]). `sh`
/// is changed; `opts.link.uniforms` is not read.
pub fn fragment_uniforms<'n>(sh: &mut Shader<'_, 'n>, opts: &FragmentOptions) -> R<UniformArrays<'n>> {
    let mut trace: Trace = None;
    let mut run = Run { trace: &mut trace, counts: io_link::IoCounts::default(), samplers: Bindings::NONE };
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::fragment_uniforms", "a vertex shader");
    }
    reachable_only(sh)?;
    let mut uniforms = UniformArrays::NONE;
    fs_link(&mut run, sh, opts, Some(&mut uniforms))?;
    Ok(uniforms)
}

/// The link on the fragment shader: `gl_nir_link_varyings` from its
/// `gl_nir_opts` on, then the unused uniforms and the uniform arrays'
/// sizes (as [`vs_link`]).
fn fs_link<'n>(
    run: &mut Run,
    sh: &mut Shader<'_, 'n>,
    opts: &FragmentOptions,
    uniforms: Option<&mut UniformArrays<'n>>,
) -> R<()> {
    gl_nir_opts(run, sh, 3)?;
    /* nir_link_varying_precision (:4180), no NIR_PASS */
    if io_link::link_varying_precision_fs(sh, &opts.link).is_none() {
        return refuse("nir_link_varying_precision", "the vertex shader's output precisions are not known");
    }
    /* remove_unused_shader_inputs_and_outputs (:4212-4216) */
    run.silent(sh, |sh| {
        link_varyings::remove_unused_shader_inputs_and_outputs(sh, io_link::lower_global_vars_to_local)
    })?;
    /* not separable: the last stage's unused outputs (:4226-4227) */
    run.pass(sh, "nir_remove_dead_variables", |sh| remove_dead_variables::remove_dead_variables(sh, mode::SHADER_OUT))?;
    final_places(run, sh, opts.link.places)?;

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
    gl_nir_opts(run, sh, 0)?;
    /* optimize_varyings (:6145-6162): nir_opt_varyings is no NIR_PASS */
    if run.silent(sh, |sh| io_link::opt_varyings_fs(sh, &opts.link))? {
        gl_nir_opts(run, sh, 0)?;
    }
    run.pass(sh, "nir_opt_vectorize_io", |sh| io_link::opt_vectorize_io(sh, mode::SHADER_IN))?;
    let mut counts = run.counts;
    run.pass(sh, "nir_recompute_io_bases", |sh| {
        io_link::recompute_io_bases(sh, mode::SHADER_IN | mode::SHADER_OUT, &mut counts)
    })?;
    run.counts = counts;

    /* gl_nir_link_glsl: the unused uniforms (gl_nir_linker.c:4146-4152,
     * no NIR_PASS) */
    run.silent(sh, |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::UNIFORM | mode::MEM_UBO | mode::SYSTEM_VALUE)
    })?;
    link_uniforms_sizes(run, sh, opts.link.uniforms, uniforms)
}

/// `gl_nir_link_uniforms` (gl_nir_linker.c:4177) as far as it changes a
/// stage: the uniform arrays' sizes (gl_nir_link_uniforms.c:1638-1661, no
/// `NIR_PASS`): the stage's references ([`link_uniforms::add_var_use_shader`])
/// and `update_array_sizes` with the other stage's (`other`). With
/// `gather`, the stage's references go there and the sizes stay: the
/// callers that ask for them ([`vertex_link`], [`fragment_uniforms`]) make
/// nothing the sizes reach.
fn link_uniforms_sizes<'n>(
    run: &mut Run,
    sh: &mut Shader<'_, 'n>,
    other: Option<&[(&str, u32)]>,
    gather: Option<&mut UniformArrays<'n>>,
) -> R<()> {
    let own = link_uniforms::add_var_use_shader(sh)?;
    match gather {
        Some(out) => *out = own,
        None => {
            run.silent(sh, |sh| link_uniforms::update_array_sizes(sh, &own, other))?;
            /* the samplers' units (gl_nir_link_uniforms.c:1700-1720) */
            run.samplers = lower_samplers::opaque_indices(sh)?;
        }
    }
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
    run.guard(sh, "nir_lower_halt_to_return", no_jump)?;
    run.guard(sh, "nir_lower_returns", no_jump)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.guard(sh, "nir_lower_var_copies", no_copy_deref)?;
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
fn fs_compile(run: &mut Run, sh: &mut Shader, opts: &FragmentOptions) -> R<()> {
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

    let layout = match opts.varying_layout {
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
    run.guard(sh, "nir_lower_frag_coord_to_pixel_coord", not_in_the_table)?;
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
    run.guard(sh, "nir_lower_phis_to_scalar", no_phi)?;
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

/// `pan_nir_lower_bool_to_bitsize` (pan_nir_lower_bool_to_bitsize.c:
/// 112-318): every 1-bit def becomes 32-bit, a compare its `_pan` twin
/// (whose result is the canonical boolean of its sources' size), `bcsel`
/// `bcsel_pan`, `b2b1` a `mov`, `b2b32` an `i2i32`, a 1-bit constant 0 or
/// ~0. Refused: a boolean source of another size than the canonical one
/// (`resize_bool_alu_source` would convert it), a phi.
fn lower_bool_to_bitsize(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "pan_nir_lower_bool_to_bitsize";
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, .. } => {
            let def = sh.instr(i).def;
            let n = op.info().num_inputs as u32;
            let src_bits = |sh: &Shader, k: u32| sh.def(sh.src_def(sh.instr_src(i, k))).bits;
            let canonical = |sh: &Shader, start: u32| -> R<()> {
                /* make_sources_canonical: the first non-constant source's size */
                let is_const =
                    |k| matches!(sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, k)))).kind, Kind::LoadConst { .. });
                let bits = (start..n).find(|&k| !is_const(k)).map(|k| src_bits(sh, k)).unwrap_or(src_bits(sh, start));
                if (start..n).any(|k| src_bits(sh, k) != bits) {
                    return refuse(PASS, "a boolean source of another bit size (an i2iN conversion)");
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
                    } else if src_bits(sh, 0) != sh.def(def).bits {
                        return refuse(PASS, "a bcsel condition of another bit size (an i2iN conversion)");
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
        Kind::Phi => refuse(PASS, "a phi"),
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

/// `nir_opt_dead_cf` (nir_opt_dead_cf.c:221-459) on the shape of
/// [`Shader::flat_ifs`]: an `if` whose condition is a constant (or an
/// undef, taken as false) becomes the side it takes
/// ([`Shader::opt_constant_if`]). Refused: an `if` with nothing that
/// cannot be eliminated in it (`node_is_dead`, which removes it); no
/// block ends in a jump here.
fn opt_dead_cf(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "nir_opt_dead_cf";
    sh.flat_ifs(PASS)?;
    let mut progress = false;
    let mut c = sh.imp.body.first;
    while !c.is_none() {
        if let CfKind::Block(b) = sh.cf(c).kind {
            loop {
                let nif = sh.block_following_if(b);
                if nif.is_none() {
                    break;
                }
                let CfKind::If { cond, .. } = sh.cf(nif).kind else { unreachable!() };
                let cdef = sh.src_def(cond);
                let ci = sh.def_instr(cdef);
                let value = match sh.instr(ci).kind {
                    Kind::LoadConst { .. } => Some(sh.const_values(ci)[0] != 0),
                    Kind::Undef => Some(false),
                    _ => None,
                };
                match value {
                    Some(v) => {
                        sh.opt_constant_if(nif, v)?;
                        progress = true;
                    }
                    None => {
                        if if_is_dead(sh, nif) {
                            return refuse(PASS, "an if with no side effect (node_is_dead)");
                        }
                        break;
                    }
                }
            }
        }
        c = sh.cf(c).next;
    }
    if progress {
        sh.metadata_preserve(metadata::NONE);
    }
    Ok(progress)
}

/// Whether `node_is_dead` (nir_opt_dead_cf.c:160-219) could hold for an
/// `if` here: every intrinsic in it can be eliminated.
fn if_is_dead(sh: &Shader, nif: super::CfId) -> bool {
    let ib = sh.if_blocks(nif);
    for b in [ib.first_then, ib.first_else] {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op, .. } = sh.instr(i).kind {
                if op.info().flags & super::intrinsics::flags::CAN_ELIMINATE == 0 {
                    return false;
                }
            }
        }
    }
    true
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
/// (tools/mali/gen_nir_tables.py), so an operation outside the set (an
/// int conversion of M2, `f2fmp` of M3) could meet a transform the tables
/// left out.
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
        Kind::Deref(dr) if dr.deref_type != DerefType::Var => refuse(pass, "a deref of an array or matrix element"),
        _ => Ok(()),
    })
}

/// `nir_opt_find_array_copies` finds nothing: it builds a copy only from
/// stores into a function temporary through an array element
/// (nir_opt_find_array_copies.c:522-630); loads, and stores elsewhere,
/// only feed or clear its match state.
fn no_array_store(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } = sh.instr(i).kind else { return Ok(()) };
        let mut d = sh.src_def(sh.instr_src(i, 0));
        while let Kind::Deref(dr) = sh.instr(sh.def_instr(d)).kind {
            if dr.deref_type == DerefType::Var {
                return Ok(());
            }
            if dr.modes & mode::FUNCTION_TEMP != 0 {
                return refuse(pass, "a store into a local array or matrix element");
            }
            d = sh.src_def(sh.instr_src(sh.def_instr(d), 0));
        }
        refuse(pass, "an access through a non-deref")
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

fn alu_op(sh: &Shader, i: InstrId) -> Option<NirOp> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Some(op),
        _ => None,
    }
}

/// `nir_lower_alu` on panfrost lowers `imul_high`, `umul_high` and the
/// bit-count ops (nir_lower_alu.c): none of them is in `REACHABLE`, so
/// none can be in the shader; the check stays for a widened table.
fn no_lower_alu_op(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match alu_op(sh, i) {
        Some(NirOp::BitfieldReverse) | Some(NirOp::FindLsb) | Some(NirOp::UfindMsb) => {
            refuse(pass, "a bit-count or bit-reverse operation")
        }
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

fn no_phi(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Phi => refuse(pass, "a phi"),
        _ => Ok(()),
    })
}

fn no_jump(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Jump { .. } => refuse(pass, "a jump"),
        _ => Ok(()),
    })
}

/// No loop: the core makes none (a loop is milestone M4).
fn no_loop(_sh: &Shader, _pass: &'static str) -> R<()> {
    Ok(())
}

/// One block: no `if`.
fn no_if(sh: &Shader, pass: &'static str) -> R<()> {
    sh.one_block(pass).map(|_| ())
}

/// The only `if`s are those `pan_nir_lower_vs_outputs` makes (an `if` per
/// output bucket on a bit of `load_shader_output_pan`, the stores in its
/// then list, its else list empty, nothing after them but the next one):
/// `nir_opt_if` and `nir_opt_peephole_select` find nothing in them (a
/// store cannot be selected; no phi follows).
fn idvs_ifs_only(sh: &Shader, pass: &'static str) -> R<()> {
    idvs_ifs(sh, pass)
}

/// `nir_opt_dead_cf` finds no `if` of a constant condition and no code
/// after a jump.
fn no_constant_if(sh: &Shader, pass: &'static str) -> R<()> {
    idvs_ifs(sh, pass)?;
    if any_constant_if(sh) {
        return refuse(pass, "an if of a constant condition");
    }
    let mut c = sh.imp.body.first;
    while !c.is_none() {
        if matches!(sh.cf(c).kind, CfKind::If { .. }) && if_is_dead(sh, c) {
            return refuse(pass, "an if with no side effect (node_is_dead)");
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// The `if`s `pan_nir_lower_vs_outputs` makes: in the function body, a
/// then list of one block, an empty else list, no phi anywhere.
fn idvs_ifs(sh: &Shader, pass: &'static str) -> R<()> {
    no_phi(sh, pass)?;
    let mut c = sh.imp.body.first;
    while !c.is_none() {
        match sh.cf(c).kind {
            CfKind::Block(_) => {}
            CfKind::If { then_list, else_list, .. } => {
                let one_block = |l: super::CfList| l.first == l.last && matches!(sh.cf(l.first).kind, CfKind::Block(_));
                if !one_block(then_list) || !one_block(else_list) {
                    return refuse(pass, "an if with control flow inside");
                }
                let CfKind::Block(e) = sh.cf(else_list.first).kind else { unreachable!() };
                if !sh.block_first_instr(e).is_none() {
                    return refuse(pass, "an if with an else");
                }
            }
            CfKind::Loop { .. } => return refuse(pass, "a loop"),
        }
        c = sh.cf(c).next;
    }
    Ok(())
}

/// Whether an `if` of the function body has a constant condition.
fn any_constant_if(sh: &Shader) -> bool {
    let mut c = sh.imp.body.first;
    while !c.is_none() {
        if let CfKind::If { cond, .. } = sh.cf(c).kind {
            if matches!(sh.instr(sh.def_instr(sh.src_def(cond))).kind, Kind::LoadConst { .. }) {
                return true;
            }
        }
        c = sh.cf(c).next;
    }
    false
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

fn no_copy_deref(_sh: &Shader, _pass: &'static str) -> R<()> {
    /* copy_deref is not in the generated table: no shader holds one */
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
        Kind::Deref(dr) if dr.modes & (mode::UNIFORM | mode::FUNCTION_TEMP | mode::SHADER_TEMP) == 0 => {
            refuse(pass, "a deref of a block or IO variable")
        }
        _ => Ok(()),
    })
}

fn no_system_value(sh: &Shader, pass: &'static str) -> R<()> {
    for v in 0..sh.num_vars() {
        if sh.var(super::VarId(v)).mode == mode::SYSTEM_VALUE {
            return refuse(pass, "a system value variable");
        }
    }
    Ok(())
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

/// `nir_lower_int64` with `~nir_lower_iadd64` on v10
/// (bifrost_compile.h:119): the 64-bit ops here are the store address's
/// `pack_64_2x32` and `iadd`, which stay. The pass looks at ALU
/// instructions and at subgroup intrinsics (none in the table); a 64-bit
/// intrinsic such as the fragment shader's `load_blend_descriptor_pan`
/// is no concern of it.
fn int64_native(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let d = sh.instr(i).def;
        if d.is_none() || sh.def(d).bits != 64 {
            return Ok(());
        }
        match sh.instr(i).kind {
            Kind::Alu { op: NirOp::Iadd | NirOp::Pack64_2x32, .. } => Ok(()),
            Kind::Alu { .. } => refuse(pass, "a 64-bit operation other than iadd and pack_64_2x32"),
            _ => Ok(()),
        }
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

    fn opts<'o>(reads: Option<&'o [(u8, u8)]>, prec: Option<&'o [(u8, u8)]>) -> Options<'o> {
        Options {
            arch: 10,
            link: VaryingLink {
                reads,
                fs_precision: prec,
                places: Some(&IN_PLACE),
                moved: 0,
                vs_constants: false,
                uniforms: None,
            },
        }
    }

    fn run(text: &'static str, o: &Options) -> Result<(), PassError> {
        let mut buf = vec![0u8; 1 << 22];
        let arena = Arena::new(&mut buf);
        let mut sh = parse::shader(&arena, Stage::Vertex, text);
        vertex(&mut sh, Variant::Position, o, None)
    }

    fn refused(pass: &'static str, shape: &'static str) -> Result<(), PassError> {
        Err(PassError::Refused { pass, shape })
    }

    #[test]
    fn the_plain_position_goes_through() {
        assert_eq!(run(vs("", ""), &opts(Some(&[]), Some(&[]))), Ok(()));
    }

    #[test]
    fn an_op_outside_reachable_is_refused() {
        let t = vs("", "    32x4  %3 = f2i32 %2\n");
        assert_eq!(
            run(t, &opts(Some(&[]), Some(&[]))),
            refused("nir_opt_algebraic", "an operation outside REACHABLE (its transforms are not in the tables)")
        );
    }

    #[test]
    fn an_output_stored_twice_is_refused() {
        let t = vs("", "               @store_deref (%0, %2) (wrmask=xyzw, access=none)\n");
        assert_eq!(run(t, &opts(Some(&[]), Some(&[]))), refused("nir_opt_copy_prop_vars", "a variable stored twice"));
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
            vertex(&mut sh, Variant::Position, &opts(Some(&[]), Some(&[])), None).map(|_| parse::printed(&mut sh))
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
            run(varying(STORE_V), &opts(Some(&[(32, 15)]), None)),
            refused("nir_link_varying_precision", "the fragment shader's input precisions are not known")
        );
    }

    #[test]
    fn unknown_fragment_reads_are_refused() {
        assert_eq!(
            run(varying(STORE_V), &opts(None, Some(&[(32, 1)]))),
            refused("nir_opt_varyings", "the fragment shader's reads are not known")
        );
    }

    #[test]
    fn a_varying_of_the_position_goes_through() {
        assert_eq!(run(varying(STORE_V), &opts(Some(&[(32, 15)]), Some(&[(32, 1)]))), Ok(()));
    }

    #[test]
    fn unknown_final_places_are_refused() {
        let mut o = opts(Some(&[(32, 15)]), Some(&[(32, 1)]));
        o.link.places = None;
        assert_eq!(
            run(varying(STORE_V), &o),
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

    #[test]
    fn link_motion_and_constants_are_refused() {
        let mut o = opts(Some(&[(32, 15)]), Some(&[(32, 1)]));
        o.link.moved = 1;
        assert_eq!(
            run(varying(STORE_V), &o),
            refused("nir_opt_varyings", "the link moves a fragment shader expression into the vertex shader")
        );
        o.link.moved = 0;
        o.link.vs_constants = true;
        assert_eq!(
            run(varying(STORE_V), &o),
            refused("nir_opt_varyings", "the link gives the fragment shader a vertex constant")
        );
    }

    /// A varying of a constant is moved to the fragment shader
    /// (`propagate_uniform_expressions`).
    #[test]
    fn a_varying_the_same_in_every_vertex_is_refused() {
        let t = varying(
            "    32x4  %4 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000)\n               @store_deref (%3, %4) (wrmask=xyzw, access=none)\n",
        );
        assert_eq!(
            run(t, &opts(Some(&[(32, 15)]), Some(&[(32, 1)]))),
            refused("nir_opt_varyings", "a varying that is the same in every vertex")
        );
    }

    /// Two varyings of the same value (`deduplicate_outputs`).
    #[test]
    fn two_varyings_of_one_value_are_refused() {
        let t = vs(
            "decl_var shader_out INTERP_MODE_NONE none highp vec4 v (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 w (VARYING_SLOT_VAR1.xyzw, 0, 0)\n",
            "    32    %3 = deref_var &v (shader_out highp vec4)
               @store_deref (%3, %2) (wrmask=xyzw, access=none)
    32    %4 = deref_var &w (shader_out highp vec4)
               @store_deref (%4, %2) (wrmask=xyzw, access=none)\n",
        );
        assert_eq!(
            run(t, &opts(Some(&[(32, 15), (33, 15)]), Some(&[(32, 1), (33, 1)]))),
            refused("nir_opt_varyings", "two varyings store the same value (deduplicate_outputs)")
        );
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
        assert_eq!(vertex(&mut sh, Variant::Position, &opts(Some(&[]), Some(&[])), None), Ok(()));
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
                no_array_deref(sh, "nir_split_array_vars"),
                refused("nir_split_array_vars", "a deref of an array or matrix element")
            );
            assert_eq!(no_array_store(sh, "nir_opt_find_array_copies"), Ok(()), "a uniform element is read only");
        });
        with_shader(&mut |sh| {
            /* a component of a local vector, the simplest element */
            let t = var(sh, mode::FUNCTION_TEMP, 4, 1, "t");
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let d = b.deref_var(t).unwrap();
            let k = b.imm(32, 0).unwrap();
            let e = b.sh.deref_array_create(d, k).unwrap();
            b.insert(e).unwrap();
            let e = b.sh.instr(e).def;
            store(&mut b, e, k, 1, 0x1);
            assert_eq!(
                no_array_store(sh, "nir_opt_find_array_copies"),
                refused("nir_opt_find_array_copies", "a store into a local array or matrix element")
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
            var(sh, mode::SYSTEM_VALUE, 1, 0, "gl_VertexID");
            assert_eq!(
                no_system_value(sh, "nir_lower_system_values"),
                refused("nir_lower_system_values", "a system value variable")
            );
        });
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
            b.alu(NirOp::Imul, &[x.into(), x.into()]).unwrap();
            assert_eq!(
                int64_native(sh, "nir_lower_int64"),
                refused("nir_lower_int64", "a 64-bit operation other than iadd and pack_64_2x32")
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

    #[test]
    fn the_control_flow_guards_name_their_triggers() {
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let c = b.imm(1, 1).unwrap();
            let nif = b.push_if(c).unwrap();
            b.pop_if(nif);
            assert_eq!(no_if(sh, "nir_opt_if"), refused("nir_opt_if", "control flow (more than one block)"));
            assert_eq!(
                no_constant_if(sh, "nir_opt_dead_cf"),
                refused("nir_opt_dead_cf", "an if of a constant condition")
            );
        });
        with_shader(&mut |sh| {
            let at = sh.after_impl();
            let mut b = Builder::at(sh, at);
            let o = b.intrinsic(NirIntrinsic::LoadShaderOutputPan, 1, 32, &[], &[]).unwrap();
            let z = b.imm(32, 0).unwrap();
            let c = b.alu(NirOp::Ine, &[o.into(), z.into()]).unwrap();
            let nif = b.push_if(c).unwrap();
            b.pop_if(nif);
            assert_eq!(
                no_constant_if(sh, "nir_opt_dead_cf"),
                refused("nir_opt_dead_cf", "an if with no side effect (node_is_dead)")
            );
            assert_eq!(
                opt_dead_cf(sh).map(|_| ()),
                refused("nir_opt_dead_cf", "an if with no side effect (node_is_dead)")
            );
        });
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
        parse::check(Stage::Vertex, BEFORE, Some(AFTER), &mut opt_dead_cf);
    }
}
