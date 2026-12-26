// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_compiler.c (the pass order)
// Upstream: Mesa 26.2.1 src/gallium/drivers/panfrost/pan_blend_cso.c (the blend shader's pass
//    order)
// Upstream-Copyright: Copyright (C) 2018 Alyssa Rosenzweig (pan_blend_cso.c)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (bifrost_nir.c, pan_compiler.c,
//    pan_blend_cso.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! A blend shader through the driver's passes.

use super::super::io_fs;
use super::super::io_link;
use super::super::lower_frag_coord;
use super::super::lower_load_const_to_scalar;
use super::super::lower_mediump_io;
use super::super::lower_phis_to_scalar;
use super::super::lower_tex;
use super::super::lower_var_copies;
use super::super::mode;
use super::super::opt_constant_folding;
use super::super::opt_copy_prop;
use super::super::opt_dce;
use super::super::opt_move;
use super::super::opt_sink::{self, move_options as mv};
use super::super::{Shader, Stage};
use super::guards::{lower_returns, no_copy_deref, no_halt, not_in_the_table, reachable_only};
use super::guards_io::no_noperspective_load;
use super::loops::{bi_optimize_late, bi_optimize_loop};
use super::postprocess::postprocess_tail;
use super::{refuse, Run, Trace, R};

/// A blend shader as `GENX(pan_blend_create_shader)` builds it
/// (`blend_nir::build_snir`), through the passes
/// `GENX(pan_blend_get_shader_locked)` runs on it (pan_blend_cso.c:93-117):
/// `pan_preprocess_nir`, `pan_postprocess_nir` with `inputs.is_blend` and
/// no varying layout, and `pan_shader_compile` up to the selection (one
/// variant, `BI_IDVS_NONE`), on v10. The NIR left is what
/// `blend::shader_snir` selects.
pub fn blend(sh: &mut Shader, trace: Trace) -> R<()> {
    blend_on(sh, trace, 10)
}

/// [`blend`] on `arch`: 10 (the Mali-G610), or 7 (the Mali-G31), whose
/// NIR left the Bifrost selection takes (`snir::blend_bifrost`).
pub fn blend_on(sh: &mut Shader, trace: Trace, arch: u32) -> R<()> {
    let mut trace = trace;
    let mut run = Run::new(&mut trace, arch);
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
    run.pass(sh, "nir_lower_frag_coord_to_pixel_coord", lower_frag_coord::nir_lower_frag_coord_to_pixel_coord)?;
    run.pass(sh, "pan_nir_lower_var_special_pan", lower_frag_coord::pan_nir_lower_var_special_pan)?;
    /* bi_fp32_varying_mask: a blend shader has no input */
    run.pass(sh, "nir_lower_mediump_io", |sh| {
        lower_mediump_io::lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !0)
    })?;
    run.guard(sh, "bifrost_nir_lower_load_output", not_in_the_table)?;
    /* pan_varying_collect_formats reads the inputs and outputs: none; with
     * is_blend no pan_nir_lower_fs_inputs */
    run.pass(sh, "pan_nir_lower_fs_outputs", |sh| io_fs::pan_nir_lower_fs_outputs(sh, false))?;
    postprocess_tail(run, sh, arch)?;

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
