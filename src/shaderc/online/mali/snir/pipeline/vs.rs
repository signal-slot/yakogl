// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2015, 2019 Red Hat
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2021, 2025 Valve Corporation
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2022, 2026 Amazon.com, Inc. or its affiliates.
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_linker.c (the pass order)
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c (the pass order)
// Upstream: Mesa 26.2.1 src/mesa/state_tracker/st_glsl_to_nir.cpp (the pass order)
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_shader.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_compiler.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_vertex_id.c
// Upstream-Copyright: Copyright (C) 2012, 2018 Intel Corporation (gl_nir_link_varyings.c,
//    gl_nir_linker.c)
// Upstream-Copyright: Copyright (C) 2015, 2019 Red Hat (st_glsl_to_nir.cpp, pan_shader.c)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_shader.c, bifrost_nir.c,
//    bifrost_compile.c, pan_compiler.c, pan_nir_lower_vertex_id.c)
// Upstream-Copyright: Copyright (C) 2021, 2025 Valve Corporation (gl_nir_link_varyings.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c, bifrost_compile.c, pan_shader.c)
// Upstream-Copyright: Copyright (C) 2022, 2026 Amazon.com, Inc. or its affiliates (pan_shader.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The vertex shader: its link, the state tracker, and the driver at
//! create and compile time, to the IDVS variant's NIR.

use super::super::io_link::{self, TypeSize, VaryingLink};
use super::super::io_vs::{self, VaryingSlot};
use super::super::link_uniforms;
use super::super::link_varyings;
use super::super::lower_indirect_derefs;
use super::super::lower_load_const_to_scalar;
use super::super::lower_phis_to_scalar;
use super::super::lower_samplers::{self, Bindings};
use super::super::lower_system_values;
use super::super::lower_tex;
use super::super::lower_var_copies;
use super::super::lower_vars_to_ssa;
use super::super::lower_wpos_ytransform;
use super::super::metadata;
use super::super::mode;
use super::super::nir_builder;
use super::super::opt_constant_folding;
use super::super::opt_copy_prop;
use super::super::opt_cse;
use super::super::opt_dce;
use super::super::opt_dead_cf;
use super::super::opt_undef;
use super::super::opt_varyings;
use super::super::remove_dead_variables;
use super::super::{Builder, Cursor, Kind, NirIntrinsic, NirOp, PassError, Shader, Stage};
use super::fs::fs_link_tail;
use super::guards::{has_intrinsic, lower_returns, no_copy_deref, no_halt, not_in_the_table, reachable_only};
use super::guards_alu::no_64bit_value;
use super::guards_io::{constant_io_offsets, no_unplaced_attrib};
use super::guards_vars::{no_constant_local_array, no_deref_left_but_uniform};
use super::inline_sysval::{inline_sysval, Sysval};
use super::link::{final_places, fragment_at_link, link_stages, link_uniforms_sizes};
use super::loops::{bi_optimize_late, bi_optimize_loop, gl_nir_opts};
use super::lower_noperspective::lower_noperspective_vs;
use super::lower_res_indices::lower_res_indices;
use super::postprocess::{postprocess_head, postprocess_tail};
use super::varying_layout::varying_layout;
use super::{refuse, Options, Run, Settled, Trace, Variant, R};

/// The vertex shader `sh`, at the `ssa` point, through Mesa's passes to
/// the NIR the selection of `variant` takes (`snir::select::vs_variant`).
/// `fs` is the program's fragment shader at its `ssa` point, which the
/// link's `nir_opt_varyings` reads and changes (`None`: not known, and a
/// generic varying is refused; refused before the link: a generic varying
/// is refused with the fragment shader's refusal). Both are consumed: the IDVS variants are
/// compiled from two copies, so the caller runs this once per variant,
/// on fresh translations each time (the passes are deterministic, so both
/// runs reach the same shader before the copy).
pub fn vertex(sh: &mut Shader, fs: Option<&mut Shader>, variant: Variant, opts: &Options, trace: Trace) -> R<()> {
    vertex_and_samplers(sh, fs, variant, opts, trace).map(|_| ())
}

