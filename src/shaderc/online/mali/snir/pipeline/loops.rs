// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2018, 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_linker.c (the pass order)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (the pass order)
// Upstream-Copyright: Copyright (C) 2012, 2018 Intel Corporation (gl_nir_linker.c)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (bifrost_nir.c)
// Upstream-Copyright: Copyright (C) 2022 Alyssa Rosenzweig and Copyright (C) 2025 Arm Ltd.
//    (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The optimisation loops the stages share: `gl_nir_opts`,
//! `bi_optimize_loop`, `bi_optimize_late`, and the search passes they
//! call.

use super::super::deref;
use super::super::lower_alu_width;
use super::super::lower_bit_size;
use super::super::lower_flrp;
use super::super::lower_undef_to_zero;
use super::super::lower_var_copies;
use super::super::lower_vars_to_ssa;
use super::super::mode;
use super::super::opt_combine_stores;
use super::super::opt_constant_folding;
use super::super::opt_copy_prop;
use super::super::opt_copy_prop_vars;
use super::super::opt_cse;
use super::super::opt_dce;
use super::super::opt_dead_cf;
use super::super::opt_dead_write_vars;
use super::super::opt_find_array_copies;
use super::super::opt_idiv_const;
use super::super::opt_if;
use super::super::opt_load_store_vectorize;
use super::super::opt_loop;
use super::super::opt_loop_unroll;
use super::super::opt_move;
use super::super::opt_peephole_select;
use super::super::opt_phi_precision;
use super::super::opt_phi_to_bool;
use super::super::opt_remove_phis;
use super::super::opt_shrink_vectors;
use super::super::opt_sink::{self, move_options as mv};
use super::super::opt_undef;
use super::super::opt_vectorize;
use super::super::remove_dead_variables;
use super::super::search;
use super::super::split_vars;
use super::super::{PassError, Shader};
use super::fuse_io_cvt::fuse_io_cvt;
use super::guards_alu::{int64_native, no_lower_alu_op, no_pack_op};
use super::guards_io::{contiguous_write_masks, full_store_masks};
use super::lower_bool_to_bitsize::lower_bool_to_bitsize;
use super::{Run, Settled, R};

/// The search passes (search.rs) with the pass error of the others.
fn searched(r: Result<bool, search::SearchError>) -> R<bool> {
    r.map_err(|e| match e {
        search::SearchError::Refused { pass, shape } => PassError::Refused { pass, shape },
        search::SearchError::Mali(m) => PassError::Mali(m),
    })
}

pub(super) fn algebraic(sh: &mut Shader) -> R<bool> {
    searched(search::nir_opt_algebraic(sh))
}

fn algebraic_late(sh: &mut Shader) -> R<bool> {
    searched(search::nir_opt_algebraic_late(sh))
}

fn bifrost_algebraic_late(sh: &mut Shader) -> R<bool> {
    searched(super::super::bifrost_nir_lower_algebraic_late(sh))
}

