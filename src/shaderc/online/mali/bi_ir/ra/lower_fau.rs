// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020-2025 Collabora Ltd.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost/bi_schedule.c
//    (bi_fma_atomic :636-655, bi_reads_zero :657-661, bi_check_fau_src
//    :2057-2107, bi_lower_fau :2109-2144)
// Upstream-Copyright: Copyright (C) 2020-2025 Collabora Ltd.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `bi_lower_fau` (bi_schedule.c:2109-2144): an instruction reads at most
//! two constant words or one FAU pair, not both; a source that does not fit
//! is copied to a new value by a `MOV.i32` before the instruction (the move
//! reads the source with its modifiers, and the instruction reads the copy
//! with the same modifiers, as `bi_replace_src` keeps them).

use super::{is_staging_src, replace_src, Ctx};
use crate::{opc, Index, IndexType, Instr};

/// :636-655 `bi_fma_atomic`.
fn fma_atomic(op: u16) -> bool {
    matches!(
        op,
        opc::ATOM_C_I32
            | opc::ATOM_C_I64
            | opc::ATOM_C1_I32
            | opc::ATOM_C1_I64
            | opc::ATOM_C1_RETURN_I32
            | opc::ATOM_C1_RETURN_I64
            | opc::ATOM_C_RETURN_I32
            | opc::ATOM_C_RETURN_I64
            | opc::ATOM_POST_I32
            | opc::ATOM_POST_I64
            | opc::ATOM_PRE_I64
    )
}

/// :657-661 `bi_reads_zero`.
fn reads_zero(i: &Instr) -> bool {
    !(fma_atomic(i.op) || i.op == opc::IMULD)
}

/// :2057-2107 `bi_check_fau_src`.
fn check_fau_src(i: &Instr, s: usize, constants: &mut [u32; 2], cwords: &mut usize, fau: &mut Index) -> bool {
    let src = i.src[s];
    if s == 0 && (i.op == opc::CLPER_OLD_I32 || i.op == opc::CLPER_I32) {
        return false;
    }
    if is_staging_src(i, s) {
        return src.ty != IndexType::Constant && src.ty != IndexType::Fau;
    }
    if src.ty == IndexType::Constant {
        if src.value == 0 && i.info().fma && reads_zero(i) {
            return true;
        }
        if !fau.is_null() {
            return false;
        }
        if constants[..*cwords].contains(&src.value) {
            return true;
        }
        if *cwords >= 2 {
            return false;
        }
        constants[*cwords] = src.value;
        *cwords += 1;
    } else if src.ty == IndexType::Fau {
        if *cwords != 0 {
            return false;
        }
        if !fau.is_null() && src.value != fau.value {
            return false;
        }
        if i.branch_target.is_some() {
            return false;
        }
        *fau = src;
    }
    true
}

/// :2109-2144.
pub fn lower_fau(c: &mut Ctx<'_>) {
    for b in 0..c.s.blocks.len() {
        let old = core::mem::take(&mut c.s.blocks[b].instrs);
        let mut out = alloc::vec::Vec::with_capacity(old.len());
        for mut ins in old {
            let mut constants = [0u32; 2];
            let mut cwords = 0;
            let mut fau = Index::NULL;
            if ins.op == opc::ATEST {
                fau = ins.src[2];
            }
            if ins.op == opc::TEXC_DUAL {
                constants[0] = ins.src[3].value;
                cwords = 1;
            }
            if ins.op != opc::PHI {
                for s in 0..ins.src.len() {
                    if check_fau_src(&ins, s, &mut constants, &mut cwords, &mut fau) {
                        continue;
                    }
                    let copy = c.temp();
                    out.push(super::mov(copy, ins.src[s]));
                    replace_src(&mut ins, s, copy);
                }
            }
            out.push(ins);
        }
        c.s.blocks[b].instrs = out;
    }
}
