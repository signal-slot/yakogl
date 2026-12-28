// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_explicit_io.c
// Upstream: Mesa 26.2.1 src/compiler/glsl_types.c (glsl_get_natural_size_align_bytes)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (_nir_mul_imm)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_lower_explicit_io.c)
// Upstream-Copyright: Copyright (C) 2009 Intel Corporation (glsl_types.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_vars_to_explicit_types` and `nir_lower_explicit_io` for the
//! function-temp variables, as Panfrost calls them after
//! `nir_lower_indirect_derefs_to_if_else_trees` left a local array of
//! more than 8 elements read or written at a run-time index
//! (bifrost_nir.c:975-1006): each such variable gets a byte offset in the
//! thread's scratch memory (`glsl_get_natural_size_align_bytes`), and its
//! loads and stores become `load_scratch` and `store_scratch` at a 32-bit
//! byte offset (`nir_address_format_32bit_offset`, a 32-bit pointer
//! size).
//!
//! What the variables of an ES 2 shader can be here: an array of scalars
//! or vectors of float, float16, int or uint, and an array of structures
//! of such members whose fields are all known (a structure the
//! translation makes in declaration order, [`super::StructEntry`]): each
//! field at its natural alignment, the structure as aligned as its most
//! aligned field and its size a multiple of that
//! (`glsl_get_explicit_type_for_size_align`). A structure of a print (its
//! layout not known), a matrix, a boolean (its 32-bit storage and the
//! `b2b1`/`b2b32` around it) and a cast or `ptr_as_array` deref are
//! refused by name.

use super::super::MaliError;
use super::deref;
use super::{metadata, mode, BaseType, Builder, Cursor, DefId, DerefType, InstrId, Kind, NirIntrinsic, NirOp};
use super::{Ix, NirIndex, PassError, Shader, StructId, Type, VarId};

type R<T> = Result<T, PassError>;

const EXPLICIT_TYPES: &str = "nir_lower_vars_to_explicit_types";
const EXPLICIT_IO: &str = "nir_lower_explicit_io";

/// A deref of a scratch variable other than the variable, an array
/// element or a structure field: a cast, a `ptr_as_array`.
const NOT_VAR_OR_ELEMENT: PassError = PassError::Refused {
    pass: EXPLICIT_IO,
    shape: "a scratch deref other than a variable, an array element or a structure field",
};

/// The scalar or vector element of a type this pass lays out: its
/// component bytes and count (`glsl_get_natural_size_align_bytes`,
/// glsl_types.c:3745-3800, for the numeric base types).
fn element_bytes(pass: &'static str, t: Type) -> R<(u32, u32)> {
    let bytes = match t.base {
        BaseType::Float | BaseType::Int | BaseType::Uint => 4,
        BaseType::Float16 | BaseType::Int16 | BaseType::Uint16 => 2,
        BaseType::Bool => return Err(PassError::Refused { pass, shape: "a boolean local in scratch memory" }),
        BaseType::Struct(_) => unreachable!("a structure is laid out by struct_layout"),
        BaseType::Sampler(_) => return Err(PassError::Refused { pass, shape: "a sampler local in scratch memory" }),
    };
    if t.cols != 1 {
        return Err(PassError::Refused { pass, shape: "a matrix local in scratch memory" });
    }
    Ok((bytes, t.vec as u32))
}

/// `glsl_get_explicit_type_for_size_align(t, glsl_get_natural_size_align_bytes)`
/// (glsl_types.c:2711-2788): the size and alignment of `t`, and the
/// array stride (0 for a scalar, a vector or a structure).
fn natural_size_align(sh: &Shader, pass: &'static str, t: Type) -> R<(u32, u32, u32)> {
    if t.unsized_array {
        return Err(PassError::Refused { pass, shape: "an unsized array local" });
    }
    let (elem_size, elem_align) = match t.base {
        BaseType::Struct(s) => struct_layout(sh, pass, s, None)?,
        _ => {
            let (bytes, comps) = element_bytes(pass, t)?;
            (bytes * comps, bytes)
        }
    };
    if t.array == 0 {
        return Ok((elem_size, elem_align, 0));
    }
    let stride = elem_size.next_multiple_of(elem_align);
    Ok((stride * (t.array - 1) + elem_size, elem_align, stride))
}

