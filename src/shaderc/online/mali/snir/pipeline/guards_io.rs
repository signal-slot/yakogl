// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_noperspective.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_nir_lower_noperspective.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The guards on inputs, outputs and stores: constant offsets, no
//! built-in or noperspective input, no sample mask, whole write masks.

use super::super::io_fs;
use super::super::io_link;
use super::super::mode;
use super::super::nir_builder;
use super::super::{Kind, NirIndex, NirIntrinsic, Shader, Stage, VarId};
use super::guards::each;
use super::{refuse, R};

/// Every IO offset is a constant (`nir_lower_io_indirect_loads`).
pub(super) fn constant_io_offsets(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
        let n = match op {
            NirIntrinsic::LoadInput => 0,
            NirIntrinsic::LoadInterpolatedInput | NirIntrinsic::StoreOutput => 1,
            _ => return Ok(()),
        };
        match nir_builder::src_as_const(sh, sh.instr_src(i, n)) {
            Some(_) => Ok(()),
            None => refuse(pass, "an IO access at a run-time offset"),
        }
    })
}

/// No fragment input at a built-in location (gl_FragCoord,
/// gl_PointCoord, gl_FrontFacing), as a variable or a load: what
/// `nir_lower_texcoord_replace_late` acts on.
pub(super) fn no_builtin_input(sh: &Shader, pass: &'static str) -> R<()> {
    const SHAPE: &str = "a built-in input (gl_FragCoord, gl_PointCoord, gl_FrontFacing)";
    if sh.stage != Stage::Fragment {
        return Ok(());
    }
    for v in (0..sh.num_vars()).map(VarId) {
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

/// No vertex input the link did not place: the translation's variable of
/// an inactive attribute (`from_ir::UNPLACED_ATTRIB`, a dead alias whose
/// loads stand in dead code alone) is gone after the dead inputs'
/// removal, as Mesa's compile drops it before its link places anything.
pub(super) fn no_unplaced_attrib(sh: &Shader, pass: &'static str) -> R<()> {
    for v in (0..sh.num_vars()).map(VarId) {
        let var = sh.var(v);
        if var.mode == mode::SHADER_IN && var.location == super::super::from_ir::UNPLACED_ATTRIB {
            return refuse(pass, "a live load of an attribute the link did not place (inactive)");
        }
    }
    Ok(())
}

/// No store to `FRAG_RESULT_SAMPLE_MASK` (`lower_sample_mask_writes`,
/// pan_shader.c:66-91).
pub(super) fn no_sample_mask_store(sh: &Shader, pass: &'static str) -> R<()> {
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
pub(super) fn no_noperspective_load(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel | NirIntrinsic::LoadBarycentricCentroid, .. }
            if sh.index(i, NirIndex::InterpMode) == Some(INTERP_MODE_NOPERSPECTIVE) =>
        {
            refuse(pass, "a noperspective input")
        }
        _ => Ok(()),
    })
}

/// `nir_lower_wrmasks` (nir_lower_wrmasks.c:17-111) splits a
/// `store_ssbo`, `store_shared`, `store_global` or `store_scratch` whose
/// write mask is not all of its components (:20-33); it leaves every
/// other store, `store_deref` and `store_output` among them, as it is.
/// Of the four, snir has `store_global` and `store_scratch`.
pub(super) fn contiguous_write_masks(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op: NirIntrinsic::StoreGlobal | NirIntrinsic::StoreScratch, num_components, .. } =
            sh.instr(i).kind
        else {
            return Ok(());
        };
        let Some(m) = sh.index(i, NirIndex::WriteMask) else { return Ok(()) };
        if m as u32 != (1u32 << num_components) - 1 {
            return refuse(pass, "a store_global or store_scratch of part of its value");
        }
        Ok(())
    })
}

/// `nir_opt_shrink_stores` shrinks a store whose value has more
/// components than its mask writes.
pub(super) fn full_store_masks(sh: &Shader, pass: &'static str) -> R<()> {
    each(sh, &mut |i| {
        let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(()) };
        if op != NirIntrinsic::StoreGlobal && op != NirIntrinsic::StoreOutput {
            return Ok(());
        }
        let m = sh.index(i, NirIndex::WriteMask).unwrap_or(0) as u32;
        let comps = sh.def(sh.src_def(sh.instr_src(i, 0))).comps as u32;
        if m != (1 << comps) - 1 {
            return refuse(pass, "a store of more components than it writes");
        }
        Ok(())
    })
}
