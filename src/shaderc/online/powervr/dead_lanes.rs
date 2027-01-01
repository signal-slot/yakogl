// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Varying components the fragment shader never uses, left out of the vertex
//! output and of the interpolation (issue #1199).
//!
//! glmark2's refract reads `MapCoord.xyz / MapCoord.w` and then only x and y
//! of the quotient, so `MapCoord.z` reaches no output. Each vertex output
//! dword is 4 bytes a vertex in the parameter buffer, and the size sets the
//! instances per vertex task (`driver/src/pvr_vdm_ppp_gen.c`): 15 dwords
//! take 12, 14 take 16.
//!
//! The program link (`online::backend` `pvr_vs_for_fragment`) asks
//! [`live_lanes`] which components of each varying the fragment shader can
//! use, and keeps the answer in the program's vertex record as one list of
//! (varying location, component mask). That list is the layout of both
//! stages: [`narrow`] applies it to the vertex module, and, paired by name,
//! to the fragment module, and so does every variant compiled from either
//! record. Each stage then declares the varying with the components left, in
//! their order and without a gap, and `assemble::vertex_output_offsets`
//! packs it as it packs a narrower varying.
//!
//! The GL API's answers come from the sources' reflection, which this does
//! not touch.

use super::abi::UscAbiError;
use crate::shaderc::online::arena::{Arena, ArenaError};
use crate::shaderc::online::dead_branch::map_srcs;
use crate::shaderc::online::ir::{AluOp, IoDecl, IoKind, IoSlot, Module, Node, Op, Src, TexDim};
use crate::shaderc::SHC_STAGE_VERTEX;

/// Every component of a varying, whatever its width: the mask of a varying
/// that is left as it is.
pub const WHOLE: u8 = 0xf;

/// The live lanes found so far, a bit each: of every value and of every slot.
struct Live<'x, 'a> {
    m: &'x Module<'a>,
    values: &'x mut [u8],
    locals: &'x mut [u8],
    changed: bool,
}

impl Live<'_, '_> {
    /// The lanes `need` of an operand are read. A lane past the value's
    /// width is its last one (a scalar read through any swizzle).
    fn read(&mut self, s: Src, need: u8) {
        let Some(live) = self.values.get_mut(s.val.0 as usize) else { return };
        let last = self.m.comps_of(s.val) - 1;
        let mut bits = 0;
        for (k, &lane) in s.swizzle.iter().enumerate() {
            if need & (1 << k) != 0 {
                bits |= 1 << lane.min(last);
            }
        }
        if *live | bits != *live {
            *live |= bits;
            self.changed = true;
        }
    }

    /// What instruction `i` reads to make the lanes of it that are live.
    fn instr(&mut self, i: usize, op: &Op) {
        let live = self.values[i];
        match *op {
            Op::StoreOutput { src, .. } => self.read(src, WHOLE),
            Op::StoreLocal { local, index, src, write_mask } => {
                /* an array or a matrix is one slot here: a lane read of one
                 * element, at an index known or not, is kept in all of them
                 * (an index into a varying itself is a `Bcsel` over its
                 * elements, each of which is then read) */
                let slot = self.locals.get(local.0 as usize).copied().unwrap_or(WHOLE);
                if slot != 0 {
                    self.read(src, slot & write_mask);
                    index.into_iter().for_each(|x| self.read(x, WHOLE));
                }
            }
            _ if live == 0 => {}
            Op::LoadLocal { local, index, .. } => {
                if let Some(slot) = self.locals.get_mut(local.0 as usize) {
                    if *slot | live != *slot {
                        *slot |= live;
                        self.changed = true;
                    }
                }
                index.into_iter().for_each(|x| self.read(x, WHOLE));
            }
            Op::Alu(o, srcs) => {
                let need = match o {
                    AluOp::Fdot2 => 0b11,
                    AluOp::Fdot3 => 0b111,
                    AluOp::Fdot4 | AluOp::Bany | AluOp::Ball => WHOLE,
                    _ => live,
                };
                srcs[..o.arity()].iter().for_each(|s| self.read(*s, need));
            }
            Op::Tex { dim, shadow, proj, coord, .. } => {
                /* the coordinate's lanes as `Op::Tex` lays them out */
                let mut need = if dim == TexDim::D2 && !shadow { 0b11 } else { 0b111 };
                if proj || (shadow && dim != TexDim::D2) {
                    need |= 0b1000;
                }
                let (srcs, n) = op.tex_srcs();
                self.read(coord, need);
                srcs[1..n].iter().flatten().for_each(|s| self.read(*s, WHOLE));
            }
            /* any other operand (an index, a level): all of it */
            _ => op.for_each_src(|s| self.read(s, WHOLE)),
        }
    }
}

