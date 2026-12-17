// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2009, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (the deref builders)
// Upstream: Mesa 26.2.1 src/compiler/glsl_types.h
// Upstream-Copyright: Copyright (C) 2009, 2014, 2016, 2018 Intel Corporation
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h, nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! What the variable passes ask of a deref chain (nir_deref.c): its path
//! from the variable, whether it has an indirect index or an index known
//! out of bounds, how two chains compare (`nir_compare_derefs`), and the
//! builders of derefs, loads, stores and copies (nir_builder.h).
//!
//! The chains of an ES 2 shader start at a variable (no casts, no
//! `ptr_as_array`); their steps are array elements, matrix columns,
//! vector components and structure members (of a print that `parse.rs`
//! read; the translation splits structures), at most seven, as many as
//! Mesa's `nir_deref_path` keeps without allocating (`_short_path`,
//! nir_deref.h:35). A chain of another shape is refused by name.

use super::super::MaliError;
use super::nir_builder::ty_bits;
use super::{Builder, Cursor, DefId, DerefType, InstrId, Ix, Kind, NirIndex, NirIntrinsic, PassError, Shader, Type};

type R<T> = Result<T, PassError>;

/// The longest chain this port follows: the variable and seven steps.
pub const MAX_PATH: usize = 8;

/// `nir_deref_path`: the chain from the variable's deref to the deref
/// itself, `p[0]` the variable's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Path {
    pub n: usize,
    pub p: [InstrId; MAX_PATH],
}

impl Path {
    pub fn get(&self, k: usize) -> Option<InstrId> {
        if k < self.n {
            Some(self.p[k])
        } else {
            None
        }
    }

    pub fn tail(&self) -> InstrId {
        self.p[self.n - 1]
    }
}

/// `nir_deref_compare_result` (nir.h).
pub mod cmp {
    pub const DO_NOT_ALIAS: u32 = 0;
    pub const EQUAL: u32 = 1 << 0;
    pub const MAY_ALIAS: u32 = 1 << 1;
    pub const A_CONTAINS_B: u32 = 1 << 2;
    pub const B_CONTAINS_A: u32 = 1 << 3;
}

/// The deref instruction `d` is the def of, or a refusal for `pass`.
pub fn deref_of(sh: &Shader, pass: &'static str, d: DefId) -> R<InstrId> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::Deref(_) => Ok(i),
        _ => Err(PassError::Refused { pass, shape: "an access through a value that is not a deref" }),
    }
}

/// The deref of `i` (an instruction known to be a deref).
pub fn deref(sh: &Shader, i: InstrId) -> super::Deref {
    match sh.instr(i).kind {
        Kind::Deref(d) => d,
        _ => unreachable!("not a deref"),
    }
}

/// `nir_deref_instr_parent`: `NONE` for a variable's deref.
pub fn parent(sh: &Shader, i: InstrId) -> InstrId {
    if deref(sh, i).deref_type == DerefType::Var {
        return InstrId::NONE;
    }
    sh.def_instr(sh.src_def(sh.instr_src(i, 0)))
}

/// The index of an array deref (`arr.index.ssa`).
pub fn index(sh: &Shader, i: InstrId) -> DefId {
    sh.src_def(sh.instr_src(i, 1))
}

/// `nir_src_is_const` and `nir_src_as_uint` of an array deref's index.
pub fn const_index(sh: &Shader, i: InstrId) -> Option<u64> {
    let d = index(sh, i);
    let li = sh.def_instr(d);
    match sh.instr(li).kind {
        Kind::LoadConst { .. } => {
            let bits = sh.def(d).bits as u32;
            let v = sh.const_values(li)[0];
            Some(if bits >= 64 { v } else { v & ((1u64 << bits) - 1) })
        }
        _ => None,
    }
}

