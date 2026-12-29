// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2021, 2025 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_linker.c (the pass order)
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c (the pass order)
// Upstream-Copyright: Copyright (C) 2012, 2018 Intel Corporation (gl_nir_link_varyings.c,
//    gl_nir_linker.c)
// Upstream-Copyright: Copyright (C) 2021, 2025 Valve Corporation (gl_nir_link_varyings.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The link of the two stages: each stage up to `nir_opt_varyings`, the
//! pass on both, the varyings' final places and the uniforms' sizes.

use super::super::io_link::{self, VaryingLink};
use super::super::link_uniforms;
use super::super::link_varyings;
use super::super::lower_packed_varyings;
use super::super::lower_samplers;
use super::super::opt_constant_folding;
use super::super::opt_cse;
use super::super::opt_dce;
use super::super::opt_varyings;
use super::super::{Shader, Stage};
use super::fs::fs_link_head;
use super::guards::reachable_only;
use super::guards_alu::no_pack_op;
use super::loops::algebraic;
use super::loops::gl_nir_opts;
use super::vs::vs_link_head;
use super::{refuse, Run, Settled, Trace, R};

/// The vertex shader `vs`, at the `ssa` point, through its link up to
/// `nir_opt_varyings` ([`vertex`]'s first part, no trace). A caller
/// learns from it whether the vertex shader is refused before the link.
pub fn vertex_at_link(vs: &mut Shader, link: &VaryingLink) -> R<()> {
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, 10);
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
    let mut run = Run::new(&mut trace, 10);
    reachable_only(sh)?;
    gl_nir_opts(&mut run, sh, 3)
}

/// The link's first `gl_nir_opts` on a shader at the `ssa` point, ahead
/// of its link: what the link of either stage runs first ([`vs_link_head`],
/// [`fs_link_head`]), which then start after it (`Shader::link_opts_run`).
/// The loop reads the shader alone, so a caller that translates the two
/// stages one after the other runs it on the first before it translates
/// the second: the first is then a few hundredths of its tables at the
/// `ssa` point while the second's translation works above it
/// (snir/product.rs `run`; docs/notes/mali-shader-nir.md, "The scratch
/// arena"). No trace: a caller that follows Mesa's print stream runs the
/// link whole.
pub fn link_opts_ahead(sh: &mut Shader, arch: u32) -> R<()> {
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, arch);
    reachable_only(sh)?;
    gl_nir_opts(&mut run, sh, 3)?;
    sh.link_opts_run = true;
    Ok(())
}

/// The fragment shader `fs`, at the `ssa` point, through its link up to
/// `nir_opt_varyings` ([`fragment`]'s first part, no trace).
pub fn fragment_at_link(fs: &mut Shader, link: &VaryingLink) -> R<()> {
    let mut trace: Trace = None;
    let mut run = Run::new(&mut trace, 10);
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
/// caller's tails). Also where the pass's compaction took each varying
/// slot it filled from ([`opt_varyings::Origins`]).
pub(super) fn link_stages(
    vs: &mut Shader,
    frun: &mut Run,
    fs: &mut Shader,
) -> R<(opt_varyings::Progress, opt_varyings::Origins)> {
    /* the pass holds both shaders' instructions by their ids around the
     * clean-up loop */
    let held = core::mem::replace(&mut frun.ids_held, true);
    let r = opt_varyings::opt_varyings_with_origins(vs, fs, &mut |fs| {
        let mut settled = Settled::default();
        loop {
            let mut progress = false;
            progress |= settled.pass(frun, fs, "nir_opt_dce", opt_dce::opt_dce)?;
            progress |= settled.pass(frun, fs, "nir_opt_cse", opt_cse::opt_cse)?;
            progress |= settled.pass(frun, fs, "nir_opt_algebraic", algebraic)?;
            progress |=
                settled.pass(frun, fs, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
            if !progress {
                return Ok(());
            }
        }
    });
    frun.ids_held = held;
    r
}

/// The final places of the stage's varyings: `assign_final_varying_locations`
/// (gl_nir_link_varyings.c:4299-4303, after the unused varyings are gone)
/// with `gl_nir_lower_packed_varyings` and `nir_lower_pack` on the stage
/// after it (:3895-3912), none a `NIR_PASS`
/// ([`link_varyings::assign_final_varying_locations`],
/// [`lower_packed_varyings::gl_nir_lower_packed_varyings`]). Without
/// `places` the first refuses a varying, so the packing has none to do.
pub(super) fn final_places(run: &mut Run, sh: &mut Shader, places: Option<&[link_varyings::Place]>) -> R<()> {
    run.silent(sh, |sh| link_varyings::assign_final_varying_locations(sh, places))?;
    if let Some(places) = places {
        run.silent(sh, |sh| lower_packed_varyings::gl_nir_lower_packed_varyings(sh, places))?;
    }
    /* gl_nir_lower_packed_varyings.c:1048-1049 */
    run.silent(sh, io_link::lower_global_vars_to_local)?;
    run.guard(sh, "nir_lower_pack", no_pack_op)?;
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
pub(super) fn link_uniforms_sizes(run: &mut Run, sh: &mut Shader, other: Option<&[(&str, u32)]>) -> R<()> {
    let own = link_uniforms::add_var_use_shader(sh)?;
    run.silent(sh, |sh| link_uniforms::update_array_sizes(sh, &own, other))?;
    /* the samplers' units (gl_nir_link_uniforms.c:1700-1720) */
    run.samplers = lower_samplers::opaque_indices(sh)?;
    Ok(())
}
