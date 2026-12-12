// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2019-2026 Collabora, Ltd.
// SPDX-FileCopyrightText: 2022, 2026 Amazon.com, Inc. or its affiliates.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_collect_varyings.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2019-2026 Collabora, Ltd. (pan_nir_collect_varyings.c)
// Upstream-Copyright: Copyright (C) 2022, 2026 Amazon.com, Inc. or its affiliates
//    (pan_nir_collect_varyings.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The vertex shader's varying layout, as the driver builds it at create
//! time.

use super::super::io_link;
use super::super::io_vs::{self, VaryingSlot};
use super::super::{AluType, Kind, NirIndex, NirIntrinsic, Shader};
use super::{refuse, R};

/// `pan_varying_collect_formats(.., trust_varying_flat_highp_types false,
/// lower_mediump false)` and `pan_build_varying_layout_compact`
/// (pan_nir_collect_varyings.c:339-448) of a vertex shader: each output
/// location's slot at its driver location (`pan_res_handle_get_index` of
/// the store's base), the hardware ones (position, point size) as
/// `hw_varying_slots`, a generic one with the components its stores
/// reach and its offset packed by size (each aligned to its size's next
/// power of two). The walk also sets a generic output's store type to
/// `uint32` (`untrusted_type`: a vertex store counts as flat).
pub(super) fn varying_layout(sh: &mut Shader) -> R<[Option<VaryingSlot>; io_vs::PAN_MAX_VARYINGS]> {
    const PASS: &str = "pan_varying_collect_formats";
    /* slot_info per location: (type, index, count) */
    let mut slots = [(0i32, 0u32, 0u8); 64];
    let mut b = sh.start_block();
    while !b.is_none() {
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            if let Kind::Intrinsic { op: NirIntrinsic::StoreOutput, num_components, .. } = sh.instr(i).kind {
                let sem = sh.io_semantics(i).unwrap_or_default();
                if sem.no_varying {
                    i = sh.instr_next(i);
                    continue;
                }
                if sem.num_slots != 1 || sem.location as usize >= slots.len() {
                    return refuse(PASS, "an output of more than one slot");
                }
                let mut ty = sh.index(i, NirIndex::SrcType).unwrap_or(0);
                let size = AluType(ty as u8).size() as i32;
                if sem.location >= io_link::VARYING_SLOT_VAR0 && !sem.medium_precision {
                    /* untrusted_type: a store is flat, a 32-bit one uint */
                    ty = if size == 32 { AluType::UINT.0 as i32 | 32 } else { AluType::FLOAT.0 as i32 | size };
                    sh.set_index(i, NirIndex::SrcType, ty);
                }
                let count = num_components + sh.index(i, NirIndex::Component).unwrap_or(0) as u8;
                let index = (sh.index(i, NirIndex::Base).unwrap_or(0) as u32) & 0xff_ffff;
                let s = &mut slots[sem.location as usize];
                if s.0 != 0 && (s.0 != ty || s.1 != index) {
                    return refuse(PASS, "two stores of one output with other types or bases");
                }
                *s = (ty, index, s.2.max(count));
            }
            i = sh.instr_next(i);
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut layout = [None; io_vs::PAN_MAX_VARYINGS];
    let mut count = 0;
    for (loc, &(ty, index, n)) in slots.iter().enumerate() {
        if ty == 0 {
            continue;
        }
        let index = index as usize;
        if index >= layout.len() || layout[index].is_some() {
            return refuse(PASS, "two outputs at one driver location");
        }
        count = count.max(index + 1);
        let loc = loc as u8;
        layout[index] = Some(match loc {
            io_vs::slot::POS => VaryingSlot {
                location: loc,
                alu_type: AluType::FLOAT32,
                ncomps: 4,
                section: io_vs::VaryingSection::Position,
                offset: 0,
            },
            io_vs::slot::PSIZ => VaryingSlot {
                location: loc,
                alu_type: AluType::FLOAT16,
                ncomps: 1,
                section: io_vs::VaryingSection::Attribs,
                offset: 0,
            },
            l if l >= io_link::VARYING_SLOT_VAR0 => VaryingSlot {
                location: loc,
                alu_type: AluType(ty as u8),
                ncomps: n,
                section: io_vs::VaryingSection::Generic,
                offset: -1,
            },
            _ => return refuse(PASS, "a hardware output other than the position or the point size"),
        });
    }
    /* pan_build_varying_layout_compact */
    let mut generic_size = 0i32;
    for s in layout[..count].iter_mut().flatten() {
        if s.section != io_vs::VaryingSection::Generic {
            continue;
        }
        let size = s.ncomps as i32 * (s.alu_type.size() as i32 / 8);
        let alignment = (size as u32).next_power_of_two() as i32;
        let offset = (generic_size + alignment - 1) / alignment * alignment;
        generic_size = offset + size;
        s.offset = offset;
    }
    Ok(layout)
}
