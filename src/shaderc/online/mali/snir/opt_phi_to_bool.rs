// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2025 Valve Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_phi_to_bool.c
// Upstream-Copyright: Copyright 2025 Valve Corporation (nir_opt_phi_to_bool.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_phi_to_bool`: a phi whose sources are all booleans of one
//! kind (0/1, 0/-1 or 0/1.0) becomes a 1-bit phi. `bi_optimize_loop` runs
//! it on v9 and up (bifrost_nir.c:266).
//!
//! The analysis is ported (`get_bool_types` and the worklist from each
//! loop header phi's preheader source); the rewrite (`phi_to_bool`) is
//! not: a phi it would rewrite is refused by name, so the pass otherwise
//! reports what Mesa's does, no progress.

use super::super::MaliError;
use super::{BlockId, CfKind, InstrId, Kind, NirOp, PassError, Shader};

type R<T> = Result<T, PassError>;

/// `enum bool_type` (:37-46).
const SINGLE_BIT: u8 = 1 << 0;
const ALL_BITS: u8 = 1 << 1;
const FLOAT: u8 = 1 << 2;
const ALL_TYPES: u8 = 0b111;

/// `block_get_loop_preheader` (:54-63).
fn loop_preheader(sh: &Shader, b: BlockId) -> BlockId {
    let parent = sh.cf(sh.block(b).cf).parent;
    if parent.is_none() || !matches!(sh.cf(parent).kind, CfKind::Loop { .. }) || b != sh.cf_tree_first(parent) {
        return BlockId::NONE;
    }
    sh.cf_tree_last(sh.cf(parent).prev)
}

/// `get_bool_types_const` (:65-84).
fn const_types(sh: &Shader, i: InstrId) -> u8 {
    let bits = sh.def(sh.instr(i).def).bits as u32;
    let mut res = ALL_TYPES;
    for &v in sh.const_values(i) {
        let ival = if bits >= 64 {
            v as i64
        } else if bits == 1 {
            -((v & 1) as i64)
        } else {
            ((v << (64 - bits)) as i64) >> (64 - bits)
        };
        let is_one_f = match bits {
            16 => v & 0xffff == 0x3c00,
            32 => v & 0xffff_ffff == 0x3f80_0000,
            64 => v == 0x3ff0_0000_0000_0000,
            _ => false,
        };
        if ival == 0 {
            continue;
        } else if ival == 1 {
            res &= SINGLE_BIT;
        } else if ival == -1 {
            res &= ALL_BITS;
        } else if bits >= 16 && is_one_f {
            res &= FLOAT;
        } else {
            res = 0;
        }
    }
    res
}

/// `get_bool_types` (:121-137) with `get_bool_types_alu` (:97-119) and
/// `get_bool_types_phi`, reading the sources' types from `flags`.
fn bool_types(sh: &Shader, flags: &[u8], i: InstrId) -> u8 {
    let src = |k: u32| flags[sh.def_instr(sh.src_def(sh.instr_src(i, k))).ix()];
    match sh.instr(i).kind {
        Kind::Undef => ALL_TYPES,
        Kind::LoadConst { .. } => const_types(sh, i),
        Kind::Phi => sh.instr_srcs(i).fold(ALL_TYPES, |r, s| r & flags[sh.def_instr(sh.src_def(s)).ix()]),
        Kind::Alu { op, .. } => match op {
            NirOp::B2i8 | NirOp::B2i16 | NirOp::B2i32 | NirOp::B2i64 => SINGLE_BIT,
            NirOp::B2b32 => ALL_BITS,
            NirOp::B2f16 | NirOp::B2f32 | NirOp::B2f64 => FLOAT,
            NirOp::Ineg => {
                let t = src(0);
                (if t & SINGLE_BIT != 0 { ALL_BITS } else { 0 }) | (if t & ALL_BITS != 0 { SINGLE_BIT } else { 0 })
            }
            NirOp::Inot => src(0) & ALL_BITS,
            NirOp::Bcsel => src(1) & src(2),
            NirOp::Iand if src(0) & ALL_BITS != 0 => src(1),
            NirOp::Iand if src(1) & ALL_BITS != 0 => src(0),
            NirOp::Iand | NirOp::Imin | NirOp::Imax | NirOp::Umin | NirOp::Umax | NirOp::Ior | NirOp::Ixor => {
                src(0) & src(1)
            }
            NirOp::Fmax | NirOp::Fmin | NirOp::Fmul | NirOp::Fmulz => src(0) & src(1) & FLOAT,
            _ => 0,
        },
        _ => 0,
    }
}

/// `nir_opt_phi_to_bool` (:198-235): the types of every instruction, in
/// block order, a loop header phi from its preheader source; then the
/// header phis with a type are evaluated again with all their sources,
/// and what reads a changed one after them, until nothing changes. A phi
/// left with a type and wider than one bit is refused.
pub fn opt_phi_to_bool(sh: &mut Shader) -> R<bool> {
    let flags = sh.arena.alloc_filled(sh.num_instrs(), 0u8).map_err(|_| MaliError::OutOfScratch)?;
    let mut work: crate::shaderc::online::arena::AVec<InstrId> = crate::shaderc::online::arena::AVec::new();
    let mut b = sh.start_block();
    while !b.is_none() {
        let preheader = loop_preheader(sh, b);
        for i in sh.block_instrs(b) {
            if matches!(sh.instr(i).kind, Kind::Phi) && !preheader.is_none() {
                let s = sh.instr_srcs(i).find(|&s| sh.src(s).pred == preheader);
                flags[i.ix()] = s.map_or(0, |s| flags[sh.def_instr(sh.src_def(s)).ix()]);
                if flags[i.ix()] != 0 {
                    work.push(sh.arena, i).map_err(|_| MaliError::OutOfScratch)?;
                }
            } else {
                flags[i.ix()] = bool_types(sh, flags, i);
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    let mut at = 0;
    while at < work.len() {
        let i = work[at];
        at += 1;
        let t = bool_types(sh, flags, i);
        if flags[i.ix()] != t {
            flags[i.ix()] = t;
            for u in sh.foreach_use(sh.instr(i).def) {
                if let super::Parent::Instr(user) = sh.src_parent(u) {
                    work.push(sh.arena, user).map_err(|_| MaliError::OutOfScratch)?;
                }
            }
        }
    }
    work.release(sh.arena);
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if matches!(sh.instr(i).kind, Kind::Phi) && flags[i.ix()] != 0 && sh.def(sh.instr(i).def).bits != 1 {
                return Err(PassError::Refused {
                    pass: "nir_opt_phi_to_bool",
                    shape: "a phi of booleans wider than one bit (phi_to_bool)",
                });
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(sh.progress(false, super::metadata::CONTROL_FLOW))
}