/// `nir_deref_path_init`. A cast, a `ptr_as_array` or a chain longer than
/// [`MAX_PATH`] is refused for `pass`.
pub fn path(sh: &Shader, pass: &'static str, i: InstrId) -> R<Path> {
    let mut rev = [InstrId::NONE; MAX_PATH];
    let mut n = 0;
    let mut d = i;
    loop {
        if n == MAX_PATH {
            return Err(PassError::Refused { pass, shape: "a deref chain of more than seven steps" });
        }
        rev[n] = d;
        n += 1;
        match deref(sh, d).deref_type {
            DerefType::Var => break,
            DerefType::Array | DerefType::ArrayWildcard | DerefType::Struct(_) => d = parent(sh, d),
            DerefType::Cast | DerefType::PtrAsArray => {
                return Err(PassError::Refused { pass, shape: "a cast or ptr_as_array deref" })
            }
        }
    }
    let mut p = Path { n, p: [InstrId::NONE; MAX_PATH] };
    for k in 0..n {
        p.p[k] = rev[n - 1 - k];
    }
    Ok(p)
}

// ---- glsl_types.h on the types an ES 2 deref has ----

/// `glsl_type_is_vector_or_scalar`: not a structure (its `cols` is 0),
/// not an array.
pub fn is_vector_or_scalar(t: Type) -> bool {
    t.array == 0 && !t.unsized_array && t.cols == 1
}

/// `glsl_type_is_vector`.
pub fn is_vector(t: Type) -> bool {
    is_vector_or_scalar(t) && t.vec > 1
}

/// `glsl_type_is_array_or_matrix`.
pub fn is_array_or_matrix(t: Type) -> bool {
    t.array != 0 || t.unsized_array || t.cols > 1
}

/// `glsl_get_length` (glsl_types.c:3548-3555): an array's elements (0 of
/// an unsized one), a matrix's columns, a vector's components. Every
/// caller asks it of an array deref's parent, never of a structure (the
/// fields here are not all of its fields, [`super::StructEntry`]).
pub fn length(t: Type) -> u32 {
    debug_assert!(!t.is_struct(), "glsl_get_length of a structure");
    if t.array != 0 || t.unsized_array {
        t.array
    } else if t.cols > 1 {
        t.cols as u32
    } else {
        t.vec as u32
    }
}

/// `glsl_get_vector_elements`: a vector's or scalar's components, a
/// matrix's rows, 0 for an array or a structure.
pub fn vector_elements(t: Type) -> u32 {
    if t.array != 0 || t.unsized_array {
        0
    } else {
        t.vec as u32
    }
}

// ---- nir_deref.c ----

/// `nir_deref_instr_has_indirect` (nir_deref.c:125-140).
pub fn has_indirect(sh: &Shader, mut i: InstrId) -> bool {
    loop {
        let dr = deref(sh, i);
        match dr.deref_type {
            DerefType::Var => return false,
            DerefType::Cast => return true,
            DerefType::Array | DerefType::PtrAsArray if const_index(sh, i).is_none() => return true,
            _ => {}
        }
        i = parent(sh, i);
    }
}

/// `nir_deref_instr_is_known_out_of_bounds` (nir_deref.c:142-154).
pub fn is_known_out_of_bounds(sh: &Shader, mut i: InstrId) -> bool {
    while !i.is_none() {
        let dr = deref(sh, i);
        if dr.deref_type == DerefType::Array {
            if let Some(k) = const_index(sh, i) {
                if k >= length(deref(sh, parent(sh, i)).ty) as u64 {
                    return true;
                }
            }
        }
        i = parent(sh, i);
    }
    false
}

/// `nir_deref_mode_may_be`.
pub fn mode_may_be(sh: &Shader, i: InstrId, modes: u32) -> bool {
    deref(sh, i).modes & modes != 0
}

/// `nir_deref_mode_must_be`.
pub fn mode_must_be(sh: &Shader, i: InstrId, modes: u32) -> bool {
    deref(sh, i).modes & !modes == 0
}

