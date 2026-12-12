// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012, 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/panfrost/compiler/pan_nir_lower_bool_to_bitsize.c (passes and guards)
// Upstream-Copyright: Copyright (C) 2012, 2018 Intel Corporation (pan_nir_lower_bool_to_bitsize.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `pan_nir_lower_bool_to_bitsize`.

use super::super::metadata;
use super::super::nir_builder;
use super::super::{AluSrc, Builder, Cursor, InstrId, Kind, NirOp, Shader};
use super::{refuse, R};

/// `resize_bool_alu_source` (pan_nir_lower_bool_to_bitsize.c:42-64):
/// source `k` of `alu`, a boolean of another size than `bits`, becomes an
/// `i2iN` of it (of its swizzled `mov` when the swizzle is not the
/// identity, `nir_ssa_for_alu_src`), read with the identity swizzle.
fn resize_bool_alu_source(sh: &mut Shader, alu: InstrId, k: u32, bits: u8) -> R<()> {
    let s = sh.instr_src(alu, k);
    let d = sh.src_def(s);
    if sh.def(d).bits == bits {
        return Ok(());
    }
    let op = match bits {
        32 => NirOp::I2i32,
        16 => NirOp::I2i16,
        8 => NirOp::I2i8,
        _ => return refuse("pan_nir_lower_bool_to_bitsize", "a boolean of another size than 8, 16 or 32 bits"),
    };
    let comps = sh.ssa_alu_instr_src_components(alu, k) as u8;
    let swizzle = sh.src(s).swizzle;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    let v = nir_builder::mov_alu(&mut b, AluSrc { def: d, swizzle }, comps)?;
    let new = b.alu(op, &[v.into()])?;
    sh.src_rewrite(s, new);
    let mut identity = [0u8; 16];
    for (j, c) in identity.iter_mut().enumerate() {
        *c = j as u8;
    }
    sh.src_mut(s).swizzle = identity;
    Ok(())
}

/// `lower_phi_instr` (pan_nir_lower_bool_to_bitsize.c:233-267): a 1-bit
/// phi takes the size of its first source that is not 1 bit (one already
/// visited); every source of another size becomes an `i2iN` of it at the
/// end of its predecessor (`nir_before_src`). With no such source Mesa
/// reaches `UNREACHABLE` (`get_bool_convert_opcode`); the port refuses.
fn lower_bool_phi(sh: &mut Shader, phi: InstrId) -> R<bool> {
    const PASS: &str = "pan_nir_lower_bool_to_bitsize";
    let def = sh.instr(phi).def;
    if sh.def(def).bits != 1 {
        return Ok(false);
    }
    let dst_bits = sh.instr_srcs(phi).map(|s| sh.def(sh.src_def(s)).bits).find(|&b| b != 1).unwrap_or(0);
    let op = match dst_bits {
        32 => NirOp::I2i32,
        16 => NirOp::I2i16,
        8 => NirOp::I2i8,
        _ => return refuse(PASS, "a phi of no source of 8, 16 or 32 bits"),
    };
    let mut s = sh.instr_srcs(phi).next();
    while let Some(src) = s {
        s = sh.instr_srcs_after(src);
        let d = sh.src_def(src);
        if sh.def(d).bits != dst_bits {
            let at = sh.before_src(src);
            let mut b = Builder::at(sh, at);
            let new = b.alu(op, &[d.into()])?;
            sh.src_rewrite(src, new);
        }
    }
    sh.def_mut(def).bits = dst_bits;
    Ok(true)
}