/// The components of each varying location that fragment module `m` can use:
/// those an output, a branch condition or an index may depend on, over every
/// path. An operation computes lane by lane except where its meaning says
/// otherwise; whatever is not known to leave a component alone reads it.
/// `m` is the module after `dead_branch::fold`.
pub fn live_lanes(a: &Arena<'_>, m: &Module<'_>) -> Result<[u8; 256], ArenaError> {
    let values = a.alloc_filled(m.instrs.len(), 0u8)?;
    let locals = a.alloc_filled(m.locals.len(), 0u8)?;
    let mut l = Live { m, values, locals, changed: false };
    for n in m.nodes {
        if let Node::If { cond, .. } = *n {
            l.read(cond, WHOLE);
        }
    }
    loop {
        l.changed = false;
        /* backwards: a value is made before it is read, so one round does
         * all but what goes through a slot in a loop */
        for (i, op) in m.instrs.iter().enumerate().rev() {
            l.instr(i, op);
        }
        if !l.changed {
            break;
        }
    }
    let mut out = [0u8; 256];
    for (op, v) in m.instrs.iter().zip(l.values.iter()) {
        if let Op::LoadInput { slot: IoSlot::Varying(loc), .. } = op {
            out[usize::from(*loc)] |= v;
        }
    }
    Ok(out)
}

/// The component mask the link gives vertex output `o`, whose fragment input
/// has the live components `live`: [`WHOLE`] when all of them are, and when
/// none is (the fragment record lists the varying, so it is kept as it is).
pub fn link_mask(o: &IoDecl<'_>, live: u8) -> u8 {
    let all = WHOLE >> (4 - o.components.clamp(1, 4));
    match live & all {
        0 => WHOLE,
        m if m == all => WHOLE,
        m => m,
    }
}

/// `m` with each varying location of `lanes` declared, stored and read with
/// the components of its mask only, moved together in their order; a mask of
/// [`WHOLE`] leaves the varying as it is. Refused when the fragment shader
/// can use a component a mask leaves out: the two stages would then not be
/// the pair the link laid out.
pub fn narrow<'a>(a: &Arena<'a>, m: Module<'a>, lanes: &[(u8, u8)]) -> Result<Module<'a>, UscAbiError> {
    let oom = |_| UscAbiError::OutOfMemory { left: a.left() };
    if lanes.iter().all(|&(_, mask)| mask == WHOLE) {
        return Ok(m);
    }
    let mask_of = |loc: u8| lanes.iter().find(|l| l.0 == loc).map_or(WHOLE, |l| l.1);
    let width = |mask: u8, comps: u8| (mask & (WHOLE >> (4 - comps.clamp(1, 4)))).count_ones().max(1) as u8;
    let decls = |list: &'a [IoDecl<'a>]| -> Result<&'a [IoDecl<'a>], UscAbiError> {
        let out = a.alloc_copy(list).map_err(oom)?;
        for d in out.iter_mut().filter(|d| d.kind == IoKind::Varying) {
            if mask_of(d.location) != WHOLE {
                d.components = width(mask_of(d.location), d.components);
            }
        }
        Ok(out)
    };
    let instrs = a.alloc_copy(m.instrs).map_err(oom)?;
    if m.stage == SHC_STAGE_VERTEX {
        for op in instrs.iter_mut() {
            let Op::StoreOutput { slot: IoSlot::Varying(loc), src } = op else { continue };
            let mask = mask_of(*loc);
            let mut kept = (0..4u8).filter(|k| mask & (1 << k) != 0);
            let mut last = src.swizzle[0];
            src.swizzle = core::array::from_fn(|_| {
                last = kept.next().map_or(last, |k| src.swizzle[usize::from(k)]);
                last
            });
        }
        return Ok(Module { instrs, outputs: decls(m.outputs)?, ..m });
    }

    let live = live_lanes(a, &m).map_err(oom)?;
    if let Some(&(location, _)) = lanes.iter().find(|&&(loc, mask)| live[usize::from(loc)] & !mask != 0) {
        return Err(UscAbiError::DeadLaneRead { location });
    }
    let comps = a.alloc_copy(m.comps).map_err(oom)?;
    let widths = a.alloc_copy(m.lanes).map_err(oom)?;
    for (i, op) in instrs.iter_mut().enumerate() {
        /* every reader follows its value's lanes to their new places; a
         * lane left out is read by nothing live and names any other */
        *op = map_srcs(*op, |s| match m.def(s.val) {
            Some(Op::LoadInput { slot: IoSlot::Varying(loc), .. }) if mask_of(*loc) != WHOLE => {
                let mask = mask_of(*loc);
                let place = |k: u8| {
                    if mask & (1 << k) != 0 {
                        (mask & ((1 << k) - 1)).count_ones() as u8
                    } else {
                        0
                    }
                };
                Src { val: s.val, swizzle: s.swizzle.map(|k| place(k & 3)) }
            }
            _ => s,
        });
        if let Op::LoadInput { slot: IoSlot::Varying(loc), comps: n } = op {
            if mask_of(*loc) != WHOLE {
                *n = width(mask_of(*loc), *n);
                for t in [&mut *comps, &mut *widths] {
                    /* 0: the front end recorded no width */
                    if let Some(w) = t.get_mut(i).filter(|w| **w != 0) {
                        *w = *n;
                    }
                }
            }
        }
    }
    Ok(Module { instrs, comps, lanes: widths, inputs: decls(m.inputs)?, ..m })
}