/// `compare_deref_paths` (nir_deref.c:512-631) from step `i`, no
/// `stop_fn`.
fn compare_deref_paths(sh: &Shader, a: &Path, b: &Path, mut i: usize) -> u32 {
    let mut result = cmp::MAY_ALIAS | cmp::A_CONTAINS_B | cmp::B_CONTAINS_A;
    while i < a.n {
        if a.get(i) != b.get(i) {
            break;
        }
        i += 1;
    }
    /* casts and ptr_as_array are refused by `path` */
    while i < a.n && i < b.n {
        let (ai, bi) = (a.p[i], b.p[i]);
        let (at, bt) = (deref(sh, ai).deref_type, deref(sh, bi).deref_type);
        if let DerefType::Struct(x) = at {
            /* different members do not even alias (:602-607); the index
             * is the shader's own (StructEntry), equal for one field */
            if bt != DerefType::Struct(x) {
                return cmp::DO_NOT_ALIAS;
            }
        } else if at == DerefType::ArrayWildcard {
            if bt != DerefType::ArrayWildcard {
                result &= !cmp::B_CONTAINS_A;
            }
        } else if bt == DerefType::ArrayWildcard {
            result &= !cmp::A_CONTAINS_B;
        } else {
            match (const_index(sh, ai), const_index(sh, bi)) {
                (Some(x), Some(y)) => {
                    /* both direct with different offsets: no alias */
                    if x != y {
                        return cmp::DO_NOT_ALIAS;
                    }
                }
                _ if index(sh, ai) == index(sh, bi) => {}
                _ => result &= !(cmp::A_CONTAINS_B | cmp::B_CONTAINS_A),
            }
        }
        i += 1;
    }
    if i < a.n {
        result &= !cmp::A_CONTAINS_B;
    }
    if i < b.n {
        result &= !cmp::B_CONTAINS_A;
    }
    if result & cmp::A_CONTAINS_B != 0 && result & cmp::B_CONTAINS_A != 0 {
        result |= cmp::EQUAL;
    }
    result
}

/// `nir_compare_deref_paths` (nir_deref.c:642-735) on chains that start at
/// a variable of an ES 2 mode (`modes_may_alias` without SSBOs; different
/// variables of the same mode never alias).
pub fn compare_paths(sh: &Shader, a: &Path, b: &Path) -> u32 {
    let (a0, b0) = (deref(sh, a.p[0]), deref(sh, b.p[0]));
    if a0.modes & b0.modes == 0 {
        return cmp::DO_NOT_ALIAS;
    }
    if a0.var != b0.var {
        return cmp::DO_NOT_ALIAS;
    }
    compare_deref_paths(sh, a, b, 1)
}

/// `nir_compare_derefs` (nir_deref.c:737-760).
pub fn compare(sh: &Shader, pass: &'static str, a: InstrId, b: InstrId) -> R<u32> {
    if a == b {
        return Ok(cmp::EQUAL | cmp::MAY_ALIAS | cmp::A_CONTAINS_B | cmp::B_CONTAINS_A);
    }
    Ok(compare_paths(sh, &path(sh, pass, a)?, &path(sh, pass, b)?))
}

// ---- nir_builder.h ----

/// `nir_build_deref_array` (nir_builder.h:1744-1768).
pub fn build_array(b: &mut Builder, parent: InstrId, index: DefId) -> Result<InstrId, MaliError> {
    let pd = b.sh.instr(parent).def;
    let i = b.sh.deref_array_create(pd, index)?;
    b.insert(i)?;
    Ok(i)
}

/// `nir_build_deref_array_imm` (nir_builder.h:1770-1778).
pub fn build_array_imm(b: &mut Builder, parent: InstrId, index: u64) -> Result<InstrId, MaliError> {
    let bits = b.sh.def(b.sh.instr(parent).def).bits;
    let k = b.imm(bits, index)?;
    build_array(b, parent, k)
}

/// `nir_build_deref_array_wildcard` (nir_builder.h:1806-1825).
pub fn build_array_wildcard(b: &mut Builder, parent: InstrId) -> Result<InstrId, MaliError> {
    let pd = b.sh.instr(parent).def;
    let i = b.sh.deref_array_wildcard_create(pd)?;
    b.insert(i)?;
    Ok(i)
}

