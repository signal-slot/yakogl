// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2026 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_compile.c
//    (bi_lower_branch, :4208-4245)
// Upstream-Copyright: Copyright (C) 2020-2026 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_lower_branch` below arch 9: in each block only the first branch
//! stays, and a branch to a terminal block (empty, and so are its
//! successors: [`super::is_terminal_block`]) loses its target, which the
//! packer encodes as the jump to 0 that ends the shader.

use super::{is_terminal_block, Ctx};

/// `bi_lower_branch` of every block (bifrost_compile.c:4540-4542).
pub fn lower_branches(ctx: &mut Ctx) {
    for b in 0..ctx.shader.blocks.len() {
        let mut branched = false;
        let mut k = 0;
        while k < ctx.shader.blocks[b].instrs.len() {
            let Some(t) = ctx.shader.blocks[b].instrs[k].branch_target else {
                k += 1;
                continue;
            };
            if branched {
                ctx.shader.blocks[b].instrs.remove(k);
                continue;
            }
            branched = true;
            if is_terminal_block(&ctx.shader, Some(t)) {
                ctx.shader.blocks[b].instrs[k].branch_target = None;
            }
            k += 1;
        }
    }
}