/// [`vertex`], and the sampler uniforms' indices the link gave the stage
/// ([`lower_samplers::opaque_indices`]): which uniform a look-up's
/// `texture_index` names, which the product's record maps to the GL
/// program's sampler bindings (snir/product.rs).
pub fn vertex_and_samplers(
    sh: &mut Shader,
    fs: Option<&mut Shader>,
    variant: Variant,
    opts: &Options,
    trace: Trace,
) -> R<Bindings> {
    let mut trace = trace;
    let mut run = Run::new(&mut trace, opts.arch);
    if sh.stage != Stage::Vertex {
        return refuse("pipeline::vertex", "a fragment shader");
    }
    reachable_only(sh)?;
    vs_link_head(&mut run, sh, &opts.link)?;
    /* the fragment shader up to the link; a vertex shader with no generic
     * varying links alike with any fragment shader (opt_varyings_alone),
     * so only then does a fragment shader refused before the link not
     * matter. With a generic varying, the fragment shader's refusal is
     * the program's (product-route-find P2: a scratch arena that ran out
     * there read as "the fragment shader is not known") */
    let mut fs_refusal = None;
    let fs = match fs {
        Some(fs) => match fragment_at_link(fs, &opts.link) {
            Ok(()) => Some(fs),
            Err(e) => {
                fs_refusal = Some(e);
                None
            }
        },
        None => None,
    };
    match fs {
        Some(fs) => {
            let mut none: Trace = None;
            let mut frun = Run::new(&mut none, opts.arch);
            /* nir_opt_varyings is no NIR_PASS (as run.silent) */
            let (progress, _) = link_stages(sh, &mut frun, fs)?;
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
            let progress = match (run.silent(sh, |sh| Ok(opt_varyings::opt_varyings_alone(sh)?.producer)), fs_refusal) {
                /* its one refusal: a generic varying, which needs the
                 * fragment shader */
                (Err(PassError::Refused { pass: "nir_opt_varyings", .. }), Some(e)) => return Err(e),
                (r, _) => r?,
            };
            vs_link_tail(&mut run, sh, progress)?;
            link_uniforms_sizes(&mut run, sh, None)?;
        }
    }
    vs_state_tracker(&mut run, sh, opts.arch)?;
    let layout = vs_driver_create(&mut run, sh)?;
    let idvs = vs_compile(&mut run, sh, &layout[..])?;
    vs_variant(&mut run, sh, idvs, variant)?;
    sh.lowered_for = Some(opts.arch);
    Ok(run.samplers)
}

/// The driver at compile time on `sh`, the vertex shader of the program
/// `pair` ([`super::link_pair`]), up to where its variants part: what
/// [`vertex`] does after the link and the driver's create, but for the
/// variant. Whether the shader has IDVS (`bi_should_idvs`): its variants
/// are then the position and the varying one, else [`Variant::None`].
/// [`vertex_of`] makes each of the result.
#[cfg(any(feature = "host-test", mali_snir))]
pub fn vertex_common(sh: &mut Shader, pair: &super::LinkedPair) -> R<bool> {
    let mut none: Trace = None;
    vs_compile(&mut Run::new(&mut none, pair.arch), sh, &pair.layout[..])
}

/// `variant` of `sh`, which [`vertex_common`] left with IDVS or without
/// (`idvs`), or a copy of it.
#[cfg(any(feature = "host-test", mali_snir))]
pub fn vertex_of(sh: &mut Shader, pair: &super::LinkedPair, idvs: bool, variant: Variant) -> R<()> {
    let mut none: Trace = None;
    vs_variant(&mut Run::new(&mut none, pair.arch), sh, idvs, variant)?;
    sh.lowered_for = Some(pair.arch);
    Ok(())
}

