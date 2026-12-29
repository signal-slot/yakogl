// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (the pass order)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (bifrost_nir.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bifrost_postprocess_nir`'s parts that every stage runs, before and
//! after the stage's own passes.

use super::super::io_vs::{self, VaryingSlot};
use super::super::lower_alu;
use super::super::lower_alu_width;
use super::super::lower_bit_size;
use super::super::lower_explicit_io;
use super::super::lower_flrp;
use super::super::lower_idiv;
use super::super::lower_indirect_derefs;
use super::super::lower_load_const_to_scalar;
use super::super::lower_phis_to_scalar;
use super::super::lower_vars_to_ssa;
use super::super::mode;
use super::super::opt_constant_folding;
use super::super::opt_dce;
use super::super::opt_idiv_const;
use super::super::opt_move;
use super::super::opt_sink::{self, move_options as mv};
use super::super::pan_lower_tex;
use super::super::remove_dead_variables;
use super::super::Shader;
use super::guards::{has_local_variables, not_in_the_table};
use super::guards_alu::{int64_native, no_lower_alu_op, no_wide_phi};
use super::loops::bi_optimize_loop;
use super::resize_varying_io::resize_varying_io;
use super::{Run, R};

/// `bifrost_postprocess_nir` (bifrost_nir.c:864-1093) up to the stage's
/// own passes: the image passes (`pan_nir_lower_image_64bit` from arch 9,
/// `pan_nir_lower_image_ms` below it: no image here), the code motion, the
/// varying sizes (arch 9 and up, :901-902).
pub(super) fn postprocess_head(run: &mut Run, sh: &mut Shader, layout: &[Option<VaryingSlot>]) -> R<()> {
    if run.arch >= 9 {
        run.guard(sh, "pan_nir_lower_image_64bit", not_in_the_table)?;
    }
    run.guard(sh, "nir_lower_image_atomics_to_global", not_in_the_table)?;
    if run.arch < 9 {
        run.guard(sh, "pan_nir_lower_image_ms", not_in_the_table)?;
    }
    run.guard(sh, "pan_nir_lower_buf_image_access", not_in_the_table)?;
    let move_all = mv::CONST_UNDEF | mv::LOAD_UBO | mv::COMPARISONS | mv::COPIES | mv::LOAD_SSBO;
    run.pass(sh, "nir_opt_sink", |sh| opt_sink::opt_sink(sh, move_all))?;
    run.pass(sh, "nir_opt_move", |sh| opt_move::opt_move(sh, move_all))?;
    if run.arch >= 9 {
        run.pass(sh, "pan_nir_resize_varying_io", |sh| resize_varying_io(sh, layout))?;
    }
    Ok(())
}

/// `bifrost_postprocess_nir` after the stage's own passes
/// (bifrost_nir.c:957-1093): textures, locals, memory access sizes, the
/// integer and bit-size lowering, then `bi_optimize_loop`. `arch` is
/// `pan_arch(gpu_id)`.
pub(super) fn postprocess_tail(run: &mut Run, sh: &mut Shader, arch: u32) -> R<()> {
    run.pass(sh, "pan_nir_lower_tex", |sh| pan_lower_tex::pan_nir_lower_tex(sh, arch))?;
    run.guard(sh, "pan_nir_lower_image", not_in_the_table)?;
    run.guard(sh, "nir_lower_scratch_to_var", not_in_the_table)?;
    if has_local_variables(sh) {
        /* bifrost_nir.c:981-982 */
        run.pass(sh, "nir_lower_indirect_derefs_to_if_else_trees", |sh| {
            lower_indirect_derefs::lower_indirect_derefs_to_if_else_trees(sh, mode::FUNCTION_TEMP, 8)
        })?;
        run.pass(sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        run.pass(sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
        run.pass(sh, "nir_opt_dce", opt_dce::opt_dce)?;
        run.pass(sh, "nir_remove_dead_variables", |sh| {
            remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP)
        })?;
        /* bifrost_nir.c:998-1006: a 32-bit pointer size, so
         * nir_address_format_32bit_offset */
        run.pass(sh, "nir_lower_vars_to_explicit_types", lower_explicit_io::lower_vars_to_explicit_types)?;
        run.pass(sh, "nir_lower_explicit_io", lower_explicit_io::lower_explicit_io)?;
    }
    run.pass(sh, "nir_lower_mem_access_bit_sizes", |sh| io_vs::lower_mem_access_bit_sizes(sh, arch))?;
    run.guard(sh, "nir_lower_ssbo", not_in_the_table)?;
    run.guard(sh, "nir_lower_subgroups", not_in_the_table)?;
    run.guard(sh, "nir_shader_intrinsics_pass", not_in_the_table)?;
    run.pass(sh, "nir_opt_idiv_const", |sh| opt_idiv_const::opt_idiv_const(sh, 8))?;
    run.guard(sh, "nir_lower_64bit_phis", no_wide_phi)?;
    run.guard(sh, "nir_lower_int64", int64_native)?;
    run.pass(sh, "nir_lower_idiv", lower_idiv::lower_idiv)?;
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.pass(sh, "nir_lower_alu", lower_alu::lower_alu)?;
    run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
    run.pass(sh, "nir_lower_bit_size", lower_bit_size::lower_bit_size)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_lower_load_const_to_scalar", lower_load_const_to_scalar::lower_load_const_to_scalar)?;
    run.pass(sh, "nir_lower_phis_to_scalar", |sh| {
        lower_phis_to_scalar::lower_phis_to_scalar(sh, lower_phis_to_scalar::Filter::Bifrost)
    })?;
    bi_optimize_loop(run, sh, false)
}
