// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_resize_varying_io.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_nir_resize_varying_io.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `pan_nir_resize_varying_io`.

use super::super::io_vs::VaryingSlot;
use super::super::metadata;
use super::super::nir_builder;
use super::super::{AluType, Builder, Cursor, Kind, NirIndex, NirIntrinsic, NirOp, Shader, Stage};
use super::{refuse, R};

/// `pan_nir_resize_varying_io` (pan_nir_resize_varying_io.c:9-120): a
/// vertex shader's store or a fragment shader's input load whose layout
/// slot has its bit size loses its mediump mark (and progresses only
/// then); `layout` is the vertex shader's. A vertex shader's 32-bit float
/// store whose slot is 16-bit (the point size's) stores its `f2f16`
/// (:80-100). Refused: a store the layout has no slot for, a load it has
/// none for (Mesa makes it a zero), a load of another size than its slot
/// (Mesa converts it after the load) and other store conversions.
pub(super) fn resize_varying_io(sh: &mut Shader, layout: &[Option<VaryingSlot>]) -> R<bool> {
    const PASS: &str = "pan_nir_resize_varying_io";
    nir_builder::intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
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
