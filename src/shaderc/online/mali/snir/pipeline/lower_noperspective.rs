// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_noperspective.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_nir_lower_noperspective.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `pan_nir_lower_noperspective_vs`.

use super::super::io_link;
use super::super::io_vs;
use super::super::metadata;
use super::super::nir_builder;
use super::super::{Builder, CfKind, Cursor, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, Shader};
use super::{refuse, R};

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
pub(super) fn lower_noperspective_vs(sh: &mut Shader) -> R<bool> {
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
    let w_recip = nir_builder::channel(&mut b, value, 3)?;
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
    nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW | metadata::LOOP_ANALYSIS, &mut |sh, i| {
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
