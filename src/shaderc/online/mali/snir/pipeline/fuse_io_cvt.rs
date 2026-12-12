// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2022, 2026 Amazon.com, Inc. or its affiliates.
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_fuse_io_cvt.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2022, 2026 Amazon.com, Inc. or its affiliates
//    (pan_nir_fuse_io_cvt.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `pan_nir_fuse_io_cvt`.

use super::super::metadata;
use super::super::nir_builder;
use super::super::{AluType, Builder, Cursor, DefId, Kind, NirIntrinsic, NirOp, Parent, Shader};
use super::guards::{alu_op, each};
use super::{refuse, R};

/// `uses_are_all_cvt` (pan_nir_fuse_io_cvt.c:30-39) with
/// `nir_src_float_cvt_bits` (:7-28): whether every use of `d` converts it
/// to `bits` (`f2f16` or `f2fmp` to 16, `f2f32` to 32), and whether one
/// of them is an `f2fmp`.
fn uses_are_all_cvt(sh: &Shader, d: DefId, bits: u8) -> (bool, bool) {
    let mut is_mp = false;
    for s in sh.foreach_use_including_if(d) {
        let b = match sh.src_parent(s) {
            Parent::Instr(u) => match alu_op(sh, u) {
                Some(NirOp::F2f16) => 16,
                Some(NirOp::F2fmp) => {
                    is_mp = true;
                    16
                }
                Some(NirOp::F2f32) => 32,
                _ => 0,
            },
            _ => 0,
        };
        if b != bits {
            return (false, is_mp);
        }
    }
    (true, is_mp)
}

/// `pan_nir_fuse_io_cvt` (pan_nir_fuse_io_cvt.c:81-175): a float texture
/// look-up whose every use converts it to the other size takes that size
/// (`fuse_tex_instr`, :125-145; after an `f2fmp` use an `f2f32` is put
/// back, `reinsert_mp_cvt`, :44-53). Refused before any change: a
/// mediump `load_var_pan` or `load_var_buf_pan` whose every use converts
/// it (`fuse_io_instr`, :81-123, not ported; `load_var_flat_pan` is not
/// in the table).
pub(super) fn fuse_io_cvt(sh: &mut Shader) -> R<bool> {
    const PASS: &str = "pan_nir_fuse_io_cvt";
    each(sh, &mut |i| {
        if let Kind::Intrinsic { op: NirIntrinsic::LoadVarPan | NirIntrinsic::LoadVarBufPan, .. } = sh.instr(i).kind {
            let d = sh.instr(i).def;
            let other = if sh.def(d).bits == 32 { 16 } else { 32 };
            if sh.io_semantics(i).is_some_and(|io| io.medium_precision) && uses_are_all_cvt(sh, d, other).0 {
                return refuse(PASS, "a mediump varying load whose every use converts it");
            }
        }
        Ok(())
    })?;
    nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Tex(n) = sh.instr(i).kind else { return Ok(false) };
        if sh.tex(n).dest_type.base() != AluType::FLOAT {
            return Ok(false);
        }
        let d = sh.instr(i).def;
        let other = if sh.def(d).bits == 32 { 16 } else { 32 };
        let (all, is_mp) = uses_are_all_cvt(sh, d, other);
        if !all {
            return Ok(false);
        }
        sh.def_mut(d).bits = other;
        sh.tex_mut(n).dest_type = AluType(AluType::FLOAT.0 | other);
        if is_mp {
            let up = Builder::at(sh, Cursor::AfterInstr(i)).alu(NirOp::F2f32, &[d.into()])?;
            sh.def_rewrite_uses_after(d, up);
        }
        Ok(true)
    })
}