fn bifrost_boolean_bitwise(sh: &mut Shader) -> R<bool> {
    searched(super::super::bifrost_nir_opt_boolean_bitwise(sh))
}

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
pub(super) fn gl_nir_opts(run: &mut Run, sh: &mut Shader, from: u32) -> R<()> {
    let mut first = true;
    let mut settled = Settled::default();
    loop {
        let mut progress = false;
        if !first || from == 0 {
            settled.pass(run, sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
            progress |= settled.pass(run, sh, "nir_remove_dead_variables", |sh| {
                remove_dead_variables::remove_dead_variables(sh, mode::FUNCTION_TEMP | mode::SHADER_TEMP)
            })?;
        }
        first = false;
        progress |= settled.pass(run, sh, "nir_opt_find_array_copies", opt_find_array_copies::opt_find_array_copies)?;
        progress |= settled.pass(run, sh, "nir_opt_copy_prop_vars", opt_copy_prop_vars::opt_copy_prop_vars)?;
        progress |= settled.pass(run, sh, "nir_opt_dead_write_vars", opt_dead_write_vars::opt_dead_write_vars)?;
        run.guard(sh, "nir_lower_alu", no_lower_alu_op)?;
        run.guard(sh, "nir_lower_pack", no_pack_op)?;
        progress |= settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= settled.pass(run, sh, "nir_opt_remove_phis", opt_remove_phis::opt_remove_phis)?;
        progress |= settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        if settled.pass(run, sh, "nir_opt_loop", opt_loop::opt_loop)? {
            progress = true;
            settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
            settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        }
        progress |= settled.pass(run, sh, "nir_opt_if", |sh| opt_if::opt_if(sh, 0))?;
        progress |= settled.pass(run, sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        progress |= settled.pass(run, sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= settled.pass(run, sh, "nir_opt_peephole_select", |sh| {
            opt_peephole_select::opt_peephole_select(sh, &GL_PEEPHOLE_SELECT)
        })?;
        progress |= settled.pass(run, sh, "nir_opt_phi_precision", opt_phi_precision::opt_phi_precision)?;
        progress |= settled.pass(run, sh, "nir_opt_algebraic", algebraic)?;
        progress |= settled.pass(run, sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= settled.pass(run, sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
        progress |= settled.pass_with(run, sh, "nir_opt_peephole_select", 1, |sh| {
            opt_peephole_select::opt_peephole_select(sh, &GL_PEEPHOLE_SELECT_DISCARD)
        })?;
        progress |= settled.pass(run, sh, "nir_opt_loop_unroll", opt_loop_unroll::opt_loop_unroll)?;
        if !progress {
            break;
        }
    }
    run.pass(sh, "nir_lower_flrp", |sh| lower_flrp::lower_flrp(sh, 16 | 32 | 64))?;
    run.pass(sh, "nir_lower_var_copies", lower_var_copies::lower_var_copies)?;
    Ok(())
}

/// `bi_optimize_loop` (bifrost_nir.c:202-276) on `run.arch`, with or
/// without `nir_opt_find_array_copies` (`allow_copies`). Below arch 9 it
/// has no `nir_opt_if` (:259-265).
pub(super) fn bi_optimize_loop(run: &mut Run, sh: &mut Shader, allow_copies: bool) -> R<()> {
    let mut settled = Settled::default();
    loop {
        let mut progress = false;
        progress |= settled
            .pass(run, sh, "nir_split_array_vars", |sh| split_vars::split_array_vars(sh, mode::FUNCTION_TEMP))?;
        progress |= settled.pass(run, sh, "nir_shrink_vec_array_vars", |sh| {
            split_vars::shrink_vec_array_vars(sh, mode::FUNCTION_TEMP)
        })?;
        progress |= settled.pass(run, sh, "nir_opt_deref", deref::opt_deref)?;
        progress |= settled.pass(run, sh, "nir_lower_vars_to_ssa", lower_vars_to_ssa::lower_vars_to_ssa)?;
        progress |= run.guard(sh, "nir_lower_wrmasks", contiguous_write_masks)?;
        if allow_copies {
            progress |=
                settled.pass(run, sh, "nir_opt_find_array_copies", opt_find_array_copies::opt_find_array_copies)?;
        }
        progress |= settled.pass(run, sh, "nir_opt_copy_prop_vars", opt_copy_prop_vars::opt_copy_prop_vars)?;
        progress |= settled.pass(run, sh, "nir_opt_dead_write_vars", opt_dead_write_vars::opt_dead_write_vars)?;
        progress |= settled.pass(run, sh, "nir_opt_combine_stores", |sh| {
            opt_combine_stores::opt_combine_stores(sh, opt_combine_stores::ALL_MODES)
        })?;
        progress |= settled.pass(run, sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
        progress |= settled.pass(run, sh, "nir_opt_vectorize", opt_vectorize::opt_vectorize)?;
        progress |= settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
        progress |= settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        progress |= settled.pass(run, sh, "nir_opt_cse", opt_cse::opt_cse)?;
        progress |= settled.pass(run, sh, "nir_opt_peephole_select", |sh| {
            opt_peephole_select::opt_peephole_select(sh, &BI_PEEPHOLE_SELECT)
        })?;
        progress |= settled.pass(run, sh, "nir_opt_idiv_const", |sh| opt_idiv_const::opt_idiv_const(sh, 8))?;
        progress |= settled.pass(run, sh, "nir_opt_algebraic", algebraic)?;
        progress |= settled.pass(run, sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
        progress |= settled.pass(run, sh, "nir_opt_dead_cf", opt_dead_cf::opt_dead_cf)?;
        if settled.pass(run, sh, "nir_opt_loop", opt_loop::opt_loop)? {
            progress = true;
            settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
            settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
        }
        if run.arch >= 9 {
            progress |= settled.pass(run, sh, "nir_opt_if", |sh| {
                opt_if::opt_if(sh, opt_if::OPTIMIZE_PHI_TRUE_FALSE | opt_if::AVOID_64BIT_PHIS)
            })?;
        }
        progress |= settled.pass(run, sh, "nir_opt_phi_to_bool", opt_phi_to_bool::opt_phi_to_bool)?;
        progress |= settled.pass(run, sh, "nir_opt_loop_unroll", opt_loop_unroll::opt_loop_unroll)?;
        progress |= settled.pass(run, sh, "nir_opt_remove_phis", opt_remove_phis::opt_remove_phis)?;
        progress |= settled.pass(run, sh, "nir_opt_undef", |sh| opt_undef::opt_undef(sh, false))?;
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
fn late_algebraic_round(run: &mut Run, settled: &mut Settled, sh: &mut Shader) -> R<bool> {
    let p = settled.pass(run, sh, "nir_opt_algebraic_late", algebraic_late)?;
    settled.pass(run, sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    settled.pass(run, sh, "nir_opt_constant_folding", opt_constant_folding::opt_constant_folding)?;
    settled.pass(run, sh, "nir_opt_copy_prop", opt_copy_prop::opt_copy_prop)?;
    settled.pass(run, sh, "nir_opt_dce", opt_dce::opt_dce)?;
    settled.pass(run, sh, "nir_opt_cse", opt_cse::opt_cse)?;
    Ok(p)
}

/// `bi_optimize_late` (bifrost_nir.c:279-397) on `run.arch`: below arch 9
/// `bifrost_nir_opt_boolean_bitwise` runs before
/// `pan_nir_lower_bool_to_bitsize` (:346-348).
pub(super) fn bi_optimize_late(run: &mut Run, sh: &mut Shader) -> R<()> {
    run.guard(sh, "nir_opt_shrink_stores", full_store_masks)?;
    bi_optimize_loop(run, sh, false)?;
    run.pass(sh, "nir_opt_shrink_vectors", opt_shrink_vectors::opt_shrink_vectors)?;
    run.pass(sh, "nir_opt_load_store_vectorize", opt_load_store_vectorize::opt_load_store_vectorize)?;
    run.pass(sh, "pan_nir_fuse_io_cvt", fuse_io_cvt)?;
    while run.pass(sh, "nir_opt_algebraic", algebraic)? {}
    run.guard(sh, "nir_lower_int64", int64_native)?;
    run.pass(sh, "nir_lower_bit_size", lower_bit_size::lower_bit_size)?;
    let (mut late, mut settled) = (true, Settled::default());
    while late {
        late = late_algebraic_round(run, &mut settled, sh)?;
    }
    if run.arch < 9 {
        run.pass(sh, "bifrost_nir_opt_boolean_bitwise", bifrost_boolean_bitwise)?;
    }
    run.pass(sh, "pan_nir_lower_bool_to_bitsize", lower_bool_to_bitsize)?;
    run.pass(sh, "nir_lower_alu_width", lower_alu_width::lower_alu_width)?;
    run.pass(sh, "nir_opt_vectorize", opt_vectorize::opt_vectorize)?;
    let mut late = false;
    while run.pass(sh, "bifrost_nir_lower_algebraic_late", bifrost_algebraic_late)? {
        late = true;
    }
    let mut settled = Settled::default();
    while late {
        late = late_algebraic_round(run, &mut settled, sh)?;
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
