// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Derived from Mesa 26.2.1 src/compiler/nir/nir_lower_io.c
// (`get_io_offset`), nir_builder.h (`nir_amul_imm`) and nir_deref.c
// (`nir_deref_instr_is_known_out_of_bounds`) (MIT; holders from those
// files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! The offset `nir_lower_io` gives an access through an array or matrix
//! element (S7c): the deref chain from the variable to the element as
//! arithmetic on the indices, in the type size the caller's pass counts
//! in (vec4 slots for IO, dwords for the packed uniforms).

use super::{Builder, DefId, Deref, DerefType, Kind, NirOp, PassError, Shader, Type};

type R<T> = Result<T, PassError>;

fn refuse<T>(pass: &'static str, shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass, shape })
}

/// The deref of `d`, when `d` is one.
fn deref_of(sh: &Shader, d: DefId) -> Option<Deref> {
    match sh.instr(sh.def_instr(d)).kind {
        Kind::Deref(dr) => Some(dr),
        _ => None,
    }
}

/// `glsl_get_length` of an array, matrix or vector type.
fn length(ty: Type) -> u32 {
    if ty.array != 0 {
        ty.array
    } else if ty.cols > 1 {
        ty.cols as u32
    } else {
        ty.vec as u32
    }
}

/// The most array derefs a chain holds: ES 2 has no array of arrays, so
/// two (a column of an array of matrices).
const N: usize = 2;

/// The array derefs of the chain that ends at `d`, from the variable
/// outwards (`nir_deref_path` without the variable's deref): (the
/// element's type, the index). Refused: a struct member (`from_ir`
/// refuses struct uniforms today) and a vector component (no reference
/// pair has one here).
fn array_path(sh: &Shader, pass: &'static str, d: DefId) -> R<([(Type, DefId); N], usize)> {
    let mut path = [(Type::vec(super::BaseType::Float, 0), DefId::NONE); N];
    let mut n = 0;
    let mut at = d;
    loop {
        let Some(dr) = deref_of(sh, at) else { return refuse(pass, "an access through a non-deref") };
        match dr.deref_type {
            DerefType::Var => break,
            DerefType::Array => {}
            _ => return refuse(pass, "a deref other than of a variable or an array element"),
        }
        if n == N {
            return refuse(pass, "a deref chain of more than two array elements");
        }
        let i = sh.def_instr(at);
        let parent = sh.src_def(sh.instr_src(i, 0));
        if deref_of(sh, parent).is_some_and(|p| p.ty.array == 0 && p.ty.cols == 1) {
            return refuse(pass, "a deref of a vector component");
        }
        path[n] = (dr.ty, sh.src_def(sh.instr_src(i, 1)));
        n += 1;
        at = parent;
    }
    path[..n].reverse();
    Ok((path, n))
}

/// The constant value of `d` when it is a `load_const` (`nir_src_is_const`,
/// `nir_src_as_uint`).
pub fn as_const(sh: &Shader, d: DefId) -> Option<u64> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => Some(sh.const_values(i)[0]),
        _ => None,
    }
}

/// `nir_deref_instr_is_known_out_of_bounds` (nir_deref.c:143-154): an
/// array deref in the chain of `d` whose index is a constant at or past
/// its parent's length.
pub fn known_out_of_bounds(sh: &Shader, d: DefId) -> bool {
    let mut at = d;
    while let Some(dr) = deref_of(sh, at) {
        if dr.deref_type != DerefType::Array {
            return false;
        }
        let i = sh.def_instr(at);
        let parent = sh.src_def(sh.instr_src(i, 0));
        let Some(p) = deref_of(sh, parent) else { return false };
        if as_const(sh, sh.src_def(sh.instr_src(i, 1))).is_some_and(|c| c >= length(p.ty) as u64) {
            return true;
        }
        at = parent;
    }
    false
}

/// `nir_amul_imm` (nir_builder.h:1129-1180) on panfrost: no `has_amul`,
/// no `lower_bitops`, so 0 is a constant 0, 1 the value itself, a power of
/// two an `ishl` and anything else an `imul`, each after its constant.
fn amul_imm(b: &mut Builder, x: DefId, y: u32) -> R<DefId> {
    let bits = b.sh.def(x).bits;
    Ok(match y {
        0 => b.imm(bits, 0)?,
        1 => x,
        _ if y.is_power_of_two() => {
            let s = b.imm(32, y.trailing_zeros() as u64)?;
            b.alu(NirOp::Ishl, &[x.into(), s.into()])?
        }
        _ => {
            let c = b.imm(bits, y as u64)?;
            b.alu(NirOp::Imul, &[x.into(), c.into()])?
        }
    })
}

/// `get_io_offset` (nir_lower_io.c:245-306) of a stage that has no arrayed
/// or compact IO: a constant 0, then for each array element of the chain
/// of `deref` (from the variable outwards) `nir_iadd` of the offset and the
/// index times the element's size (`type_size`). Built at `b`'s cursor.
pub fn io_offset(b: &mut Builder, pass: &'static str, deref: DefId, type_size: fn(Type) -> u32) -> R<DefId> {
    let (path, n) = array_path(b.sh, pass, deref)?;
    /* "Just emit code and let constant-folding go to town" */
    let mut offset = b.imm(32, 0)?;
    for &(ty, index) in &path[..n] {
        let mul = amul_imm(b, index, type_size(ty))?;
        offset = b.alu(NirOp::Iadd, &[offset.into(), mul.into()])?;
    }
    Ok(offset)
}