/// The structure branch of `glsl_get_explicit_type_for_size_align`
/// (glsl_types.c:2745-2774), not packed: each field at the next offset
/// its alignment allows, the structure aligned as its most aligned field
/// and its size rounded up to that. With `field`, the offset of that
/// field (`glsl_get_struct_field_offset`) and its alignment instead.
/// Refused: a structure whose fields are not all known.
fn struct_layout(sh: &Shader, pass: &'static str, s: StructId, field: Option<u32>) -> R<(u32, u32)> {
    if !sh.struct_is_whole(s) {
        return Err(PassError::Refused {
            pass,
            shape: "a structure local in scratch memory (its layout is not known)",
        });
    }
    let (mut size, mut alignment) = (0u32, 1u32);
    let mut k = 0;
    while let Some((_, ft)) = sh.struct_field(s, k) {
        let (field_size, field_align, _) = natural_size_align(sh, pass, ft)?;
        let offset = size.next_multiple_of(field_align);
        if field == Some(k) {
            return Ok((offset, field_align));
        }
        size = offset + field_size;
        alignment = alignment.max(field_align);
        k += 1;
    }
    if field.is_some() {
        return Err(PassError::Refused { pass, shape: "a deref of a structure field the structure does not have" });
    }
    Ok((size.next_multiple_of(alignment), alignment))
}

/// `glsl_get_struct_field_offset` of field `index` of the structure the
/// deref `parent` gives.
fn field_offset(sh: &Shader, parent: InstrId, index: u32) -> R<u32> {
    let BaseType::Struct(s) = deref::deref(sh, parent).ty.base else {
        return Err(PassError::Refused {
            pass: EXPLICIT_IO,
            shape: "a structure deref of a value that is no structure",
        });
    };
    Ok(struct_layout(sh, EXPLICIT_IO, s, Some(index))?.0)
}

/// `nir_lower_vars_to_explicit_types(shader, nir_var_function_temp,
/// glsl_get_natural_size_align_bytes)` (nir_lower_explicit_io.c:2146-2205):
/// `lower_vars_to_explicit` (:1982-2080) on the impl's locals, each at the
/// next offset its alignment allows from `scratch_size`, which grows past
/// it. The deref types' explicit strides (`nir_lower_vars_to_explicit_types_impl`)
/// are not kept: [`lower_explicit_io`] takes the stride from the
/// variable's type as this function lays it out. Progress whenever there
/// is a local.
pub fn lower_vars_to_explicit_types(sh: &mut Shader) -> R<bool> {
    let mut offset = sh.scratch_size;
    let mut progress = false;
    for v in 0..sh.num_vars() {
        let var = VarId(v);
        if sh.var(var).mode != mode::FUNCTION_TEMP {
            continue;
        }
        let (size, alignment, _) = natural_size_align(sh, EXPLICIT_TYPES, sh.var(var).ty)?;
        let at = offset.next_multiple_of(alignment);
        sh.var_mut(var).driver_location = at;
        offset = at + size;
        progress = true;
    }
    sh.scratch_size = offset;
    Ok(progress)
}

/// `_nir_mul_imm(b, x, y, amul)` (nir_builder.h:1129-1150) as
/// `nir_amul_imm` gives it on Panfrost (no `has_amul`, no `lower_bitops`):
/// 0, `x`, a shift for a power of two, else an `imul`.
fn amul_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let y = if bits >= 64 { y } else { y & ((1u64 << bits) - 1) };
    if y == 0 {
        return b.imm(bits, 0);
    }
    if y == 1 {
        return Ok(x);
    }
    if y.is_power_of_two() {
        let s = b.imm(32, y.trailing_zeros() as u64)?;
        return b.alu(NirOp::Ishl, &[x.into(), s.into()]);
    }
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Imul, &[x.into(), c.into()])
}

