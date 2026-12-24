// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_opt_message_preload.c
//    (bi_is_regfmt_float, bi_can_interp_at_sample, bi_can_preload_ld_var,
//    bi_is_var_tex, bi_opt_message_preload)
// Upstream-Copyright: Copyright (C) 2021 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Message preloading on arch 7 (`bi_opt_message_preload`): up to two
//! `LD_VAR_IMM` (float, at the centre or at the sample) or `VAR_TEX`
//! messages of the first block are made by the hardware before the shader
//! starts, into r0-r3 and r4-r7; each becomes a `COLLECT` of moves from
//! those registers, the moves put at the start of the block (each
//! message's ahead of the earlier one's).

use alloc::vec::Vec;

use super::build::new;
use super::{md, opt, Ctx, MessagePreload};
use crate::{modifier, opc, Index, Instr};

fn can_interp_at_sample(i: &Instr) -> bool {
    if md(i, modifier::SAMPLE) == opt(modifier::SAMPLE, "sample") {
        return super::is_value_equiv(i.src[0], Index::reg(61));
    }
    md(i, modifier::SAMPLE) == opt(modifier::SAMPLE, "center")
}

fn can_preload_ld_var(i: &Instr) -> bool {
    let rf = md(i, modifier::REGISTER_FORMAT);
    i.op == opc::LD_VAR_IMM
        && can_interp_at_sample(i)
        && (rf == opt(modifier::REGISTER_FORMAT, "f32") || rf == opt(modifier::REGISTER_FORMAT, "f16"))
}

/// `bi_opt_message_preload`.
pub fn opt_message_preload(ctx: &mut Ctx) {
    let mut nr_preload = 0usize;
    let mut k = 0;
    while k < ctx.shader.blocks[0].instrs.len() {
        let i = ctx.shader.blocks[0].instrs[k].clone();
        if i.dest.len() != 1 {
            k += 1;
            continue;
        }
        let msg = if can_preload_ld_var(&i) {
            MessagePreload {
                enabled: true,
                varying_index: i.imm("index"),
                fp16: md(&i, modifier::REGISTER_FORMAT) == opt(modifier::REGISTER_FORMAT, "f16"),
                num_components: md(&i, modifier::VECSIZE) as u32 + 1,
                ..MessagePreload::default()
            }
        } else if i.op == opc::VAR_TEX_F32 || i.op == opc::VAR_TEX_F16 {
            MessagePreload {
                enabled: true,
                texture: true,
                varying_index: i.imm("varying_index"),
                texture_index: i.imm("texture_index"),
                fp16: i.op == opc::VAR_TEX_F16,
                skip: md(&i, modifier::SKIP) != 0,
                zero_lod: md(&i, modifier::LOD_MODE) != 0,
                ..MessagePreload::default()
            }
        } else {
            k += 1;
            continue;
        };
        ctx.messages[nr_preload] = msg;
        let nr = i.count_write(0);
        let mut srcs = Vec::new();
        let mut moves = Vec::new();
        for s in 0..nr {
            let t = ctx.temp();
            moves.push(new(opc::MOV_I32, &[t], &[Index::reg(nr_preload as u32 * 4 + s)]));
            srcs.push(t);
        }
        let collect = new(opc::COLLECT_I32, &[i.dest[0]], &srcs);
        let instrs = &mut ctx.shader.blocks[0].instrs;
        instrs[k] = collect;
        let nmoves = moves.len();
        instrs.splice(0..0, moves);
        k += nmoves + 1;
        nr_preload += 1;
        if nr_preload == 2 {
            break;
        }
    }
}
