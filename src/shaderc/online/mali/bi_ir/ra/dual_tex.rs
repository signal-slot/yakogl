// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora, Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_dual_tex.c
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost.h
//    (struct bifrost_dual_texture_operation, bi_dual_tex_as_u32)
// Upstream-Copyright: Copyright (C) 2021 Collabora, Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_opt_fuse_dual_texture` (bi_opt_dual_tex.c): two `TEXS_2D` of one
//! block with the same coordinates, the stage's default LOD mode and
//! texture and sampler indices below 4 become one `TEXC_DUAL`, placed where
//! the first was.
//!
//! Mesa pairs them through a hash set keyed by the two coordinate sources
//! (:100-136). Its order cannot reach the result: an instruction either
//! finds the one entry with its coordinates, fuses with it and removes it,
//! or is added, so the set never holds two entries with equal keys and a
//! lookup has one possible answer whatever the hash. The set is a list
//! here, searched by the same equality (`coord_equal`: the two `bi_index`
//! compared bit for bit, the `^` flags included).

use alloc::vec::Vec;

use super::Ctx;
use crate::{modifier, opc, Index, Instr, Stage};

/// bifrost.h `BIFROST_TEXTURE_FORMAT_F16`, `_F32`.
const FORMAT_F16: u32 = 0;
const FORMAT_F32: u32 = 4;
/// bifrost.h `BIFROST_TEXTURE_OPERATION_DUAL`.
const OPERATION_DUAL: u32 = 1;

/// :29-35 `bi_can_fuse_dual_tex`.
fn can_fuse(i: &Instr, fuse_zero_lod: bool) -> bool {
    (i.op == opc::TEXS_2D_F32 || i.op == opc::TEXS_2D_F16)
        && i.imm("texture_index") < 4
        && i.imm("sampler_index") < 4
        && (i.mod_value(modifier::LOD_MODE, None) != 0) == fuse_zero_lod
}

/// :37-48 `bi_format_for_texs_2d`.
fn format(op: u16) -> u32 {
    if op == opc::TEXS_2D_F32 {
        FORMAT_F32
    } else {
        FORMAT_F16
    }
}

/// bifrost.h:534-563, the descriptor as a word (`secondary_register` 0,
/// filled by RA's `bi_fixup_dual_tex_register`).
fn descriptor(i1: &Instr, i2: &Instr) -> u32 {
    i1.imm("sampler_index")
        | (OPERATION_DUAL << 2)
        | (i1.imm("texture_index") << 4)
        | (i2.imm("sampler_index") << 6)
        | (i2.imm("texture_index") << 8)
        | (format(i2.op) << 18)
        | (0xF << 21)
        | (format(i1.op) << 25)
        | (0xF << 28)
}

/// :50-87 `bi_fuse_dual`.
fn fuse(i1: &Instr, i2: &Instr) -> Instr {
    let mut t = Instr::new(opc::TEXC_DUAL);
    t.dest.push(i1.dest[0]);
    t.dest.push(i2.dest[0]);
    t.src.push(crate::bir::NULL);
    t.src.push(i1.src[0]);
    t.src.push(i1.src[1]);
    t.src.push(Index::imm(descriptor(i1, i2)));
    t.set_mod(modifier::LOD_MODE, None, i1.mod_value(modifier::LOD_MODE, None));
    let k = t.info().imm_slot("sr_count").unwrap();
    t.imms[k] = i1.count_write(0);
    let k = t.info().imm_slot("sr_count_2").unwrap();
    t.imms[k] = i2.count_write(0);
    let skip = i1.mod_value(modifier::SKIP, None) != 0 && i2.mod_value(modifier::SKIP, None) != 0;
    t.set_mod(modifier::SKIP, None, skip as u8);
    t
}

/// :89-107 `coord_equal`.
fn coord_equal(a: &Instr, b: &Instr) -> bool {
    a.src[0] == b.src[0] && a.src[1] == b.src[1]
}

/// :109-136.
pub fn fuse_dual_texture(c: &mut Ctx<'_>) {
    let fuse_zero_lod = c.s.stage != Stage::Fragment;
    for b in &mut c.s.blocks {
        let old = core::mem::take(&mut b.instrs);
        // The block as Mesa's list: an instruction, or a hole where a fused
        // one was removed; a fused TEXC_DUAL goes before the first's slot.
        let mut out: Vec<Vec<Instr>> = old.into_iter().map(|i| alloc::vec![i]).collect();
        // the set: (position of the waiting instruction)
        let mut set: Vec<usize> = Vec::new();
        for n in 0..out.len() {
            let Some(i) = out[n].last() else { continue };
            if !can_fuse(i, fuse_zero_lod) {
                continue;
            }
            match set.iter().position(|&p| coord_equal(out[p].last().unwrap(), i)) {
                Some(k) => {
                    let p = set.remove(k);
                    let i2 = out[n].pop().unwrap();
                    let i1 = out[p].pop().unwrap();
                    out[p].push(fuse(&i1, &i2));
                }
                None => set.push(n),
            }
        }
        b.instrs = out.into_iter().flatten().collect();
    }
}
