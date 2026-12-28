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
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_compiler.c (the pass order)
// Upstream-Copyright: Copyright (C) 2012, 2018 Intel Corporation (gl_nir_link_varyings.c,
//    gl_nir_linker.c)
// Upstream-Copyright: Copyright (C) 2015, 2019 Red Hat (st_glsl_to_nir.cpp, pan_shader.c)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_shader.c, bifrost_nir.c,
//    pan_compiler.c)
// Upstream-Copyright: Copyright (C) 2021, 2025 Valve Corporation (gl_nir_link_varyings.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c, pan_shader.c)
// Upstream-Copyright: Copyright (C) 2022, 2026 Amazon.com, Inc. or its affiliates (pan_shader.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The fragment shader: its link, the state tracker, and the driver at
//! create and compile time, to the NIR at selection.

#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
use super::super::compact_linked;
use super::super::io_fs;
use super::super::io_link::{self, TypeSize, VaryingLink};
use super::super::io_vs::{self, VaryingSlot};
use super::super::link_uniforms;
use super::super::link_varyings;
use super::super::lower_frag_coord;
use super::super::lower_indirect_derefs;
use super::super::lower_load_const_to_scalar;
use super::super::lower_mediump_io;
use super::super::lower_phis_to_scalar;
use super::super::lower_samplers::Bindings;
use super::super::lower_tex;
use super::super::lower_var_copies;
use super::super::lower_vars_to_ssa;
use super::super::mode;
use super::super::nir_builder::scalar_chase_movs;
use super::super::opt_constant_folding;
use super::super::opt_copy_prop;
use super::super::opt_dce;
use super::super::opt_move_to_top;
use super::super::opt_undef;
use super::super::opt_varyings;
use super::super::remove_dead_variables;
use super::super::{Kind, NirIntrinsic, PassError, Shader, Stage, TexSrcType, VarId};
use super::guards::{each, has_intrinsic, lower_returns, no_copy_deref, no_halt, not_in_the_table, reachable_only};
use super::guards_io::{no_builtin_input, no_noperspective_load, no_sample_mask_store};
use super::guards_vars::no_constant_local_array;
use super::link::{final_places, link_stages, link_uniforms_sizes};
use super::loops::{bi_optimize_late, bi_optimize_loop, gl_nir_opts};
use super::lower_res_indices::lower_res_indices;
use super::postprocess::{postprocess_head, postprocess_tail};
use super::vs::{vs_driver_create, vs_link_head, vs_link_tail, vs_lower_sysvals, vs_state_tracker};
use super::{refuse, Run, Trace, R};

/// What the caller knows of the program and the GPU, for the fragment
/// shader.
#[derive(Clone, Copy, Debug)]
pub struct FragmentOptions<'o> {
    /// `pan_arch(gpu_id)`: 10 for the Mali-G610.
    pub arch: u32,
    /// What the link knows of the vertex shader.
    pub link: VaryingLink<'o>,
    /// The framebuffer's colour buffers, which `key->fs.nr_cbufs_for_fragcolor`
    /// takes when the shader writes gl_FragColor (pan_shader.c:139-142,
    /// :318-321); the pipeline leaves the key 0 otherwise.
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
    fragment_and_layout(sh, vs, opts, trace).map(|f| f.info)
}

/// What [`fragment_and_layout`] gives of the program besides the shader.
pub struct LinkedFragment {
    /// The shader info [`fragment`] gives.
    pub info: io_fs::FsInfo,
    /// The vertex shader's varying layout the fragment shader loads from
    /// (`pan_build_varying_layout_compact`, as [`vertex`] builds it for its
    /// stores), `None` without a vertex shader: the frame's varying size is
    /// the layout's (`generic_size_B`, pan_csf.c:1506-1507), which the
    /// product's record carries (snir/product.rs).
    pub layout: Option<[Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS]>,
    /// The fragment shader's sampler uniforms' indices, as
    /// [`vertex_and_samplers`] gives the vertex shader's.
    pub samplers: Bindings,
    /// Where `nir_opt_varyings`' compaction took each slot of `layout`
    /// from: the varyings' final places before it
    /// (`assign_final_varying_locations`), which name the program's
    /// varyings ([`opt_varyings::Origins`]; none without a vertex shader).
    pub origins: opt_varyings::Origins,
}

