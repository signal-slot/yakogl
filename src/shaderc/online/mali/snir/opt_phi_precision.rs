// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2021 Google, Inc.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_opt_phi_precision.c (MIT;
// holder from that file's header). The upstream part stays under its
// licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! `nir_opt_phi_precision`: a 32-bit phi whose uses all narrow it (to 16
//! bits) narrows its sources instead, and one whose sources are all
//! widened from 16 bits (or constants that fit) takes them unwidened and
//! is widened after.
//!
//! The GLSL linker runs it in `gl_nir_opts` (gl_nir_linker.c:106). Mesa
//! skips the pass when the shader info says no 8- or 16-bit value is used
//! (:451-465); the pass acts only on a 16-bit conversion, which such an
//! info would not have left out, so the check is not made here.

use super::fold_helpers::{float_to_half, half_to_float};
use super::{metadata, AluSrc, AluType, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};

const PASS: &str = "nir_opt_phi_precision";

type R<T> = Result<T, PassError>;

/// `concrete_conversion` (:95-114).
fn concrete_conversion(op: NirOp) -> NirOp {
    match op.info().name {
        "i2imp" => NirOp::from_name("i2i16"),
        "i2fmp" => NirOp::from_name("i2f16"),
        "u2fmp" => NirOp::from_name("u2f16"),
        "f2fmp" => NirOp::from_name("f2f16"),
        "f2imp" => NirOp::from_name("f2i16"),
        "f2ump" => NirOp::from_name("f2u16"),
        _ => Some(op),
    }
    .unwrap_or(op)
}

/// `narrowing_conversion_op` (:116-160): `None` is `INVALID_OP`.
fn narrowing_conversion_op(sh: &Shader, i: InstrId, current: Option<NirOp>) -> Option<NirOp> {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return None };
    if !matches!(
        op.info().name,
        "i2imp"
            | "i2i16"
            | "i2fmp"
            | "i2f16"
            | "u2fmp"
            | "u2f16"
            | "f2fmp"
            | "f2f16"
            | "f2imp"
            | "f2i16"
            | "f2ump"
            | "f2u16"
            | "f2f16_rtne"
            | "f2f16_rtz"
    ) {
        return None;
    }
    match current {
        Some(c) if c != op => (concrete_conversion(c) == concrete_conversion(op)).then(|| concrete_conversion(op)),
        _ => Some(op),
    }
}

/// `widening_conversion_op` (:162-190): the op and its source's size.
fn widening_conversion_op(sh: &Shader, i: InstrId) -> Option<(NirOp, u8)> {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return None };
    if !matches!(op.info().name, "i2i32" | "i2f32" | "u2f32" | "f2f32" | "f2i32" | "f2u32") {
        return None;
    }
    let bits = sh.def(sh.src_def(sh.instr_src(i, 0))).bits;
    if sh.def(sh.instr(i).def).bits <= bits {
        return None;
    }
    Some((op, bits))
}

/// `nir_after_instr_and_phis`.
fn after_instr_and_phis(sh: &Shader, i: InstrId) -> Cursor {
    if !matches!(sh.instr(i).kind, Kind::Phi) {
        return Cursor::AfterInstr(i);
    }
    let b = sh.instr(i).block;
    match sh.block_instrs(b).find(|&k| !matches!(sh.instr(k).kind, Kind::Phi)) {
        Some(k) => Cursor::BeforeInstr(k),
        None => Cursor::AfterBlock(b),
    }
}

/// An op the core can build, or a refusal naming it.
fn buildable(op: NirOp) -> R<NirOp> {
    if !op.is_reachable() {
        return Err(PassError::Refused { pass: PASS, shape: "a conversion outside REACHABLE" });
    }
    Ok(op)
}

/// The sources of a phi: (def, pred), at most 16.
fn phi_srcs(sh: &Shader, phi: InstrId) -> R<([(DefId, super::BlockId); 16], usize)> {
    let mut a = [(DefId::NONE, super::BlockId::NONE); 16];
    let mut n = 0;
    for s in sh.instr_srcs(phi) {
        if n == a.len() {
            return Err(PassError::Refused { pass: PASS, shape: "a phi of more than 16 sources" });
        }
        a[n] = (sh.src_def(s), sh.src(s).pred);
        n += 1;
    }
    Ok((a, n))
}