/// The link up to `nir_opt_varyings`: `gl_nir_link_varyings` from its
/// `gl_nir_opts` on (gl_nir_link_varyings.c:4175-4331), with
/// `gl_nir_lower_optimize_varyings` (gl_nir_linker.c:1478-1525) to the
/// scalar outputs that `nir_opt_varyings_bulk` makes and optimizes
/// (nir_opt_varyings.c:6191-6215).
pub(super) fn vs_link_head(run: &mut Run, sh: &mut Shader, link: &VaryingLink) -> R<()> {
    /* done ahead of the link when the caller ran it there
     * (link.rs `link_opts_ahead`) */
    if !core::mem::take(&mut sh.link_opts_run) {
        gl_nir_opts(run, sh, 3)?;
    }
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
    run.guard(sh, "nir_remove_dead_variables", no_unplaced_attrib)?;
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
pub(super) fn vs_link_tail(run: &mut Run, sh: &mut Shader, progress: bool) -> R<()> {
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

/// The state tracker: `st_link_glsl_to_nir` (st_glsl_to_nir.cpp:516-569),
/// `st_glsl_to_nir_post_opts` (:236-366), `st_finalize_nir` (:723-760)
/// and the variant's IO (st_program.c:862-874). `arch` gives the screen's
/// caps `st_nir_lower_wpos_ytransform` reads.
pub(super) fn vs_state_tracker(run: &mut Run, sh: &mut Shader, arch: u32) -> R<()> {
    run.pass(sh, "nir_remove_dead_variables", |sh| {
        remove_dead_variables::remove_dead_variables(sh, mode::SHADER_IN | mode::SHADER_OUT)
    })?;
    run.guard(sh, "gl_nir_lower_buffers", no_deref_left_but_uniform)?;
    /* st_nir_lower_wpos_ytransform (st_glsl_to_nir.cpp:554): a fragment
     * shader only; GLSL ES sets neither origin_upper_left nor
     * pixel_center_integer */
    run.pass(sh, "st_nir_lower_wpos_ytransform", |sh| {
        lower_wpos_ytransform::st_nir_lower_wpos_ytransform(
            sh,
            &lower_wpos_ytransform::Options::panfrost(arch),
            lower_wpos_ytransform::FsCoordInfo::default(),
        )
    })?;
    run.pass(sh, "nir_lower_system_values", lower_system_values::lower_system_values)?;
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
    /* no NIR_PASS; in `silent` so that its working tables go back */
    let mut ubo = false;
    let io = run.silent(sh, |sh| {
        let (io, u) = io_link::lower_uniforms(sh)?;
        ubo = u;
        Ok(io)
    })?;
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
pub(super) fn vs_driver_create(run: &mut Run, sh: &mut Shader) -> R<[Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS]> {
    /* bifrost_preprocess_nir (bifrost_nir.c:400-432) */
    run.guard(sh, "nir_split_var_copies", no_copy_deref)?;
    if run.arch <= 7 {
        /* bifrost_nir.c:417-419 */
        run.pass(sh, "pan_nir_lower_vertex_id", lower_vertex_id)?;
    }
    run.guard(sh, "nir_lower_halt_to_return", no_halt)?;
    run.pass(sh, "nir_lower_returns", lower_returns)?;
    run.pass(sh, "nir_lower_global_vars_to_local", io_link::lower_global_vars_to_local)?;
    bi_optimize_loop(run, sh, true)?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    /* pan_preprocess_nir's nir_lower_tex (pan_compiler.c:118-129) */
    run.pass(sh, "nir_lower_tex", |sh| lower_tex::lower_tex(sh, &lower_tex::Options::PAN))?;
    /* pan_shader.c:568-569 */
    run.pass(sh, "nir_lower_indirect_derefs_to_if_else_trees", |sh| {
        lower_indirect_derefs::lower_indirect_derefs_to_if_else_trees(sh, mode::SHADER_IN | mode::SHADER_OUT, u32::MAX)
    })?;
    run.pass(sh, "nir_lower_io", |sh| io_link::lower_io(sh, TypeSize::Glsl))?;
    run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    /* pan_varying_collect_formats, pan_build_varying_layout_compact
     * (pan_shader.c:583-591) */
    varying_layout(sh)
}

/// The driver at compile time on the vertex shader, up to where
/// `bi_compile_variant_nir` parts the variants ([`vs_variant`]): whether
/// the shader has IDVS.
fn vs_compile(run: &mut Run, sh: &mut Shader, layout: &[Option<VaryingSlot>]) -> R<bool> {
    let arch = run.arch;
    /* panfrost_shader_compile clones the shader (pan_shader.c:105) */
    sh.clone_uses_order();
    if run.arch >= 9 {
        run.pass(sh, "panfrost_nir_lower_res_indices", lower_res_indices)?;
    } else {
        /* mid_lower_res_indices (pan_nir_lower_res_indices.c:38-121) moves
         * only a texel buffer's txf and the image accesses, which
         * pan_nir_lower_tex and the image guards refuse */
        run.guard(sh, "panfrost_nir_lower_res_indices", not_in_the_table)?;
    }

    postprocess_head(run, sh, layout)?;
    run.pass(sh, "nir_lower_viewport_transform", io_vs::lower_viewport_transform)?;
    run.pass(sh, "nir_lower_point_size", |sh| io_vs::lower_point_size(sh, 1.0, 0.0))?;
    /* bi_should_idvs (bifrost_nir.c:1170-1187): IDVS on v9 and up, and
     * below unless the shader writes gl_PointSize */
    let idvs = run.arch >= 9 || !writes_point_size(sh);
    /* only with IDVS (bifrost_nir.c:952-953) */
    if idvs {
        run.guard(sh, "bifrost_nir_lower_vs_atomics", not_in_the_table)?;
    }
    run.pass(sh, "pan_nir_lower_noperspective_vs", lower_noperspective_vs)?;
    run.pass(sh, "pan_nir_lower_vs_outputs", |sh| {
        let any = has_intrinsic(sh, NirIntrinsic::StoreOutput);
        io_vs::lower_vs_outputs(sh, arch, layout, idvs)?;
        Ok(any)
    })?;
    postprocess_tail(run, sh, arch)?;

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
    Ok(idvs)
}

/// `bi_compile_variant_nir` (bifrost_compile.c:4374-4400) on the shader
/// [`vs_compile`] left: the position variant is a clone (offset 0), the
/// varying variant the shader itself; BI_IDVS_NONE compiles the shader as
/// it is. `idvs` is [`vs_compile`]'s answer.
fn vs_variant(run: &mut Run, sh: &mut Shader, idvs: bool, variant: Variant) -> R<()> {
    match (idvs, variant) {
        (true, Variant::None) => return refuse("bi_should_idvs", super::IDVS),
        (false, Variant::Position | Variant::Varying) => return refuse("bi_should_idvs", super::NO_IDVS),
        (false, Variant::None) => return Ok(()),
        (true, Variant::Position | Variant::Varying) => {}
    }
    if variant == Variant::Position {
        sh.clone_uses_order();
    }
    const POSITION_BIT: u64 = 1 << 0;
    const ATTRIB_BIT: u64 = 1 << 1;
    const VARY_BIT: u64 = 1 << 2;
    let outputs = if variant == Variant::Position { POSITION_BIT | ATTRIB_BIT } else { VARY_BIT };
    run.pass(sh, "nir_inline_sysval", |sh| inline_sysval(sh, Sysval::ShaderOutput, outputs))?;
    let mut settled = Settled::default();
    loop {
        let mut progress = false;
        progress |= settled.pass(run, sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= settled.pass(run, sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        progress |= settled.pass(run, sh, "nir_opt_cse", opt_cse::opt_cse)?;
        if !progress {
            break;
        }
    }
    Ok(())
}

/// `pan_nir_lower_vertex_id` (pan_nir_lower_vertex_id.c:31-49): each
/// `load_vertex_id` becomes `load_raw_vertex_id_pan` plus
/// `load_raw_vertex_offset_pan` (Bifrost's zero-based vertex index and the
/// draw's offset, a sysval).
fn lower_vertex_id(sh: &mut Shader) -> R<bool> {
    nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Intrinsic { op: NirIntrinsic::LoadVertexId, .. } = sh.instr(i).kind else { return Ok(false) };
        let d = sh.instr(i).def;
        let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
        /* nir_iadd(b, nir_load_raw_vertex_id_pan(b),
         * nir_load_raw_vertex_offset_pan(b)): the arguments right to left
         * (Mesa's build), so the offset first */
        let offset = b.intrinsic(NirIntrinsic::LoadRawVertexOffsetPan, 0, 32, &[], &[])?;
        let id = b.intrinsic(NirIntrinsic::LoadRawVertexIdPan, 0, 32, &[], &[])?;
        let sum = b.alu(NirOp::Iadd, &[id.into(), offset.into()])?;
        /* nir_def_replace */
        sh.def_rewrite_uses(d, sum);
        sh.instr_remove(i);
        Ok(true)
    })
}

/// `nir->info.outputs_written & VARYING_BIT_PSIZ` (bifrost_nir.c:1181):
/// a store to gl_PointSize.
fn writes_point_size(sh: &Shader) -> bool {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, .. } = sh.instr(i).kind {
                if sh.io_semantics(i).is_some_and(|io| io.location == io_vs::slot::PSIZ) {
                    return true;
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    false
}

/// `panfrost_nir_lower_sysvals` (pan_nir_lower_sysvals.c:223-268): its
/// clean-up loop, then the sysval loads become UBO 1 loads.
pub(super) fn vs_lower_sysvals(run: &mut Run, sh: &mut Shader) -> R<()> {
    let mut sysvals = io_vs::Sysvals { sysvals: [0; io_vs::MAX_SYSVAL_COUNT], count: 0 };
    let mut changed = false;
    let mut settled = Settled::default();
    loop {
        let mut progress = false;
        progress |= settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= settled.pass(run, sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        changed |= progress;
        if !progress {
            break;
        }
    }
    let lowered = run.silent(sh, |sh| io_vs::lower_sysvals(sh, &mut sysvals))?;
    if lowered {
        sh.sysvals = Some(sysvals);
    }
    run.passes(sh, &["panfrost_nir_lower_sysvals"], |_| Ok(changed || lowered))?;
    Ok(())
}