/// `nir_build_deref_follower` (nir_builder.h:1906-1956): `leader`'s step
/// taken from `parent`; `leader` itself when it already has that parent.
/// The index keeps its bit size (`nir_i2iN` of a 32-bit index to a 32-bit
/// deref is the index).
pub fn build_follower(b: &mut Builder, parent: InstrId, leader: InstrId) -> Result<InstrId, MaliError> {
    let pd = b.sh.instr(parent).def;
    if b.sh.src_def(b.sh.instr_src(leader, 0)) == pd {
        return Ok(leader);
    }
    match deref(b.sh, leader).deref_type {
        DerefType::Array => {
            let index = index(b.sh, leader);
            if b.sh.def(index).bits != b.sh.def(pd).bits {
                return Err({ std::eprintln!("CFTRACE Arithmetic {}:{}", file!(), line!()); MaliError::Arithmetic });
            }
            build_array(b, parent, index)
        }
        DerefType::ArrayWildcard => build_array_wildcard(b, parent),
        DerefType::Struct(index) => build_struct(b, parent, index),
        _ => Err(MaliError::Defect(super::super::Defect::IrIndex)),
    }
}

/// `nir_build_deref_struct` (nir_builder.h:1827-1847).
pub fn build_struct(b: &mut Builder, parent: InstrId, index: u32) -> Result<InstrId, MaliError> {
    let pd = b.sh.instr(parent).def;
    let i = b.sh.deref_struct_create(pd, index)?;
    b.insert(i)?;
    Ok(i)
}

/// `nir_load_deref` (nir_builder.h:1975-1990), access none.
pub fn build_load(b: &mut Builder, d: InstrId) -> Result<DefId, MaliError> {
    let ty = deref(b.sh, d).ty;
    let dd = b.sh.instr(d).def;
    b.intrinsic(NirIntrinsic::LoadDeref, vector_elements(ty) as u8, ty_bits(ty), &[dd], &[Ix::Set(NirIndex::Access, 0)])
}

/// `nir_store_deref` (nir_builder.h:1991-2006), access none: the mask cut
/// to the value's components.
pub fn build_store(b: &mut Builder, d: InstrId, value: DefId, writemask: u32) -> Result<(), MaliError> {
    let comps = b.sh.def(value).comps;
    let mask = writemask & ((1u32 << comps) - 1);
    let dd = b.sh.instr(d).def;
    b.intrinsic(
        NirIntrinsic::StoreDeref,
        comps,
        0,
        &[dd, value],
        &[Ix::Set(NirIndex::WriteMask, mask as i32), Ix::Set(NirIndex::Access, 0)],
    )?;
    Ok(())
}

/// `nir_copy_deref` (nir_builder.h:2039-2055), access 0 both ways.
pub fn build_copy(b: &mut Builder, dst: InstrId, src: InstrId) -> Result<InstrId, MaliError> {
    let (dd, sd) = (b.sh.instr(dst).def, b.sh.instr(src).def);
    b.intrinsic(
        NirIntrinsic::CopyDeref,
        0,
        0,
        &[dd, sd],
        &[Ix::Set(NirIndex::DstAccess, 0), Ix::Set(NirIndex::SrcAccess, 0)],
    )?;
    let Cursor::AfterInstr(i) = b.cursor else { return Err(MaliError::Defect(super::super::Defect::IrIndex)) };
    Ok(i)
}

/// `nir_deref_instr_remove_if_unused` (nir_deref.c): the deref and its
/// parents, up to the first one in use.
pub fn remove_if_unused(sh: &mut Shader, mut d: InstrId) -> bool {
    let mut progress = false;
    while !d.is_none() {
        if !sh.def_is_unused(sh.instr(d).def) {
            break;
        }
        let p = parent(sh, d);
        sh.instr_remove(d);
        progress = true;
        d = p;
    }
    progress
}

// ---- nir_opt_deref (nir_deref.c:1476-1575) ----