/// `pan_nir_lower_bool_to_bitsize` (pan_nir_lower_bool_to_bitsize.c:
/// 112-318): every 1-bit def becomes 32-bit, a compare its `_pan` twin
/// (whose result is the canonical boolean of its sources' size), `bcsel`
/// `bcsel_pan`, `b2b1` a `mov`, `b2b32` an `i2i32`, a 1-bit constant 0 or
/// ~0. A boolean source of another size than the canonical one (or than
/// a `bcsel`'s value) is converted first (`resize_bool_alu_source`). A
/// 1-bit phi takes its first source of another size, the others are
/// converted (`lower_phi_instr`).
pub(super) fn lower_bool_to_bitsize(sh: &mut Shader) -> R<bool> {
    nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match sh.instr(i).kind {
        Kind::Alu { op, fp_math_ctrl, .. } => {
            let def = sh.instr(i).def;
            let n = op.info().num_inputs as u32;
            let src_bits = |sh: &Shader, k: u32| sh.def(sh.src_def(sh.instr_src(i, k))).bits;
            /* make_sources_canonical (:66-86): the first non-constant
             * source's size */
            let canonical = |sh: &mut Shader, start: u32| -> R<()> {
                let is_const = |sh: &Shader, k| {
                    matches!(sh.instr(sh.def_instr(sh.src_def(sh.instr_src(i, k)))).kind, Kind::LoadConst { .. })
                };
                let bits =
                    (start..n).find(|&k| !is_const(sh, k)).map(|k| src_bits(sh, k)).unwrap_or(src_bits(sh, start));
                for k in start..n {
                    resize_bool_alu_source(sh, i, k, bits)?;
                }
                Ok(())
            };
            match op {
                NirOp::Mov
                | NirOp::Vec2
                | NirOp::Vec3
                | NirOp::Vec4
                | NirOp::Inot
                | NirOp::Iand
                | NirOp::Ior
                | NirOp::Ixor => {
                    if sh.def(def).bits > 1 {
                        return Ok(false);
                    }
                    canonical(sh, 0)?;
                }
                NirOp::Ieq | NirOp::Ine => canonical(sh, 0)?,
                NirOp::Bcsel => {
                    if sh.def(def).bits == 1 {
                        canonical(sh, 0)?;
                    } else {
                        let bits = sh.def(def).bits;
                        resize_bool_alu_source(sh, i, 0, bits)?;
                    }
                }
                _ => {}
            }
            let mut bits = src_bits(sh, 0);
            let new_op = match op {
                NirOp::Mov
                | NirOp::Vec2
                | NirOp::Vec3
                | NirOp::Vec4
                | NirOp::Inot
                | NirOp::Iand
                | NirOp::Ior
                | NirOp::Ixor => op,
                NirOp::B2b1 => NirOp::Mov,
                NirOp::B2b32 => NirOp::I2i32,
                NirOp::Bcsel => {
                    bits = src_bits(sh, 1);
                    NirOp::BcselPan
                }
                NirOp::Flt => NirOp::FltPan,
                NirOp::Fge => NirOp::FgePan,
                NirOp::Feq => NirOp::FeqPan,
                NirOp::Fneu => NirOp::FneuPan,
                NirOp::Ilt => NirOp::IltPan,
                NirOp::Ige => NirOp::IgePan,
                NirOp::Ieq => NirOp::IeqPan,
                NirOp::Ine => NirOp::InePan,
                NirOp::Ult => NirOp::UltPan,
                NirOp::Uge => NirOp::UgePan,
                _ => return Ok(false),
            };
            if let Kind::Alu { ref mut op, ref mut fp_math_ctrl, .. } = sh.instr_mut(i).kind {
                *op = new_op;
                *fp_math_ctrl &= new_op.info().valid_fp_math_ctrl;
            }
            let _ = fp_math_ctrl;
            if sh.def(def).bits == 1 {
                sh.def_mut(def).bits = bits;
            }
            Ok(true)
        }
        Kind::LoadConst { .. } => {
            let def = sh.instr(i).def;
            if sh.def(def).bits > 1 {
                return Ok(false);
            }
            for v in sh.const_values_mut(i).iter_mut() {
                *v = if *v != 0 { 0xffff_ffff } else { 0 };
            }
            sh.def_mut(def).bits = 32;
            Ok(true)
        }
        Kind::Phi => lower_bool_phi(sh, i),
        Kind::Undef | Kind::Intrinsic { .. } => {
            let def = sh.instr(i).def;
            if !def.is_none() && sh.def(def).bits == 1 {
                sh.def_mut(def).bits = 32;
                return Ok(true);
            }
            Ok(false)
        }
        _ => Ok(false),
    })
}
