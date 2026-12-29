// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bi_opt_constant_fold.c
//    (bi_source_value, bi_fold_constant, bi_opt_constant_fold)
// Upstream-Copyright: Copyright (C) 2021 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Constant folding (`bi_opt_constant_fold`): an instruction of constant
//! sources Mesa folds (`SWZ.v2i16`, the `MKVEC`s, an `LSHIFT_OR.i32` with
//! no inversion, an `F32_TO_U32` at the default rounding) becomes a `MOV`
//! of the folded value.

use super::build::new;
use super::{apply_swizzle, md, Ctx};
use crate::{modifier, opc, Index, IndexType, Instr};

fn source_value(i: &Instr, s: usize) -> u32 {
    i.src.get(s).map_or(0, |x| apply_swizzle(x.value, x.swizzle))
}

/// `bi_fold_constant`: `None` where Mesa sets `unsupported`.
pub fn fold_constant(i: &Instr) -> Option<u32> {
    if i.src.iter().any(|s| s.ty != IndexType::Constant) {
        return None;
    }
    let (a, b, c, d) = (source_value(i, 0), source_value(i, 1), source_value(i, 2), source_value(i, 3));
    match i.op {
        opc::SWZ_V2I16 => Some(a),
        opc::MKVEC_V2I16 => Some((b << 16) | (a & 0xFFFF)),
        opc::MKVEC_V4I8 => Some((d << 24) | ((c & 0xFF) << 16) | ((b & 0xFF) << 8) | (a & 0xFF)),
        opc::MKVEC_V2I8 => Some((c << 16) | ((b & 0xFF) << 8) | (a & 0xFF)),
        opc::LSHIFT_OR_I32 => {
            if md(i, modifier::NOT_RESULT) != 0 || i.src[0].neg || i.src[1].neg {
                None
            } else {
                Some((a << (c & 0x1F)) | b)
            }
        }
        opc::F32_TO_U32 if md(i, modifier::ROUND) == 0 => {
            let f = f32::from_bits(a);
            Some(if f >= 0.0 { f as u32 } else { 0 })
        }
        _ => None,
    }
}

/// `bi_opt_constant_fold`.
pub fn opt_constant_fold(ctx: &mut Ctx) -> bool {
    let mut progress = false;
    for blk in ctx.shader.blocks.iter_mut() {
        for ins in blk.instrs.iter_mut() {
            if let Some(v) = fold_constant(ins) {
                *ins = new(opc::MOV_I32, &[ins.dest[0]], &[Index::imm(v)]);
                progress = true;
            }
        }
    }
    progress
}