/// [`fragment`], and what the product's record takes of the program
/// ([`LinkedFragment`]).
pub fn fragment_and_layout(
    sh: &mut Shader,
    vs: Option<&mut Shader>,
    opts: &FragmentOptions,
    trace: Trace,
) -> R<LinkedFragment> {
    let mut trace = trace;
    let mut run = Run::new(&mut trace, opts.arch);
    if sh.stage != Stage::Fragment {
        return refuse("pipeline::fragment", "a vertex shader");
    }
    reachable_only(sh)?;
    fs_link_head(&mut run, sh, &opts.link)?;
    let mut origins = opt_varyings::Origins::NONE;
    let layout = match vs {
        Some(vs) => {
            let mut none: Trace = None;
            let mut vrun = Run::new(&mut none, opts.arch);
            let (l, o) = link_vertex(&mut run, sh, &mut vrun, vs, &opts.link)?;
            origins = o;
            Some(l)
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
    let (info, fragcolor_lowered) = fs_create(&mut run, sh)?;
    fs_compile(&mut run, sh, opts.nr_cbufs_for_fragcolor, fragcolor_lowered, layout.as_ref().map(|l| &l[..]))?;
    sh.lowered_for = Some(opts.arch);
    Ok(LinkedFragment { info, layout, samplers: run.samplers, origins })
}

/// The link of the fragment shader `sh`, from its `nir_opt_varyings` on,
/// with the vertex shader `vs` at its `ssa` point, and `vs` through the
/// state tracker and the driver's create: its varying layout and
/// `nir_opt_varyings`' origins. `run` is the fragment shader's, `vrun` the
/// vertex shader's.
fn link_vertex(
    run: &mut Run,
    sh: &mut Shader,
    vrun: &mut Run,
    vs: &mut Shader,
    link: &VaryingLink,
) -> R<([Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS], opt_varyings::Origins)> {
    if vs.stage != Stage::Vertex {
        return refuse("pipeline::fragment", "a vertex shader that is not one");
    }
    reachable_only(vs)?;
    vs_link_head(vrun, vs, link)?;
    let (p, origins) = link_stages(vs, run, sh)?;
    vs_link_tail(vrun, vs, p.producer)?;
    fs_link_tail(run, sh, p.consumer)?;
    /* gl_nir_link_uniforms (gl_nir_linker.c:4177) runs once for the
     * program, after both stages' link: each stage takes the other
     * stage's references for its arrays' sizes and gets its own
     * samplers' units (as `vertex` does for its stage), so the
     * vertex shader's gl_nir_lower_samplers below finds them */
    let vs_refs = link_uniforms::add_var_use_shader(vs)?;
    let fs_refs = link_uniforms::add_var_use_shader(sh)?;
    link_uniforms_sizes(run, sh, Some(vs_refs.as_slice()))?;
    link_uniforms_sizes(vrun, vs, Some(fs_refs.as_slice()))?;
    vs_state_tracker(vrun, vs, vrun.arch)?;
    Ok((vs_driver_create(vrun, vs)?, origins))
}

/// The state tracker and the driver's create on the linked fragment
/// shader: its info, and whether it wrote gl_FragColor
/// (`so->fragcolor_lowered`, pan_shader.c:555-561), which
/// [`fs_driver_create`] lowers.
fn fs_create(run: &mut Run, sh: &mut Shader) -> R<(io_fs::FsInfo, bool)> {
    vs_state_tracker(run, sh, run.arch)?;
    let fragcolor_lowered = outputs_written(sh) & (1 << io_fs::FRAG_RESULT_COLOR) != 0;
    Ok((fs_driver_create(run, sh)?, fragcolor_lowered))
}

/// What [`link_pair`] gives of a program besides its two shaders.
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub struct LinkedPair {
    /// The arch the program was linked for.
    pub arch: u32,
    /// The vertex shader's varying layout ([`LinkedFragment::layout`]).
    pub layout: [Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS],
    /// Each stage's sampler uniforms' indices.
    pub vs_samplers: Bindings,
    pub fs_samplers: Bindings,
    /// [`LinkedFragment::origins`].
    pub origins: opt_varyings::Origins,
    /// The fragment shader's info, and that it wrote gl_FragColor.
    pub info: io_fs::FsInfo,
    fragcolor_lowered: bool,
}

/// The program's two shaders, at their `ssa` points, through the link, the
/// state tracker and the driver's create: where Mesa has one shader a
/// stage, which each compile clones (`panfrost_shader_compile`,
/// pan_shader.c:105). [`super::vertex_of`] and [`fragment_of`] are those
/// compiles.
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
///
/// The vertex shader's half works below the fragment shader's tables, so
/// what its tables leave behind goes in one step after it: both shaders are
/// packed down to `mark`.
///
/// # Safety
/// Above `mark` nothing of the shaders' arena is read again but the two
/// shaders.
pub unsafe fn link_pair<'r, 'a>(
    vs: &mut Shader<'r, 'a>,
    fs: &mut Shader<'r, 'a>,
    arch: u32,
    link: &VaryingLink,
    mark: usize,
) -> R<LinkedPair> {
    let (mut fs_none, mut vs_none): (Trace, Trace) = (None, None);
    let mut run = Run::new(&mut fs_none, arch);
    let mut vrun = Run::new(&mut vs_none, arch);
    if fs.stage != Stage::Fragment {
        return refuse("pipeline::link_pair", "a vertex shader for the fragment shader");
    }
    reachable_only(fs)?;
    fs_link_head(&mut run, fs, link)?;
    let (layout, origins) = link_vertex(&mut run, fs, &mut vrun, vs, link)?;
    // SAFETY: the caller's contract; `layout` and `origins` hold no
    // reference.
    unsafe { compact_linked(fs.arena, &mut [&mut *vs, &mut *fs], &mut [], mark) }?;
    let (info, fragcolor_lowered) = fs_create(&mut run, fs)?;
    Ok(LinkedPair {
        arch,
        layout,
        vs_samplers: vrun.samplers,
        fs_samplers: run.samplers,
        origins,
        info,
        fragcolor_lowered,
    })
}

/// The driver at compile time on `sh`, a copy of the fragment shader of the
/// program `pair`, for a framebuffer of `nr_cbufs` colour buffers
/// ([`FragmentOptions::nr_cbufs_for_fragcolor`]).
#[cfg(any(feature = "host-test", feature = "mali-bifrost"))]
pub fn fragment_of(sh: &mut Shader, pair: &LinkedPair, nr_cbufs: u32) -> R<()> {
    let mut none: Trace = None;
    let mut run = Run::new(&mut none, pair.arch);
    fs_compile(&mut run, sh, nr_cbufs, pair.fragcolor_lowered, Some(&pair.layout[..]))?;
    sh.lowered_for = Some(pair.arch);
    Ok(())
}

/// The link on the fragment shader up to `nir_opt_varyings`:
/// `gl_nir_link_varyings` from its `gl_nir_opts` on, then its side of
/// `nir_opt_varyings_bulk` up to the pass (as [`vs_link_head`]).
pub(super) fn fs_link_head(run: &mut Run, sh: &mut Shader, link: &VaryingLink) -> R<()> {
    /* done ahead of the link when the caller ran it there
     * (link.rs `link_opts_ahead`) */
    if !core::mem::take(&mut sh.link_opts_run) {
        gl_nir_opts(run, sh, 3)?;
    }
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
    /* no nir_lower_io_indirect_loads (:1476-1479): the fragment stage is
     * in Panfrost's support_indirect_inputs (bifrost_compile.h:146-148),
     * so an input load keeps its run-time offset through the link */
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
    run.pass(sh, "nir_opt_move_to_top", opt_move_to_top::opt_move_to_top)?;
    run.pass(sh, "nir_lower_io_to_scalar", |sh| io_link::lower_io_to_scalar(sh, mode::SHADER_IN))?;
    gl_nir_opts(run, sh, 0)
}

/// The link on the fragment shader after `nir_opt_varyings` (as
/// [`vs_link_tail`]).
pub(super) fn fs_link_tail(run: &mut Run, sh: &mut Shader, progress: bool) -> R<()> {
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
    /* pan_shader.c:568-569 */
    run.pass(sh, "nir_lower_indirect_derefs_to_if_else_trees", |sh| {
        lower_indirect_derefs::lower_indirect_derefs_to_if_else_trees(sh, mode::SHADER_IN | mode::SHADER_OUT, u32::MAX)
    })?;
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
    nr_cbufs: u32,
    fragcolor_lowered: bool,
    varying_layout: Option<&[Option<VaryingSlot>]>,
) -> R<()> {
    let arch = run.arch;
    /* panfrost_shader_compile clones the shader (pan_shader.c:105) */
    sh.clone_uses_order();
    /* key->fs.nr_cbufs_for_fragcolor is set only when gl_FragColor was
     * lowered (panfrost_build_fs_key, pan_shader.c:318-321; the
     * precompile, :490-491) */
    if fragcolor_lowered && nr_cbufs != 0 {
        run.pass(sh, "panfrost_nir_remove_fragcolor_stores", |sh| {
            io_fs::panfrost_nir_remove_fragcolor_stores(sh, nr_cbufs)
        })?;
    }
    /* key->fs.sprite_coord_enable (nir_lower_texcoord_replace_late) acts
     * on gl_PointCoord; clip planes and line smoothing are not ES 2 state */
    run.guard(sh, "nir_lower_texcoord_replace_late", no_builtin_input)?;
    /* lower_sample_mask_writes (pan_shader.c:66-91) */
    run.guard(sh, "nir_shader_intrinsics_pass", no_sample_mask_store)?;
    if run.arch >= 9 {
        run.pass(sh, "panfrost_nir_lower_res_indices", lower_res_indices)?;
    } else {
        /* mid_lower_res_indices (pan_nir_lower_res_indices.c:38-121) moves
         * only a texel buffer's txf and the image accesses, which
         * pan_nir_lower_tex and the image guards refuse */
        run.guard(sh, "panfrost_nir_lower_res_indices", not_in_the_table)?;
    }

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
    run.pass(sh, "nir_lower_frag_coord_to_pixel_coord", lower_frag_coord::nir_lower_frag_coord_to_pixel_coord)?;
    run.pass(sh, "pan_nir_lower_var_special_pan", lower_frag_coord::pan_nir_lower_var_special_pan)?;
    /* bi_fp32_varying_mask: the flat inputs and the texture coordinates
     * stay 32-bit */
    let fp32 = flat_varyings(sh) | texcoord_varyings(sh);
    run.pass(sh, "nir_lower_mediump_io", |sh| {
        lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !fp32)
    })?;
    run.guard(sh, "bifrost_nir_lower_load_output", not_in_the_table)?;
    /* pan_varying_collect_formats (bifrost_nir.c:920-924): see
     * io_fs::pan_nir_lower_fs_inputs */
    run.pass(sh, "pan_nir_lower_fs_inputs", |sh| io_fs::pan_nir_lower_fs_inputs(sh, arch, Some(layout)))?;
    run.pass(sh, "pan_nir_lower_fs_outputs", |sh| io_fs::pan_nir_lower_fs_outputs(sh, false))?;
    postprocess_tail(run, sh, arch)?;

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

/// The flat inputs' part of `bi_fp32_varying_mask` (bifrost_nir.c:
/// 491-496): a bit per slot of each `INTERP_MODE_FLAT` input variable
/// (`glsl_count_attribute_slots`, the vec4 slots of ES 2's types).
fn flat_varyings(sh: &Shader) -> u64 {
    let mut mask = 0u64;
    for v in (0..sh.num_vars()).map(VarId) {
        let var = sh.var(v);
        if var.mode == mode::SHADER_IN && var.interpolation == INTERP_MODE_FLAT && (0..64).contains(&var.location) {
            for s in 0..io_link::type_size_vec4(var.ty) {
                if let Some(bit) = 1u64.checked_shl(var.location as u32 + s) {
                    mask |= bit;
                }
            }
        }
    }
    mask
}

/// `INTERP_MODE_FLAT` (shader_enums.h).
const INTERP_MODE_FLAT: u8 = 2;

/// The texture coordinates' part of `bi_fp32_varying_mask`
/// (bifrost_nir.c:449-503): the varyings a look-up reads as its whole
/// coordinate, a bit per location (`bi_gather_texcoords`, :449-483: the
/// coordinate's first two components resolve to one
/// `load_interpolated_input`), which the hardware can then sample
/// directly (VAR_TEX).
pub(super) fn texcoord_varyings(sh: &Shader) -> u64 {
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