/// `try_move_narrowing_dst` (:197-267).
fn try_move_narrowing_dst(sh: &mut Shader, phi: InstrId) -> R<bool> {
    let pdef = sh.instr(phi).def;
    if sh.def(pdef).bits != 32 {
        return Ok(false);
    }
    let mut op = None;
    for u in sh.foreach_use_including_if(pdef) {
        let super::Parent::Instr(user) = sh.src_parent(u) else { return Ok(false) };
        op = narrowing_conversion_op(sh, user, op);
        if op.is_none() {
            return Ok(false);
        }
    }
    let Some(op) = op else { return Ok(false) };
    let op = buildable(op)?;
    let new_phi = sh.phi_create(sh.def(pdef).comps, AluType(op.info().output_type).size())?;
    let (srcs, n) = phi_srcs(sh, phi)?;
    for &(old, pred) in &srcs[..n] {
        let at = after_instr_and_phis(sh, sh.def_instr(old));
        let new = Builder::at(sh, at).alu(op, &[old.into()])?;
        sh.phi_add_src(new_phi, pred, new)?;
    }
    let mut u = sh.first_use(pdef);
    while !u.is_none() {
        if let super::Parent::Instr(alu) = sh.src_parent(u) {
            if let Kind::Alu { ref mut op, ref mut fp_math_ctrl, .. } = sh.instr_mut(alu).kind {
                *op = NirOp::Mov;
                *fp_math_ctrl &= NirOp::Mov.info().valid_fp_math_ctrl;
            }
        }
        u = sh.next_use(u);
    }
    let nd = sh.instr(new_phi).def;
    sh.def_rewrite_uses(pdef, nd);
    sh.instr_insert(Cursor::AfterInstr(phi), new_phi)?;
    Ok(true)
}

/// `can_convert_load_const` (:269-310) for the 16-bit types.
fn can_convert_load_const(sh: &Shader, lc: InstrId, op: NirOp) -> bool {
    let info = op.info();
    let (dest, src) = (AluType(info.output_type).base(), AluType(info.input_types[0]).base());
    if dest != src {
        return false;
    }
    sh.const_values(lc).iter().all(|&v| {
        let v = v as u32;
        if dest == AluType::INT {
            v as i32 == v as i32 as i16 as i32
        } else if dest == AluType::UINT {
            v == v as u16 as u32
        } else {
            let f = f32::from_bits(v);
            f == half_to_float(float_to_half(f))
        }
    })
}

/// `find_widening_op` (:312-372): the op and the narrow size.
fn find_widening_op(sh: &Shader, phi: InstrId) -> Option<(NirOp, u8)> {
    let mut op: Option<NirOp> = None;
    let mut bits = 0u8;
    let mut has_load_const = false;
    for s in sh.instr_srcs(phi) {
        let i = sh.def_instr(sh.src_def(s));
        if matches!(sh.instr(i).kind, Kind::LoadConst { .. }) {
            has_load_const = true;
            continue;
        }
        let (src_op, src_bits) = widening_conversion_op(sh, i)?;
        if op.is_some_and(|o| o != src_op) || (bits != 0 && bits != src_bits) {
            return None;
        }
        op = Some(src_op);
        bits = src_bits;
    }
    let op = op?;
    if !has_load_const {
        return Some((op, bits));
    }
    if bits != 16 {
        return None;
    }
    for s in sh.instr_srcs(phi) {
        let i = sh.def_instr(sh.src_def(s));
        if matches!(sh.instr(i).kind, Kind::LoadConst { .. }) && !can_convert_load_const(sh, i, op) {
            return None;
        }
    }
    Some((op, bits))
}

/// `try_move_widening_src` (:374-439).
fn try_move_widening_src(sh: &mut Shader, phi: InstrId) -> R<bool> {
    let pdef = sh.instr(phi).def;
    if sh.def(pdef).bits != 32 {
        return Ok(false);
    }
    let Some((op, bits)) = find_widening_op(sh, phi) else { return Ok(false) };
    let op = buildable(op)?;
    let new_phi = sh.phi_create(sh.def(pdef).comps, bits)?;
    let (srcs, n) = phi_srcs(sh, phi)?;
    for &(old, pred) in &srcs[..n] {
        let i = sh.def_instr(old);
        let at = Cursor::AfterInstr(i);
        let new = if matches!(sh.instr(i).kind, Kind::LoadConst { .. }) {
            let narrow = if AluType(op.info().output_type).base() == AluType::FLOAT {
                NirOp::F2f16
            } else {
                buildable(NirOp::from_name("i2i16").unwrap_or(NirOp::Mov))?
            };
            Builder::at(sh, at).alu(narrow, &[old.into()])?
        } else {
            let s = sh.instr_src(i, 0);
            let src = AluSrc { def: sh.src_def(s), swizzle: sh.src(s).swizzle };
            let comps = sh.def(old).comps;
            let mut b = Builder::at(sh, at);
            super::nir_builder::mov_alu(&mut b, src, comps)?
        };
        sh.phi_add_src(new_phi, pred, new)?;
    }
    sh.instr_insert(Cursor::AfterInstr(phi), new_phi)?;
    let at = after_instr_and_phis(sh, new_phi);
    let nd = sh.instr(new_phi).def;
    let def = Builder::at(sh, at).alu(op, &[nd.into()])?;
    sh.def_rewrite_uses(pdef, def);
    Ok(true)
}

/// `nir_opt_phi_precision` (:441-465): every phi in order.
pub fn opt_phi_precision(sh: &mut Shader) -> R<bool> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() && matches!(sh.instr(i).kind, Kind::Phi) {
            let next = sh.instr_next(i);
            let p = try_move_narrowing_dst(sh, i)?;
            progress |= p || try_move_widening_src(sh, i)?;
            i = next;
        }
        b = next_block;
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}