/// `nir_opt_deref` (nir_deref.c:1565-1575) on `main`, as
/// `bi_optimize_loop` calls it (bifrost_nir.c:211). Of its steps only
/// `opt_restrict_deref_modes` (:1093-1115) can act on an ES 2 shader: the
/// others start from a cast (`opt_alu_of_cast`, `opt_propagate_undef_cast`,
/// `opt_deref_cast`, the vector bitcasts and undef pointers of the loads
/// and stores), a `ptr_as_array` or a `deref_mode_is`, which this IR does
/// not make; a cast or a `ptr_as_array` is refused by name. No mode here
/// is a heap mode.
pub fn opt_deref(sh: &mut Shader) -> R<bool> {
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            match sh.instr(i).kind {
                Kind::Alu { .. } => {
                    /* opt_alu_of_cast (:941-959) */
                    for s in sh.instr_srcs(i) {
                        let src = sh.def_instr(sh.src_def(s));
                        if let Kind::Deref(d) = sh.instr(src).kind {
                            if d.deref_type == DerefType::Cast {
                                return Err(PassError::Refused { pass: "nir_opt_deref", shape: "a cast deref" });
                            }
                        }
                    }
                }
                Kind::Deref(dr) => {
                    if matches!(dr.deref_type, DerefType::Cast | DerefType::PtrAsArray) {
                        return Err(PassError::Refused {
                            pass: "nir_opt_deref",
                            shape: "a cast or ptr_as_array deref",
                        });
                    }
                    /* opt_restrict_deref_modes (:1093-1115) */
                    if dr.deref_type != DerefType::Var {
                        let p = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
                        if let Kind::Deref(pd) = sh.instr(p).kind {
                            if pd.modes != dr.modes {
                                if let Kind::Deref(d) = &mut sh.instr_mut(i).kind {
                                    d.modes &= pd.modes;
                                }
                                progress = true;
                            }
                        }
                    }
                }
                _ => {}
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(sh.progress(progress, super::metadata::CONTROL_FLOW))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::super::{parse, Kind, Stage};
    use super::*;
    use crate::shaderc::online::arena::Arena;

    /// `nir_compare_derefs` through structure members
    /// (compare_deref_paths, nir_deref.c:602-607): two members of one
    /// element do not alias, one member reached twice is equal, a member
    /// of an element at a run-time index may alias the same member of a
    /// constant one and contains nothing. The case is made up.
    #[test]
    fn members_compare_as_mesa_compares_them() {
        const TEXT: &str = "decl_var uniform INTERP_MODE_NONE none highp int i (~0, 0, 0)
impl main {
    decl_var  INTERP_MODE_NONE none S[2] s
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    32     %1 = deref_var &i (uniform highp int)
    32     %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &s (function_temp S[2])
    32     %4 = deref_array &(*%3)[1] (function_temp S)  // &s[1]
    32     %5 = deref_struct &%4->a (function_temp float)  // &s[1].a
    32     %6 = deref_struct &%4->b (function_temp vec2)  // &s[1].b
    32     %7 = deref_struct &%4->a (function_temp float)  // &s[1].a
    32     %8 = deref_array &(*%3)[%2] (function_temp S)  // &s[%2]
    32     %9 = deref_struct &%8->a (function_temp float)  // &s[%2].a
                // succs: b1
    block b1:
}
";
        let mut buf = std::vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let sh = parse::shader(&arena, Stage::Fragment, TEXT);
        let derefs: Vec<InstrId> =
            sh.block_instrs(sh.start_block()).filter(|&i| matches!(sh.instr(i).kind, Kind::Deref(_))).collect();
        let (a, b, a2, ia) = (derefs[3], derefs[4], derefs[5], derefs[7]);
        let c = |x, y| compare(&sh, "test", x, y).unwrap();
        assert_eq!(path(&sh, "test", ia).unwrap().n, 3);
        assert_eq!(c(a, b), cmp::DO_NOT_ALIAS);
        assert_eq!(c(a, a2), cmp::EQUAL | cmp::MAY_ALIAS | cmp::A_CONTAINS_B | cmp::B_CONTAINS_A);
        assert_eq!(c(a, ia), cmp::MAY_ALIAS);
        assert_eq!(c(b, ia), cmp::DO_NOT_ALIAS);
    }
}