/// `nir_deref_instr_array_stride` of an array deref: the stride of its
/// parent's array type, laid out as [`lower_vars_to_explicit_types`]
/// lays out the variable.
fn array_stride(sh: &Shader, d: InstrId) -> R<u32> {
    let parent = deref::parent(sh, d);
    let (_, _, stride) = natural_size_align(sh, EXPLICIT_IO, deref::deref(sh, parent).ty)?;
    if stride == 0 {
        return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "an array deref of a local that is no array" });
    }
    Ok(stride)
}

/// `nir_get_explicit_deref_align(deref, true, ...)` (:1579-1673) for a
/// variable, an array element or a structure field: 256 and the offset
/// modulo 256 for the variable; an element at a constant index and a
/// field keep the parent's multiple, an element at a run-time index the
/// power of two of the stride.
fn explicit_deref_align(sh: &Shader, d: InstrId) -> R<(u32, u32)> {
    let dr = deref::deref(sh, d);
    match dr.deref_type {
        DerefType::Var => Ok((256, sh.var(dr.var).driver_location % 256)),
        DerefType::Array => {
            let (parent_mul, parent_offset) = explicit_deref_align(sh, deref::parent(sh, d))?;
            let stride = array_stride(sh, d)?;
            match deref::const_index(sh, d) {
                Some(i) => {
                    let offset = (i as u32).wrapping_mul(stride);
                    Ok((parent_mul, parent_offset.wrapping_add(offset) % parent_mul))
                }
                None => {
                    let mul = parent_mul.min(1 << stride.trailing_zeros());
                    Ok((mul, parent_offset % mul))
                }
            }
        }
        DerefType::Struct(f) => {
            let parent = deref::parent(sh, d);
            let (parent_mul, parent_offset) = explicit_deref_align(sh, parent)?;
            let offset = field_offset(sh, parent, f)?;
            Ok((parent_mul, parent_offset.wrapping_add(offset) % parent_mul))
        }
        _ => Err(NOT_VAR_OR_ELEMENT),
    }
}

/// `lower_explicit_io_deref` (:1675-1712): an unused deref is removed;
/// otherwise its address after it (`build_addr_for_var` for the
/// variable, :147-231: its offset; `explicit_io_offset_from_deref` for an
/// element or a field, :1186-1276, added to the parent's address), which
/// takes its uses.
fn lower_deref(sh: &mut Shader, d: InstrId) -> R<()> {
    let def = sh.instr(d).def;
    if sh.def_is_unused(def) {
        sh.instr_remove(d);
        return Ok(());
    }
    let dr = deref::deref(sh, d);
    let mut b = Builder::at(sh, Cursor::AfterInstr(d));
    let addr = match dr.deref_type {
        DerefType::Var => {
            let at = b.sh.var(dr.var).driver_location;
            b.imm(32, at as u64)?
        }
        DerefType::Array => {
            let stride = array_stride(b.sh, d)?;
            let base = b.sh.instr(deref::parent(b.sh, d)).def;
            let index = deref::index(b.sh, d);
            /* nir_i2iN(b, index, 32): the index itself at 32 bits */
            if b.sh.def(index).bits != 32 {
                return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "a scratch index other than 32-bit" });
            }
            let offset = amul_imm(&mut b, index, stride as u64)?;
            /* nir_build_addr_iadd, 32bit_offset (:2392-2405) */
            b.alu(NirOp::Iadd, &[base.into(), offset.into()])?
        }
        DerefType::Struct(f) => {
            let parent = deref::parent(b.sh, d);
            let offset = field_offset(b.sh, parent, f)?;
            let base = b.sh.instr(parent).def;
            /* the field's offset as an immediate, then nir_build_addr_iadd
             * (an offset of 0 included: explicit_io_offset_from_deref
             * returns its immediate) */
            let offset = b.imm(32, offset as u64)?;
            b.alu(NirOp::Iadd, &[base.into(), offset.into()])?
        }
        _ => return Err(NOT_VAR_OR_ELEMENT),
    };
    sh.instr_remove(d);
    sh.def_rewrite_uses(def, addr);
    Ok(())
}

