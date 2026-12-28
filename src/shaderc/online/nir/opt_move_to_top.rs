// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2025 Advanced Micro Devices, Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move_to_top.c
// Upstream-Copyright: Copyright 2025 Advanced Micro Devices, Inc. (nir_opt_move_to_top.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_move_to_top` with the options `nir_opt_varyings_bulk` gives a
//! fragment shader (`nir_move_to_entry_block_only |
//! nir_move_to_top_input_loads_simple`, nir_opt_varyings.c:6201-6205): an
//! input load outside the start block moves to the end of the start
//! block, the sources it needs before it (ALU, `load_const`, `undef` and
//! the barycentric loads), in their order, when each can be speculated.
//!
//! Of the intrinsics the pass names, the generated table has
//! `load_barycentric_pixel`, `load_barycentric_centroid`, `load_input` and `load_interpolated_input`;
//! the others (the other barycentrics, the per-primitive and per-vertex
//! inputs, the AMD loads) and the output loads `nir_is_output_load` names
//! are not in it and cannot occur.

use super::opt_sink::intrinsic_can_reorder;
use super::{metadata, Cursor, InstrId, Kind, NirIndex, NirIntrinsic, PassError, Shader};

type R<T> = Result<T, PassError>;

/// `PASS_FLAG_CAN_MOVE`, `PASS_FLAG_CANT_MOVE`, `PASS_FLAG_MOVED` (:28-30).
const CAN_MOVE: u8 = 1 << 0;
const CANT_MOVE: u8 = 1 << 1;
const MOVED: u8 = 1 << 2;

/// `ACCESS_CAN_SPECULATE` (shader_enums.h:1188).
const ACCESS_CAN_SPECULATE: i32 = 1 << 12;

/// `nir_instr_can_speculate` (nir.c:2958-2993) of the kinds that reach
/// it here (ALU, `load_const`, `undef`, an intrinsic).
fn instr_can_speculate(sh: &Shader, i: InstrId) -> R<bool> {
    match sh.instr(i).kind {
        Kind::Undef | Kind::LoadConst { .. } | Kind::Alu { .. } | Kind::Deref(_) => Ok(true),
        Kind::Intrinsic { .. } => {
            if !intrinsic_can_reorder(sh, i)? {
                return Ok(false);
            }
            Ok(match sh.index(i, NirIndex::Access) {
                Some(access) => access & ACCESS_CAN_SPECULATE != 0,
                None => true,
            })
        }
        _ => Ok(false),
    }
}

/// `can_move_src_to_top` (:32-110) of the instruction a source reads.
fn can_move_src_to_top(sh: &mut Shader, i: InstrId) -> R<bool> {
    let flags = sh.instr(i).pass_flags;
    if flags & CANT_MOVE != 0 {
        return Ok(false);
    }
    if flags & CAN_MOVE != 0 {
        return Ok(true);
    }
    let start = sh.start_block();
    /* nir_move_to_entry_block_only: already in the entry block */
    if sh.instr(i).block == start {
        sh.instr_mut(i).pass_flags |= CAN_MOVE | MOVED;
        return Ok(true);
    }
    match sh.instr(i).kind {
        Kind::Alu { .. } | Kind::LoadConst { .. } | Kind::Undef => {}
        Kind::Intrinsic { op, .. } => {
            if !matches!(
                op,
                NirIntrinsic::LoadBarycentricPixel
                    | NirIntrinsic::LoadBarycentricCentroid
                    | NirIntrinsic::LoadInput
                    | NirIntrinsic::LoadInterpolatedInput
            ) {
                sh.instr_mut(i).pass_flags |= CANT_MOVE;
                return Ok(false);
            }
            /* the instruction is not in the start block here (:91-95) */
        }
        _ => {
            sh.instr_mut(i).pass_flags |= CANT_MOVE;
            return Ok(false);
        }
    }
    if !instr_can_speculate(sh, i)? {
        sh.instr_mut(i).pass_flags |= CANT_MOVE;
        return Ok(false);
    }
    /* nir_foreach_src: stops at the first that cannot move */
    let mut s = sh.instr(i).first_src;
    while !s.is_none() {
        let src = sh.def_instr(sh.src_def(s));
        if !can_move_src_to_top(sh, src)? {
            sh.instr_mut(i).pass_flags |= CANT_MOVE;
            return Ok(false);
        }
        s = sh.src(s).next_src;
    }
    sh.instr_mut(i).pass_flags |= CAN_MOVE;
    Ok(true)
}

/// `move_src` (:112-125): the sources first, then the instruction, each
/// after the last one moved.
fn move_src(sh: &mut Shader, i: InstrId, cursor: &mut Cursor) -> R<()> {
    if sh.instr(i).pass_flags & MOVED != 0 {
        return Ok(());
    }
    let mut s = sh.instr(i).first_src;
    while !s.is_none() {
        let src = sh.def_instr(sh.src_def(s));
        move_src(sh, src, cursor)?;
        s = sh.src(s).next_src;
    }
    sh.instr_move(*cursor, i)?;
    *cursor = Cursor::AfterInstr(i);
    sh.instr_mut(i).pass_flags |= MOVED;
    Ok(())
}

/// `handle_load` (:127-189) with `nir_move_to_entry_block_only |
/// nir_move_to_top_input_loads_simple`.
fn handle_load(sh: &mut Shader, i: InstrId, cursor: &mut Option<Cursor>) -> R<bool> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(false) };
    let start = sh.start_block();
    if sh.instr(i).block == start {
        return Ok(false);
    }
    let mut mv = false;
    /* nir_intrinsic_has_io_semantics, has_dest, !nir_is_output_load */
    if sh.io_semantics(i).is_some() && op.info().has_dest {
        if op == NirIntrinsic::LoadInterpolatedInput {
            let b = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            /* pixel, centroid or sample: the simple option */
            mv |= matches!(
                sh.instr(b).kind,
                Kind::Intrinsic { op: NirIntrinsic::LoadBarycentricPixel | NirIntrinsic::LoadBarycentricCentroid, .. }
            );
        } else {
            mv = true;
        }
    }
    if !mv {
        return Ok(false);
    }
    /* Initialize the cursor only once per function. */
    let mut c = cursor.unwrap_or(Cursor::AfterBlock(start));
    if !can_move_src_to_top(sh, i)? {
        *cursor = Some(c);
        return Ok(false);
    }
    move_src(sh, i, &mut c)?;
    *cursor = Some(c);
    Ok(true)
}

/// `nir_opt_move_to_top` (:191-198): the pass flags cleared, then every
/// intrinsic in block order (`nir_shader_intrinsics_pass`).
pub fn opt_move_to_top(sh: &mut Shader) -> R<bool> {
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            sh.instr_mut(i).pass_flags = 0;
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut progress = false;
    let mut cursor = None;
    /* nir_foreach_block_safe, nir_foreach_instr_safe */
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_b = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if matches!(sh.instr(i).kind, Kind::Intrinsic { .. }) {
                progress |= handle_load(sh, i, &mut cursor)?;
            }
            i = next;
        }
        b = next_b;
    }
    sh.progress(progress, metadata::NONE);
    Ok(progress)
}
