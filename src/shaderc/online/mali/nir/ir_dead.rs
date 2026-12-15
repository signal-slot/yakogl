// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The IR values no output reads ([`vs_ir_dead`]).

use super::*;

/// The IR values no output of the vertex shader reads, `dead[v]` set for
/// each ([`Nir::ir_dead`]): a liveness of `steps` taken backwards, as
/// `nir_opt_dce` sees the program once the locals are SSA values. A
/// value is live when a `StoreOutput`, an `if` condition or a live value
/// reads it; a `StoreLocal` is live when a later `LoadLocal` of a live value
/// reads one of the lanes it writes before another store writes them (an
/// indexed store is always live and kills nothing); the two sides of a
/// flattened `if` are taken apart and their liveness joined. With a loop
/// among the steps nothing is marked dead.
pub(super) fn vs_ir_dead(
    m: &Module<'_>,
    steps: &[Step],
    scratch: &Arena<'_>,
    dead: &mut [bool],
) -> Result<(), MaliError> {
    const DEPTH: usize = 16;
    if m.instrs.len() > dead.len()
        || m.locals.len() > MAX_LOCALS
        || steps.iter().any(|s| {
            matches!(
                s,
                Step::LoopBegin(..)
                    | Step::Head(_)
                    | Step::LoopEnd(_)
                    | Step::JLoop(..)
                    | Step::JIf(..)
                    | Step::JElse(_)
                    | Step::Brk
                    | Step::Cont
            )
        })
    {
        return Ok(());
    }
    let live = scratch.alloc_filled(m.instrs.len(), false).map_err(|_| MaliError::OutOfScratch)?;
    /* the lanes of each local a later live load reads */
    let mut loc = [0u8; MAX_LOCALS];
    /* per open `if`, innermost last: the lanes after it, and those at the
     * start of its else side */
    let mut ifs = [([0u8; MAX_LOCALS], [0u8; MAX_LOCALS]); DEPTH];
    let mut depth = 0usize;
    for step in steps.iter().rev() {
        match *step {
            Step::EndIf => {
                if depth == DEPTH {
                    return Ok(());
                }
                ifs[depth] = (loc, [0; MAX_LOCALS]);
                depth += 1;
            }
            Step::Else => {
                let Some(top) = depth.checked_sub(1) else { return Ok(()) };
                ifs[top].1 = loc;
                loc = ifs[top].0;
            }
            Step::If(cond) => {
                let Some(top) = depth.checked_sub(1) else { return Ok(()) };
                depth = top;
                for (l, e) in loc.iter_mut().zip(ifs[top].1.iter()) {
                    *l |= *e;
                }
                if let Some(x) = live.get_mut(cond.val.0 as usize) {
                    *x = true;
                }
            }
            Step::Instr(id) => {
                let i = id.0 as usize;
                let Some(op) = m.instrs.get(i) else { return Ok(()) };
                let keep = match *op {
                    IrOp::StoreOutput { .. } | IrOp::Discard => true,
                    IrOp::StoreLocal { local, index, write_mask, .. } => {
                        let l = local.0 as usize;
                        let keep = index.is_some() || loc[l] & write_mask != 0;
                        if index.is_none() {
                            loc[l] &= !write_mask;
                        }
                        keep
                    }
                    IrOp::LoadLocal { local, .. } => {
                        if live[i] {
                            loc[local.0 as usize] = 0xF;
                        }
                        live[i]
                    }
                    _ => live[i],
                };
                if keep {
                    live[i] = true;
                    op.for_each_src(|s| {
                        if let Some(x) = live.get_mut(s.val.0 as usize) {
                            *x = true;
                        }
                    });
                }
            }
            Step::Refuse(_)
            | Step::LoopBegin(..)
            | Step::Head(_)
            | Step::LoopEnd(_)
            | Step::JLoop(..)
            | Step::JIf(..)
            | Step::JElse(_)
            | Step::Brk
            | Step::Cont => {}
        }
    }
    if depth != 0 {
        return Ok(());
    }
    for (d, l) in dead.iter_mut().zip(live.iter()) {
        *d = !*l;
    }
    Ok(())
}