/// `nir_lower_explicit_io_instr` (:1439-1576) of a `load_deref` or
/// `store_deref` of a scratch variable: the deref's def is the address
/// (`build_addr` without `max_offset_shift`: the base itself), with the
/// deref's alignment, a `load_scratch` (the access copied) or a
/// `store_scratch` (the write mask) after the access, which is removed.
/// No scalarizing: a vector's explicit stride is 0.
fn lower_access(sh: &mut Shader, intrin: InstrId, op: NirIntrinsic) -> R<()> {
    let addr = sh.src_def(sh.instr_src(intrin, 0));
    let d = deref::deref_of(sh, EXPLICIT_IO, addr)?;
    let (align_mul, align_offset) = explicit_deref_align(sh, d)?;
    let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
    if op == NirIntrinsic::LoadDeref {
        let def = b.sh.instr(intrin).def;
        let (comps, bits) = (b.sh.def(def).comps, b.sh.def(def).bits);
        if bits == 1 {
            return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "a boolean load from scratch memory" });
        }
        let access = b.sh.index(intrin, NirIndex::Access).unwrap_or(0);
        let value = b.intrinsic(
            NirIntrinsic::LoadScratch,
            comps,
            bits,
            &[addr],
            &[
                Ix::Set(NirIndex::Access, access),
                Ix::Set(NirIndex::AlignMul, align_mul as i32),
                Ix::Set(NirIndex::AlignOffset, align_offset as i32),
            ],
        )?;
        b.sh.def_rewrite_uses(def, value);
    } else {
        let value = b.sh.src_def(b.sh.instr_src(intrin, 1));
        if b.sh.def(value).bits == 1 {
            return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "a boolean store to scratch memory" });
        }
        let write_mask = b.sh.index(intrin, NirIndex::WriteMask).unwrap_or(0);
        let comps = b.sh.def(value).comps;
        b.intrinsic(
            NirIntrinsic::StoreScratch,
            comps,
            0,
            &[value, addr],
            &[
                Ix::Set(NirIndex::AlignMul, align_mul as i32),
                Ix::Set(NirIndex::AlignOffset, align_offset as i32),
                Ix::Set(NirIndex::WriteMask, write_mask),
            ],
        )?;
    }
    sh.instr_remove(intrin);
    Ok(())
}

/// `nir_lower_explicit_io(shader, nir_var_function_temp,
/// nir_address_format_32bit_offset)` (:1929-1941, the impl :1790-1927):
/// the blocks and their instructions in reverse, so an access is lowered
/// while its deref chain is whole, and each deref after the accesses
/// that read it.
pub fn lower_explicit_io(sh: &mut Shader) -> R<bool> {
    /* nir_foreach_block_reverse: from the last block */
    let mut block = sh.start_block();
    while !sh.block_cf_tree_next(block).is_none() {
        block = sh.block_cf_tree_next(block);
    }
    let mut progress = false;
    while !block.is_none() {
        let mut i = sh.block_last_instr(block);
        while !i.is_none() {
            let prev = sh.instr_prev(i);
            match sh.instr(i).kind {
                Kind::Deref(dr) if dr.modes & mode::FUNCTION_TEMP != 0 => {
                    if dr.modes != mode::FUNCTION_TEMP {
                        return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "a deref of several modes" });
                    }
                    lower_deref(sh, i)?;
                    progress = true;
                }
                Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } => {
                    let d = deref::deref_of(sh, EXPLICIT_IO, sh.src_def(sh.instr_src(i, 0)))?;
                    if deref::deref(sh, d).modes & mode::FUNCTION_TEMP != 0 {
                        lower_access(sh, i, op)?;
                        progress = true;
                    }
                }
                Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => {
                    return Err(PassError::Refused { pass: EXPLICIT_IO, shape: "a copy_deref" });
                }
                _ => {}
            }
            i = prev;
        }
        block = super::opt_loop::block_cf_tree_prev(sh, block);
    }
    Ok(sh.progress(progress, metadata::NONE))
}
