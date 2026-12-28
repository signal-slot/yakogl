// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_split_vars.c
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_split_vars.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_split_array_vars` (nir_split_vars.c:402-992): a variable that is
//! an array (or a matrix, or an array of matrices) of vectors is split
//! into one variable per element of each level that is never indexed
//! with a value known only at run time. A level indexed at run time stays
//! in the new variables' type, and its name part is `[*]`.
//!
//! Only the call Mesa's panfrost pipeline makes is ported: `bi_optimize_loop`
//! with `nir_var_function_temp` (bifrost_nir.c:209). With that mode the
//! shader's own variable list (`modes & ~nir_var_function_temp`,
//! :924-931, :965-971) is never looked at; another mode is refused.
//!
//! A type here has at most two array levels: an array of matrices (a
//! [`Type`] holds one array size and a matrix's columns). A variable that
//! holds a structure is not split (`num_array_levels_in_array_of_vector_type`
//! is -1 for it), so the pass never needs a structure's layout.

use super::super::MaliError;
use super::deref::{self, Path};
use super::lower_vars_to_ssa::deref_instr_has_complex_use;
use super::{
    metadata, mode, BaseType, Builder, Cursor, DerefType, InstrId, Kind, NirIntrinsic, PassError, Shader, Type, Var,
    VarId,
};
use crate::shaderc::online::arena::AVec;

const PASS: &str = "nir_split_array_vars";

type R<T> = Result<T, PassError>;

fn refuse<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: PASS, shape })
}

/// The most array levels a [`Type`] has: an array of matrices.
const MAX_LEVELS: usize = 2;

/// The longest name a split variable gets (Mesa's `ralloc_asprintf` has no
/// limit; a longer one is refused).
const NAME_MAX: usize = 256;

/// `struct array_level_info` (:402-405).
#[derive(Clone, Copy, Default)]
struct Level {
    array_len: u32,
    split: bool,
}

/// `struct array_var_info` (:415-425) of one variable, with the leaves of
/// its `root_split` tree (`struct array_split`, :407-413). The leaves are
/// made in the order of `create_split_array_vars`'s recursion: by the
/// split levels' indices, the first level first, so they are the
/// variables `first_split ..` and a leaf's number is the split indices read
/// as one number (each digit below its level's `array_len`).
#[derive(Clone, Copy)]
struct Info {
    /// In `var_info_map` (`_mesa_hash_table_insert`, removed again by
    /// `_mesa_hash_table_remove_key` at :649).
    present: bool,
    split_var_type: Type,
    num_levels: usize,
    levels: [Level; MAX_LEVELS],
    first_split: VarId,
}

const NO_INFO: Info = Info {
    present: false,
    split_var_type: Type::vec(BaseType::Float, 1),
    num_levels: 0,
    levels: [Level { array_len: 0, split: false }; MAX_LEVELS],
    first_split: VarId::NONE,
};

/// The pass's tables: `var_info_map` by variable, and the set of
/// `get_complex_used_vars` (:43-68), made the first time it is asked.
struct State<'a> {
    infos: AVec<'a, Info>,
    complex: Option<AVec<'a, bool>>,
}

impl State<'_> {
    /// `get_array_var_info` (:477-484).
    fn info(&self, v: VarId) -> Option<Info> {
        let info = *self.infos.as_slice().get(v.ix())?;
        info.present.then_some(info)
    }
}

/// `glsl_type_is_vector_or_scalar` (no cooperative matrix here): a
/// numeric vector or scalar, not a sampler nor a structure.
fn is_vector_or_scalar(t: Type) -> bool {
    deref::is_vector_or_scalar(t) && !matches!(t.base, BaseType::Sampler(_) | BaseType::Struct(_))
}

/// `glsl_get_array_element` (glsl_types.c:3475-3482): an array's element,
/// a matrix's column, a vector's scalar.
fn array_element(t: Type) -> Type {
    if t.array != 0 || t.unsized_array {
        t.without_array()
    } else if t.cols > 1 {
        Type::vec(t.base, t.vec)
    } else {
        Type::vec(t.base, 1)
    }
}

/// `glsl_type_is_matrix`.
fn is_matrix(t: Type) -> bool {
    t.array == 0 && !t.unsized_array && t.cols > 1
}

/// `num_array_levels_in_array_of_vector_type` (:93-119). No type here is
/// an interface.
fn num_array_levels_in_array_of_vector_type(mut t: Type) -> i32 {
    let mut num_levels = 0;
    loop {
        if deref::is_array_or_matrix(t) {
            num_levels += 1;
            t = array_element(t);
        } else if is_vector_or_scalar(t) {
            return num_levels;
        } else {
            /* Not an array of vectors */
            return -1;
        }
    }
}

/// `is_array_deref_of_vec` (:32-41).
fn is_array_deref_of_vec(sh: &Shader, d: InstrId) -> bool {
    if !matches!(deref::deref(sh, d).deref_type, DerefType::Array | DerefType::ArrayWildcard) {
        return false;
    }
    is_vector_or_scalar(deref::deref(sh, deref::parent(sh, d)).ty)
}

/// `get_complex_used_vars` (:43-68): the variables a deref of which has a
/// complex use (`nir_deref_instr_has_complex_use` with
/// `allow_atomics`; this IR has no deref atomics, so the option changes
/// nothing).
fn get_complex_used_vars<'a>(sh: &Shader<'_, 'a>) -> R<AVec<'a, bool>> {
    let n = sh.num_vars() as usize;
    let mut set = AVec::with_capacity(sh.arena, n).map_err(|_| MaliError::OutOfScratch)?;
    for _ in 0..n {
        set.push(sh.arena, false).map_err(|_| MaliError::OutOfScratch)?;
    }
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            let Kind::Deref(dr) = sh.instr(i).kind else { continue };
            /* We only need to consider var derefs because
             * nir_deref_instr_has_complex_use is recursive. */
            if dr.deref_type == DerefType::Var && deref_instr_has_complex_use(sh, i) {
                set.as_mut_slice()[dr.var.ix()] = true;
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(set)
}

/// `init_var_list_array_infos` (:427-475) of the impl's locals.
fn init_var_list_array_infos<'a>(sh: &Shader<'_, 'a>, st: &mut State<'a>) -> R<bool> {
    let mut has_array = false;
    for v in 0..sh.num_vars() {
        let var = VarId(v);
        if sh.var(var).mode != mode::FUNCTION_TEMP {
            continue;
        }
        let ty = sh.var(var).ty;
        let num_levels = num_array_levels_in_array_of_vector_type(ty);
        if num_levels <= 0 {
            continue;
        }
        if st.complex.is_none() {
            st.complex = Some(get_complex_used_vars(sh)?);
        }
        /* We can't split a variable that's referenced with deref that has
         * any sort of complex usage. */
        if st.complex.as_ref().is_some_and(|c| c.as_slice()[var.ix()]) {
            continue;
        }
        let num_levels = num_levels as usize;
        if num_levels > MAX_LEVELS {
            return refuse("an array of more than two levels");
        }
        let mut info = Info { present: true, num_levels, ..NO_INFO };
        let mut t = ty;
        for level in info.levels.iter_mut().take(num_levels) {
            level.array_len = deref::length(t);
            t = array_element(t);
            /* All levels start out initially as split */
            level.split = true;
        }
        st.infos.as_mut_slice()[var.ix()] = info;
        has_array = true;
    }
    Ok(has_array)
}

/// `get_array_deref_info` (:486-499).
fn get_array_deref_info(sh: &Shader, st: &State, d: InstrId, modes: u32) -> Option<Info> {
    if !deref::mode_may_be(sh, d, modes) {
        return None;
    }
    let var = deref::deref(sh, d).var;
    if var.is_none() {
        return None;
    }
    st.info(var)
}

/// The path of a load's, store's or copy's deref of a variable with
/// `info`. Mesa reads `path.path[i + 1]` for every level (:518, :677,
/// :692, :868-882); a path that ends before the last level (an access of a
/// whole array or matrix) would read past it, so it is refused.
fn level_path(sh: &Shader, d: InstrId, info: &Info) -> R<Path> {
    let path = deref::path(sh, PASS, d)?;
    if path.n < info.num_levels + 1 {
        return refuse("an access of a whole array or matrix level");
    }
    Ok(path)
}

/// `mark_array_deref_used` (:501-524).
fn mark_array_deref_used(sh: &Shader, st: &mut State, d: InstrId, modes: u32) -> R<()> {
    let Some(info) = get_array_deref_info(sh, st, d, modes) else { return Ok(()) };
    let path = level_path(sh, d, &info)?;
    let var = deref::deref(sh, d).var;
    /* Walk the path and look for indirects.  If we have an array deref with
     * an indirect, mark the given level as not being split. */
    for i in 0..info.num_levels {
        let p = path.p[i + 1];
        if deref::deref(sh, p).deref_type == DerefType::Array && deref::const_index(sh, p).is_none() {
            st.infos.as_mut_slice()[var.ix()].levels[i].split = false;
        }
    }
    Ok(())
}

/// The deref an intrinsic's source `n` is (`nir_src_as_deref`).
fn src_deref(sh: &Shader, i: InstrId, n: u32) -> R<InstrId> {
    deref::deref_of(sh, PASS, sh.src_def(sh.instr_src(i, n)))
}

/// `mark_array_usage_impl` (:526-555).
fn mark_array_usage_impl(sh: &Shader, st: &mut State, modes: u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { continue };
            match op {
                NirIntrinsic::CopyDeref => {
                    mark_array_deref_used(sh, st, src_deref(sh, i, 1)?, modes)?;
                    mark_array_deref_used(sh, st, src_deref(sh, i, 0)?, modes)?;
                }
                NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref => {
                    mark_array_deref_used(sh, st, src_deref(sh, i, 0)?, modes)?;
                }
                _ => {}
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// A name being built ([`NAME_MAX`] bytes at most).
struct Name {
    buf: [u8; NAME_MAX],
    len: usize,
}

impl Name {
    fn push(&mut self, s: &[u8]) -> R<()> {
        let end = self.len + s.len();
        if end > NAME_MAX {
            return refuse("a split variable name of more than 256 bytes");
        }
        self.buf[self.len..end].copy_from_slice(s);
        self.len = end;
        Ok(())
    }

    fn push_index(&mut self, n: u32) -> R<()> {
        let mut digits = [0u8; 10];
        let mut k = digits.len();
        let mut n = n;
        loop {
            k -= 1;
            digits[k] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.push(b"[")?;
        self.push(&digits[k..])?;
        self.push(b"]")
    }
}

/// `create_split_array_vars` (:557-597) of one variable: its leaves in
/// the recursion's order, each named `(name[i][*]...)` (`[%d]` for a split
/// level, `[*]` for one that stays) and of `split_var_type`, created at the
/// end of the locals (`nir_local_variable_create`, a zeroed variable: no
/// precision, no location).
fn create_split_array_vars(sh: &mut Shader, info: &mut Info, name: &str) -> R<()> {
    let mut count: u32 = 1;
    for level in &info.levels[..info.num_levels] {
        if level.split {
            count = count.checked_mul(level.array_len).ok_or(PassError::Mali(MaliError::OutOfScratch))?;
        }
    }
    for leaf in 0..count {
        /* the split levels' indices of leaf number `leaf` */
        let mut index = [0u32; MAX_LEVELS];
        let mut rest = leaf;
        for i in (0..info.num_levels).rev() {
            if info.levels[i].split {
                index[i] = rest % info.levels[i].array_len;
                rest /= info.levels[i].array_len;
            }
        }
        let mut full = Name { buf: [0; NAME_MAX], len: 0 };
        full.push(b"(")?;
        full.push(name.as_bytes())?;
        for i in 0..info.num_levels {
            if info.levels[i].split {
                full.push_index(index[i])?;
            } else {
                full.push(b"[*]")?;
            }
        }
        /* We add parens to the variable name so it looks like
         * "(foo[2][*])" so that further derefs will look like
         * "(foo[2][*])[ssa_6]" */
        full.push(b")")?;
        /* the parts are whole `str`s and ASCII, so the bytes are UTF-8 */
        let text = core::str::from_utf8(&full.buf[..full.len]).unwrap_or("");
        let stored = sh.arena.alloc_str(text).map_err(|_| MaliError::OutOfScratch)?;
        let v = sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: info.split_var_type,
            precision: 0,
            location: 0,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            name: stored,
        })?;
        if leaf == 0 {
            info.first_split = v;
        }
    }
    Ok(())
}

/// `split_var_list_arrays` (:599-664) of the impl's locals.
fn split_var_list_arrays<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>) -> R<bool> {
    /* the variables split, in list order (`split_vars`) */
    let mut split_vars: AVec<VarId> = AVec::new();
    let n = sh.num_vars();
    for v in 0..n {
        let var = VarId(v);
        if sh.var(var).mode != mode::FUNCTION_TEMP {
            continue;
        }
        let Some(info) = st.info(var) else { continue };
        let ty = sh.var(var).ty;
        let mut has_split = false;
        /* glsl_without_array_or_matrix */
        let mut split_type = ty.without_array();
        if is_matrix(split_type) {
            split_type = Type::vec(split_type.base, split_type.vec);
        }
        for i in (0..info.num_levels).rev() {
            if info.levels[i].split {
                has_split = true;
                continue;
            }
            /* If the original type was a matrix type, we'd like to keep
             * that so we don't convert matrices into arrays. */
            if i == info.num_levels - 1 && is_matrix(ty.without_array()) {
                /* glsl_matrix_type(base, glsl_get_components, len) */
                split_type = Type {
                    base: split_type.base,
                    vec: split_type.vec,
                    cols: info.levels[i].array_len as u8,
                    ..split_type
                };
            } else {
                /* glsl_array_type(split_type, len, 0): the element is a
                 * vector or a matrix here, never an array */
                if split_type.array != 0 || split_type.unsized_array {
                    return refuse("an array of arrays");
                }
                split_type = Type { array: info.levels[i].array_len, ..split_type };
            }
        }
        if has_split {
            st.infos.as_mut_slice()[var.ix()].split_var_type = split_type;
            /* To avoid list confusion (we'll be adding things as we split
             * variables), pull all of the variables we plan to split off
             * of the main variable list. */
            sh.var_remove(var);
            split_vars.push(sh.arena, var).map_err(|_| MaliError::OutOfScratch)?;
        } else {
            /* If we're not modifying this variable, delete the info so we
             * skip it faster in later passes. */
            st.infos.as_mut_slice()[var.ix()].present = false;
        }
    }
    for &var in split_vars.as_slice() {
        let mut info = st.infos.as_slice()[var.ix()];
        let name = sh.var(var).name;
        create_split_array_vars(sh, &mut info, name)?;
        if info.first_split.is_none() {
            /* Mesa makes no variable and asserts at the first access */
            return refuse("a split level of no element");
        }
        st.infos.as_mut_slice()[var.ix()] = info;
    }
    let any = !split_vars.is_empty();
    split_vars.release(sh.arena);
    Ok(any)
}

/// `deref_has_split_wildcard` (:666-681).
fn deref_has_split_wildcard(sh: &Shader, path: &Path, info: Option<&Info>) -> bool {
    let Some(info) = info else { return false };
    (0..info.num_levels)
        .any(|i| deref::deref(sh, path.p[i + 1]).deref_type == DerefType::ArrayWildcard && info.levels[i].split)
}

/// `array_path_is_out_of_bounds` (:683-702).
fn array_path_is_out_of_bounds(sh: &Shader, path: &Path, info: &Info) -> bool {
    (0..info.num_levels).any(|i| {
        let p = path.p[i + 1];
        if deref::deref(sh, p).deref_type == DerefType::ArrayWildcard {
            return false;
        }
        deref::const_index(sh, p).is_some_and(|k| k >= info.levels[i].array_len as u64)
    })
}

/// `info->levels[level].split` of a side with an info; a wildcard past
/// the last level (of a vector's components) would read past Mesa's
/// array, and is refused.
fn level_split(info: Option<&Info>, level: usize) -> R<bool> {
    match info {
        None => Ok(false),
        Some(info) if level < info.num_levels => Ok(info.levels[level].split),
        Some(_) => refuse("a wildcard copy of a vector's components"),
    }
}

/// One side of `emit_split_copies`: the path, its info, the level and the
/// deref built so far.
#[derive(Clone, Copy)]
struct Side<'p> {
    info: Option<Info>,
    path: &'p Path,
    level: usize,
    deref: InstrId,
}

/// `emit_split_copies` (:704-758).
fn emit_split_copies(b: &mut Builder, mut dst: Side, mut src: Side) -> R<()> {
    let mut dst_p = dst.path.get(dst.level + 1);
    while let Some(p) = dst_p {
        if deref::deref(b.sh, p).deref_type == DerefType::ArrayWildcard {
            break;
        }
        dst.deref = deref::build_follower(b, dst.deref, p)?;
        dst.level += 1;
        dst_p = dst.path.get(dst.level + 1);
    }
    let mut src_p = src.path.get(src.level + 1);
    while let Some(p) = src_p {
        if deref::deref(b.sh, p).deref_type == DerefType::ArrayWildcard {
            break;
        }
        src.deref = deref::build_follower(b, src.deref, p)?;
        src.level += 1;
        src_p = src.path.get(src.level + 1);
    }
    match (dst_p, src_p) {
        (None, None) => {
            deref::build_copy(b, dst.deref, src.deref)?;
        }
        (Some(_), Some(_)) => {
            /* both are wildcards here (the loops above stop at one) */
            if level_split(dst.info.as_ref(), dst.level)? || level_split(src.info.as_ref(), src.level)? {
                /* There are no indirects at this level on one of the
                 * source or the destination so we are lowering it. */
                let len = deref::length(deref::deref(b.sh, dst.path.p[dst.level]).ty);
                if len != deref::length(deref::deref(b.sh, src.path.p[src.level]).ty) {
                    return refuse("a wildcard copy of arrays of two lengths");
                }
                for i in 0..len as u64 {
                    /* the arguments are evaluated right to left in the
                     * reference build: the source element first */
                    let s = deref::build_array_imm(b, src.deref, i)?;
                    let d = deref::build_array_imm(b, dst.deref, i)?;
                    emit_split_copies(
                        b,
                        Side { level: dst.level + 1, deref: d, ..dst },
                        Side { level: src.level + 1, deref: s, ..src },
                    )?;
                }
            } else {
                /* Neither side is being split so we just keep going (the
                 * source's wildcard first, as above) */
                let s = deref::build_array_wildcard(b, src.deref)?;
                let d = deref::build_array_wildcard(b, dst.deref)?;
                emit_split_copies(
                    b,
                    Side { level: dst.level + 1, deref: d, ..dst },
                    Side { level: src.level + 1, deref: s, ..src },
                )?;
            }
        }
        /* Mesa asserts both end together */
        _ => return refuse("a copy whose two sides end at different levels"),
    }
    Ok(())
}

/// `split_array_copies_impl` (:760-802).
fn split_array_copies_impl(sh: &mut Shader, st: &State, modes: u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if let Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } = sh.instr(i).kind {
                split_array_copy(sh, st, modes, i)?;
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// The body of `split_array_copies_impl`'s walk for the copy `copy`.
fn split_array_copy(sh: &mut Shader, st: &State, modes: u32, copy: InstrId) -> R<()> {
    let dst_deref = src_deref(sh, copy, 0)?;
    let src_deref = src_deref(sh, copy, 1)?;
    let dst_info = get_array_deref_info(sh, st, dst_deref, modes);
    let src_info = get_array_deref_info(sh, st, src_deref, modes);
    if dst_info.is_none() && src_info.is_none() {
        return Ok(());
    }
    let dst_path = match &dst_info {
        Some(info) => level_path(sh, dst_deref, info)?,
        None => deref::path(sh, PASS, dst_deref)?,
    };
    let src_path = match &src_info {
        Some(info) => level_path(sh, src_deref, info)?,
        None => deref::path(sh, PASS, src_deref)?,
    };
    if !deref_has_split_wildcard(sh, &dst_path, dst_info.as_ref())
        && !deref_has_split_wildcard(sh, &src_path, src_info.as_ref())
    {
        return Ok(());
    }
    /* b.cursor = nir_instr_remove(&copy->instr) (nir.h:4806-4818) */
    let prev = sh.instr_prev(copy);
    let at = if prev.is_none() { Cursor::BeforeBlock(sh.instr(copy).block) } else { Cursor::AfterInstr(prev) };
    sh.instr_remove(copy);
    let mut b = Builder::at(sh, at);
    emit_split_copies(
        &mut b,
        Side { info: dst_info, path: &dst_path, level: 0, deref: dst_path.p[0] },
        Side { info: src_info, path: &src_path, level: 0, deref: src_path.p[0] },
    )
}

/// `split_array_access_impl` (:804-904).
fn split_array_access_impl(sh: &mut Shader, st: &State, modes: u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            match sh.instr(i).kind {
                Kind::Deref(_) => {
                    /* Clean up any dead derefs we find lying around.  They
                     * may refer to variables we're planning to split. */
                    if deref::mode_may_be(sh, i, modes) {
                        deref::remove_if_unused(sh, i);
                    }
                }
                Kind::Intrinsic {
                    op: NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref | NirIntrinsic::CopyDeref,
                    ..
                } => {
                    split_array_access(sh, st, modes, i)?;
                }
                _ => {}
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// The body of `split_array_access_impl`'s walk for the load, store or
/// copy `intrin` (:828-901).
fn split_array_access(sh: &mut Shader, st: &State, modes: u32, intrin: InstrId) -> R<()> {
    let Kind::Intrinsic { op, .. } = sh.instr(intrin).kind else { return Ok(()) };
    let num_derefs = if op == NirIntrinsic::CopyDeref { 2 } else { 1 };
    for d in 0..num_derefs {
        let dr = src_deref(sh, intrin, d)?;
        let Some(info) = get_array_deref_info(sh, st, dr, modes) else { continue };
        let path = level_path(sh, dr, &info)?;
        let at = Cursor::BeforeInstr(intrin);
        if array_path_is_out_of_bounds(sh, &path, &info) {
            /* If one of the derefs is out-of-bounds, we just delete the
             * instruction. (...) For loads, we replace their uses with an
             * undef instruction and for copies we just delete the copy
             * since it was writing undefined garbage anyway and we may as
             * well leave the random garbage in the destination alone. */
            if op == NirIntrinsic::LoadDeref {
                let def = sh.instr(intrin).def;
                let (comps, bits) = (sh.def(def).comps, sh.def(def).bits);
                let mut b = Builder::at(sh, at);
                let u = b.undef(comps, bits)?;
                sh.def_rewrite_uses(def, u);
            }
            sh.instr_remove(intrin);
            for k in 0..num_derefs {
                let x = src_deref(sh, intrin, k)?;
                deref::remove_if_unused(sh, x);
            }
            break;
        }
        /* the leaf of the split levels' indices */
        let mut leaf: u32 = 0;
        for i in 0..info.num_levels {
            if info.levels[i].split {
                let p = path.p[i + 1];
                if deref::deref(sh, p).deref_type != DerefType::Array {
                    return refuse("a wildcard of a split level outside a copy");
                }
                /* a split level has no index known only at run time
                 * (mark_array_deref_used), and none out of bounds */
                let Some(index) = deref::const_index(sh, p) else {
                    return refuse("a run-time index of a split level");
                };
                leaf = leaf * info.levels[i].array_len + index as u32;
            }
        }
        let split_var = VarId(info.first_split.0 + leaf);
        let mut b = Builder::at(sh, at);
        let v = b.sh.deref_var_create(split_var)?;
        b.insert(v)?;
        let mut new_deref = v;
        for i in 0..info.num_levels {
            if !info.levels[i].split {
                new_deref = deref::build_follower(&mut b, new_deref, path.p[i + 1])?;
            }
        }
        if is_array_deref_of_vec(b.sh, dr) {
            new_deref = deref::build_follower(&mut b, new_deref, dr)?;
        }
        if deref::deref(sh, new_deref).ty != deref::deref(sh, dr).ty {
            /* Mesa asserts it */
            return refuse("a split deref of another type");
        }
        /* Rewrite the deref source to point to the split one */
        let s = sh.instr_src(intrin, d);
        let nd = sh.instr(new_deref).def;
        sh.src_rewrite(s, nd);
        deref::remove_if_unused(sh, dr);
    }
    Ok(())
}

/// `nir_split_array_vars` (:906-992) with `modes` `nir_var_function_temp`,
/// the one call Mesa's pipeline makes (bifrost_nir.c:209).
pub fn split_array_vars(sh: &mut Shader, modes: u32) -> R<bool> {
    if modes != mode::FUNCTION_TEMP {
        return refuse("a mode other than function_temp (only bifrost_nir.c:209's call is ported)");
    }
    let n = sh.num_vars() as usize;
    let mut infos = AVec::with_capacity(sh.arena, n).map_err(|_| MaliError::OutOfScratch)?;
    for _ in 0..n {
        infos.push(sh.arena, NO_INFO).map_err(|_| MaliError::OutOfScratch)?;
    }
    let mut st = State { infos, complex: None };
    let r = split_array_vars_impl(sh, &mut st, modes);
    if let Some(c) = st.complex.take() {
        c.release(sh.arena);
    }
    st.infos.release(sh.arena);
    r
}

fn split_array_vars_impl<'a>(sh: &mut Shader<'_, 'a>, st: &mut State<'a>, modes: u32) -> R<bool> {
    /* the impl's locals (:945-958) */
    let has_local_array = init_var_list_array_infos(sh, st)?;
    if has_local_array {
        mark_array_usage_impl(sh, st, modes)?;
    }
    /* If we failed to find any arrays of arrays, bail early
     * (nir_shader_preserve_all_metadata: no progress keeps it all). */
    if !has_local_array {
        return Ok(sh.progress(false, metadata::NONE));
    }
    let has_local_splits = split_var_list_arrays(sh, st)?;
    if has_local_splits {
        split_array_copies_impl(sh, st, modes)?;
        split_array_access_impl(sh, st, modes)?;
        Ok(sh.progress(true, metadata::CONTROL_FLOW))
    } else {
        /* nir_no_progress */
        Ok(sh.progress(false, metadata::NONE))
    }
}

// ---- nir_shrink_vec_array_vars (:994-1811) ----

const SHRINK: &str = "nir_shrink_vec_array_vars";

fn refuse_shrink<T>(shape: &'static str) -> R<T> {
    Err(PassError::Refused { pass: SHRINK, shape })
}

/// `struct array_level_usage` (:1012-1024). `levels_copied` is a list
/// of edges in [`Usages::level_copies`].
#[derive(Clone, Copy, Default)]
struct LevelUsage {
    array_len: u32,
    max_read_constant: u32,
    max_read_indirect: u32,
    max_written_constant: u32,
    max_written_indirect: u32,
    /* True if there is a copy that isn't to/from a shrinkable array */
    has_external_copy: bool,
}

/// `struct vec_var_usage` (:1026-1042) of one variable. `vars_copied` is
/// a list of edges in [`Usages::var_copies`].
#[derive(Clone, Copy, Default)]
struct VecUsage {
    /// In `var_usage_map`.
    present: bool,
    all_comps: u32,
    comps_read: u32,
    comps_written: u32,
    comps_kept: u32,
    has_external_copy: bool,
    has_complex_use: bool,
    num_levels: usize,
    levels: [LevelUsage; MAX_LEVELS],
}

/// `var_usage_map` by variable, the `vars_copied` and `levels_copied`
/// sets as edges (a set's order does not change the fixed point below,
/// which only joins), and `range_ht`.
struct Usages<'a> {
    map: AVec<'a, VecUsage>,
    /// (variable, the variable its copies read or write)
    var_copies: AVec<'a, (VarId, VarId)>,
    /// (variable, level, copied variable, its level)
    level_copies: AVec<'a, (VarId, usize, VarId, usize)>,
    range_ht: super::range_analysis::RangeHt<'a>,
}

impl<'a> Usages<'a> {
    fn get(&self, v: VarId) -> Option<VecUsage> {
        let u = *self.map.as_slice().get(v.ix())?;
        u.present.then_some(u)
    }

    fn at(&mut self, v: VarId) -> &mut VecUsage {
        &mut self.map.as_mut_slice()[v.ix()]
    }

    /// `get_vec_var_usage` (:1044-1082): with `add`, made for an array of
    /// vectors the first time.
    fn get_vec_var_usage(&mut self, sh: &Shader, v: VarId, add: bool) -> R<Option<VecUsage>> {
        if let Some(u) = self.get(v) {
            return Ok(Some(u));
        }
        if !add {
            return Ok(None);
        }
        /* Check to make sure that we are working with an array of
         * vectors.  We don't bother to shrink single vectors (...) */
        let ty = sh.var(v).ty;
        let num_levels = num_array_levels_in_array_of_vector_type(ty);
        if num_levels < 1 {
            return Ok(None); /* Not an array of vectors */
        }
        let num_levels = num_levels as usize;
        if num_levels > MAX_LEVELS {
            return refuse_shrink("an array of more than two levels");
        }
        let mut u = VecUsage { present: true, num_levels, ..VecUsage::default() };
        let mut t = ty;
        for level in u.levels.iter_mut().take(num_levels) {
            level.array_len = deref::length(t);
            t = array_element(t);
        }
        u.all_comps = (1u32 << t.components()) - 1;
        *self.at(v) = u;
        Ok(Some(u))
    }

    /// `get_vec_deref_usage` (:1084-1099).
    fn get_vec_deref_usage(&mut self, sh: &Shader, d: InstrId, modes: u32, add: bool) -> R<Option<VecUsage>> {
        if !deref::mode_may_be(sh, d, modes) {
            return Ok(None);
        }
        let var = deref::deref(sh, d).var;
        if var.is_none() {
            return Ok(None);
        }
        self.get_vec_var_usage(sh, var, add)
    }
}

/// `mark_deref_if_complex` (:1101-1125).
fn mark_deref_if_complex(sh: &Shader, u: &mut Usages, d: InstrId, modes: u32) -> R<()> {
    /* Only bother with var derefs because nir_deref_instr_has_complex_use
     * is recursive. */
    let dr = deref::deref(sh, d);
    if dr.deref_type != DerefType::Var {
        return Ok(());
    }
    if sh.var(dr.var).mode & modes == 0 {
        return Ok(());
    }
    if !deref_instr_has_complex_use(sh, d) {
        return Ok(());
    }
    if u.get_vec_var_usage(sh, dr.var, true)?.is_none() {
        return Ok(());
    }
    u.at(dr.var).has_complex_use = true;
    Ok(())
}

/// `mark_deref_used` (:1127-1233).
fn mark_deref_used<'a>(
    sh: &Shader<'_, 'a>,
    u: &mut Usages<'a>,
    d: InstrId,
    mut comps_read: u32,
    mut comps_written: u32,
    copy_deref: Option<InstrId>,
    modes: u32,
) -> R<()> {
    if !deref::mode_may_be(sh, d, modes) {
        return Ok(());
    }
    let var = deref::deref(sh, d).var;
    if var.is_none() {
        return Ok(());
    }
    let Some(usage) = u.get_vec_var_usage(sh, var, true)? else { return Ok(()) };
    if is_array_deref_of_vec(sh, d) {
        if comps_read != 0 {
            comps_read = usage.all_comps;
        }
        if comps_written != 0 {
            comps_written = usage.all_comps;
        }
    }
    u.at(var).comps_read |= comps_read & usage.all_comps;
    u.at(var).comps_written |= comps_written & usage.all_comps;

    let mut copy_var = VarId::NONE;
    let mut copy_usage = None;
    if let Some(cd) = copy_deref {
        copy_usage = u.get_vec_deref_usage(sh, cd, modes, true)?;
        if copy_usage.is_some() {
            copy_var = deref::deref(sh, cd).var;
            u.var_copies.push(sh.arena, (var, copy_var)).map_err(|_| MaliError::OutOfScratch)?;
        } else {
            u.at(var).has_external_copy = true;
        }
    }

    let path = deref::path(sh, SHRINK, d)?;
    if path.n < usage.num_levels + 1 {
        return refuse_shrink("an access of a whole array or matrix level");
    }
    let copy_path = match (copy_usage, copy_deref) {
        (Some(_), Some(cd)) => Some(deref::path(sh, SHRINK, cd)?),
        _ => None,
    };

    let mut copy_i = 0;
    for i in 0..usage.num_levels {
        let p = path.p[i + 1];
        let mut indirect = false;
        let max_used;
        match deref::deref(sh, p).deref_type {
            DerefType::Array => {
                indirect = deref::const_index(sh, p).is_none();
                let index = deref::index(sh, p);
                max_used = super::range_analysis::unsigned_upper_bound(sh, &mut u.range_ht, (index, 0))?;
            }
            DerefType::ArrayWildcard => {
                /* For wildcards, we read or wrote the whole thing. */
                max_used = usage.levels[i].array_len.wrapping_sub(1);
                if let (Some(cu), Some(cp)) = (copy_usage, copy_path.as_ref()) {
                    /* Match each wildcard level with the level on
                     * copy_usage */
                    while let Some(q) = cp.get(copy_i + 1) {
                        if deref::deref(sh, q).deref_type == DerefType::ArrayWildcard {
                            break;
                        }
                        copy_i += 1;
                    }
                    if copy_i >= cu.num_levels {
                        /* Mesa reads past its levels */
                        return refuse_shrink("a wildcard copy past the copied variable's levels");
                    }
                    u.level_copies.push(sh.arena, (var, i, copy_var, copy_i)).map_err(|_| MaliError::OutOfScratch)?;
                    copy_i += 1;
                } else {
                    /* We have a wildcard and it comes from a variable we
                     * aren't tracking; flag it and we'll know to not
                     * shorten this array. */
                    u.at(var).levels[i].has_external_copy = true;
                }
            }
            _ => return refuse_shrink("a structure member in an array of vectors"),
        }
        let level = &mut u.at(var).levels[i];
        if comps_written != 0 {
            if indirect {
                level.max_written_indirect = level.max_written_indirect.max(max_used);
            } else {
                level.max_written_constant = level.max_written_constant.max(max_used);
            }
        }
        if comps_read != 0 {
            if indirect {
                level.max_read_indirect = level.max_read_indirect.max(max_used);
            } else {
                level.max_read_constant = level.max_read_constant.max(max_used);
            }
        }
    }
    Ok(())
}

/// `src_is_load_deref` (:1235-1243): `def` is a `load_deref` of the deref
/// `deref_def`.
fn src_is_load_deref(sh: &Shader, def: super::DefId, deref_def: super::DefId) -> bool {
    let i = sh.def_instr(def);
    match sh.instr(i).kind {
        Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => sh.src_def(sh.instr_src(i, 0)) == deref_def,
        _ => false,
    }
}

/// `get_non_self_referential_store_comps` (:1245-1289).
fn get_non_self_referential_store_comps(sh: &Shader, store: InstrId) -> u32 {
    let mut comps = sh.index(store, super::NirIndex::WriteMask).unwrap_or(0) as u32;
    let value = sh.src_def(sh.instr_src(store, 1));
    let deref_def = sh.src_def(sh.instr_src(store, 0));
    let src_instr = sh.def_instr(value);
    let Kind::Alu { op, .. } = sh.instr(src_instr).kind else { return comps };
    if op == super::NirOp::Mov {
        /* If it's just a swizzle of a load from the same deref, discount
         * any channels that don't move in the swizzle. */
        let s = sh.instr_src(src_instr, 0);
        if src_is_load_deref(sh, sh.src_def(s), deref_def) {
            for i in 0..16 {
                if sh.src_channel(s, i) as usize == i {
                    comps &= !(1u32 << i);
                }
            }
        }
    } else if super::op_is_vec(op) {
        /* If it's a vec, discount any channels that are just loads from
         * the same deref put in the same spot. */
        for i in 0..op.info().num_inputs as u32 {
            let s = sh.instr_src(src_instr, i);
            if src_is_load_deref(sh, sh.src_def(s), deref_def) && sh.src_channel(s, 0) as u32 == i {
                comps &= !(1u32 << i);
            }
        }
    }
    comps
}

/// `find_used_components_impl` (:1291-1343).
fn find_used_components_impl<'a>(sh: &Shader<'_, 'a>, u: &mut Usages<'a>, modes: u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            match sh.instr(i).kind {
                Kind::Deref(_) => mark_deref_if_complex(sh, u, i, modes)?,
                Kind::Intrinsic { op: NirIntrinsic::LoadDeref, .. } => {
                    let read = sh.def_components_read(sh.instr(i).def);
                    mark_deref_used(sh, u, src_deref_of(sh, i, 0)?, read, 0, None, modes)?;
                }
                Kind::Intrinsic { op: NirIntrinsic::StoreDeref, .. } => {
                    let written = get_non_self_referential_store_comps(sh, i);
                    mark_deref_used(sh, u, src_deref_of(sh, i, 0)?, 0, written, None, modes)?;
                }
                Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => {
                    /* Just mark everything used for copies. */
                    let dst = src_deref_of(sh, i, 0)?;
                    let src = src_deref_of(sh, i, 1)?;
                    mark_deref_used(sh, u, dst, 0, !0, Some(src), modes)?;
                    mark_deref_used(sh, u, src, !0, 0, Some(dst), modes)?;
                }
                /* no deref atomics in this IR */
                _ => {}
            }
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// The deref an intrinsic's source `n` is, refused in the shrink pass's
/// name.
fn src_deref_of(sh: &Shader, i: InstrId, n: u32) -> R<InstrId> {
    deref::deref_of(sh, SHRINK, sh.src_def(sh.instr_src(i, n)))
}

/// `shrink_vec_var_list` (:1345-1530) of the impl's locals. A local has
/// no constant initializer here (`nir_lower_variable_initializers` ran
/// before), so `zero_init` is false.
fn shrink_vec_var_list(sh: &mut Shader, u: &mut Usages) -> R<bool> {
    let n = sh.num_vars();
    /* Initialize the components kept field of each variable. (...) */
    for v in 0..n {
        let var = VarId(v);
        if sh.var(var).mode & mode::FUNCTION_TEMP == 0 {
            continue;
        }
        if u.get(var).is_none() {
            continue;
        }
        let usage = u.at(var);
        if usage.has_external_copy || usage.has_complex_use {
            usage.comps_kept = usage.all_comps;
        } else {
            usage.comps_kept = usage.comps_read & usage.comps_written;
        }
        let complex = usage.has_complex_use;
        for level in usage.levels.iter_mut().take(usage.num_levels) {
            if level.has_external_copy || complex {
                continue; /* Can't shrink */
            }
            let max_read = level.max_read_indirect.max(level.max_read_constant);
            let max_written_constant = level.max_written_constant;
            /* Constant OOB writes will be removed, but indirect writes
             * must remain in bounds. */
            let max_used = max_read.min(max_written_constant).max(level.max_written_indirect);
            level.array_len = max_used.min(level.array_len.wrapping_sub(1)).wrapping_add(1);
        }
    }

    /* In order for variable copies to work, we have to have the same data
     * type on the source and the destination. (...) a little fixed-point
     * algorithm */
    loop {
        let mut fp_progress = false;
        for v in 0..n {
            let var = VarId(v);
            if sh.var(var).mode & mode::FUNCTION_TEMP == 0 || u.get(var).is_none() {
                continue;
            }
            for k in 0..u.var_copies.len() {
                let (a, b) = u.var_copies.as_slice()[k];
                if a != var {
                    continue;
                }
                let (ka, kb) = (u.at(a).comps_kept, u.at(b).comps_kept);
                if ka != kb {
                    u.at(a).comps_kept = ka | kb;
                    u.at(b).comps_kept = ka | kb;
                    fp_progress = true;
                }
            }
            for k in 0..u.level_copies.len() {
                let (a, la, b, lb) = u.level_copies.as_slice()[k];
                if a != var {
                    continue;
                }
                let (x, y) = (u.at(a).levels[la].array_len, u.at(b).levels[lb].array_len);
                if x != y {
                    u.at(a).levels[la].array_len = x.max(y);
                    u.at(b).levels[lb].array_len = x.max(y);
                    fp_progress = true;
                }
            }
        }
        if !fp_progress {
            break;
        }
    }

    let mut vars_shrunk = false;
    for v in 0..n {
        let var = VarId(v);
        if sh.var(var).mode & mode::FUNCTION_TEMP == 0 {
            continue;
        }
        let Some(mut usage) = u.get(var) else { continue };
        let mut shrunk = false;
        let mut vec_type = sh.var(var).ty;
        for i in 0..usage.num_levels {
            /* If we've reduced the array to zero elements at some level,
             * just set comps_kept to 0 and delete the variable. */
            if usage.levels[i].array_len == 0 {
                usage.comps_kept = 0;
                break;
            }
            if usage.levels[i].array_len < deref::length(vec_type) {
                shrunk = true;
            }
            vec_type = array_element(vec_type);
        }
        u.at(var).comps_kept = usage.comps_kept;
        if usage.comps_kept != usage.all_comps {
            shrunk = true;
        }
        if usage.comps_kept == 0 {
            /* This variable is dead, remove it */
            vars_shrunk = true;
            sh.var_remove(var);
            continue;
        }
        if !shrunk {
            /* This variable doesn't need to be shrunk.  Remove it from the
             * hash table so later steps will ignore it. */
            u.at(var).present = false;
            continue;
        }
        /* Build the new var type */
        let new_num_comps = usage.comps_kept.count_ones() as u8;
        let var_ty = sh.var(var).ty;
        let mut new_type = Type::vec(vec_type.base, new_num_comps);
        for i in (0..usage.num_levels).rev() {
            let len = usage.levels[i].array_len;
            /* If the original type was a matrix type, we'd like to keep
             * that so we don't convert matrices into arrays. */
            if i == usage.num_levels - 1 && is_matrix(var_ty.without_array()) && new_num_comps > 1 && len > 1 {
                new_type = Type { cols: len as u8, ..new_type };
            } else {
                if new_type.array != 0 {
                    return refuse_shrink("an array of matrices that becomes an array of arrays");
                }
                new_type = Type { array: len, ..new_type };
            }
        }
        sh.var_mut(var).ty = new_type;
        vars_shrunk = true;
    }
    Ok(vars_shrunk)
}

/// `vec_deref_is_oob` (:1532-1555).
fn vec_deref_is_oob(sh: &Shader, d: InstrId, usage: &VecUsage) -> R<bool> {
    let path = deref::path(sh, SHRINK, d)?;
    if path.n < usage.num_levels + 1 {
        return refuse_shrink("an access of a whole array or matrix level");
    }
    for i in 0..usage.num_levels {
        let p = path.p[i + 1];
        if deref::deref(sh, p).deref_type == DerefType::ArrayWildcard {
            continue;
        }
        if deref::const_index(sh, p).is_some_and(|k| k >= usage.levels[i].array_len as u64) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `vec_deref_is_dead_or_oob` (:1557-1568).
fn vec_deref_is_dead_or_oob(sh: &Shader, u: &mut Usages, d: InstrId, modes: u32) -> R<bool> {
    let Some(usage) = u.get_vec_deref_usage(sh, d, modes, false)? else { return Ok(false) };
    Ok(usage.comps_kept == 0 || vec_deref_is_oob(sh, d, &usage)?)
}

/// `shrink_vec_var_access_impl` (:1570-1720).
fn shrink_vec_var_access_impl(sh: &mut Shader, u: &mut Usages, modes: u32) -> R<()> {
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            match sh.instr(i).kind {
                Kind::Deref(dr) => {
                    if deref::mode_may_be(sh, i, modes) && !deref::remove_if_unused(sh, i) {
                        /* Update the type in the deref to keep the types
                         * consistent as you walk down the chain. */
                        let ty = match dr.deref_type {
                            DerefType::Var => Some(sh.var(dr.var).ty),
                            DerefType::Array | DerefType::ArrayWildcard => {
                                Some(array_element(deref::deref(sh, deref::parent(sh, i)).ty))
                            }
                            _ => None,
                        };
                        if let (Some(ty), Kind::Deref(d)) = (ty, &mut sh.instr_mut(i).kind) {
                            d.ty = ty;
                        }
                    }
                }
                Kind::Intrinsic { op: NirIntrinsic::CopyDeref, .. } => {
                    /* If we have a copy whose source or destination has
                     * been deleted (...), then we just delete the copy
                     * instruction. */
                    let dst = src_deref_of(sh, i, 0)?;
                    let src = src_deref_of(sh, i, 1)?;
                    if vec_deref_is_dead_or_oob(sh, u, dst, modes)? || vec_deref_is_dead_or_oob(sh, u, src, modes)? {
                        sh.instr_remove(i);
                        deref::remove_if_unused(sh, dst);
                        deref::remove_if_unused(sh, src);
                    }
                }
                Kind::Intrinsic { op: op @ (NirIntrinsic::LoadDeref | NirIntrinsic::StoreDeref), .. } => {
                    shrink_vec_var_access(sh, u, modes, i, op)?;
                }
                _ => {}
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    Ok(())
}

/// The load and store case of `shrink_vec_var_access_impl` (:1640-1712).
fn shrink_vec_var_access(sh: &mut Shader, u: &mut Usages, modes: u32, intrin: InstrId, op: NirIntrinsic) -> R<()> {
    let d = src_deref_of(sh, intrin, 0)?;
    if !deref::mode_may_be(sh, d, modes) {
        return Ok(());
    }
    let Some(usage) = u.get_vec_deref_usage(sh, d, modes, false)? else { return Ok(()) };
    if usage.comps_kept == 0 || vec_deref_is_oob(sh, d, &usage)? {
        if op == NirIntrinsic::LoadDeref {
            let def = sh.instr(intrin).def;
            let (comps, bits) = (sh.def(def).comps, sh.def(def).bits);
            /* nir_undef inserts at the top of the impl wherever the
             * cursor is */
            let mut b = Builder::at(sh, Cursor::BeforeInstr(intrin));
            let un = b.undef(comps, bits)?;
            sh.def_rewrite_uses(def, un);
        }
        sh.instr_remove(intrin);
        deref::remove_if_unused(sh, d);
        return Ok(());
    }
    /* If we're not dropping any components, there's no need to compact
     * vectors. */
    if usage.comps_kept == usage.all_comps {
        return Ok(());
    }
    let Kind::Intrinsic { num_components, .. } = sh.instr(intrin).kind else { return Ok(()) };
    if op == NirIntrinsic::LoadDeref {
        let def = sh.instr(intrin).def;
        let bits = sh.def(def).bits;
        let mut b = Builder::at(sh, Cursor::AfterInstr(intrin));
        let undef = b.undef(1, bits)?;
        let mut vec_srcs = [super::DefId::NONE; 16];
        let mut c = 0u8;
        for (i, src) in vec_srcs.iter_mut().enumerate().take(num_components as usize) {
            if usage.comps_kept & (1u32 << i) != 0 {
                *src = super::nir_builder::channel(&mut b, def, c)?;
                c += 1;
            } else {
                *src = undef;
            }
        }
        let vec = super::nir_builder::vec(&mut b, &vec_srcs[..num_components as usize])?;
        sh.def_rewrite_uses_after(def, vec);
        /* The SSA def is now only used by the swizzle.  It's safe to
         * shrink the number of components. */
        if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(intrin).kind {
            *num_components = c;
        }
        sh.def_mut(def).comps = c;
    } else {
        let write_mask = sh.index(intrin, super::NirIndex::WriteMask).unwrap_or(0) as u32;
        let mut swizzle = [0u8; 16];
        let mut new_write_mask = 0u32;
        let mut c = 0usize;
        for i in 0..num_components as usize {
            if usage.comps_kept & (1u32 << i) != 0 {
                swizzle[c] = i as u8;
                if write_mask & (1u32 << i) != 0 {
                    new_write_mask |= 1u32 << c;
                }
                c += 1;
            }
        }
        let value = sh.src_def(sh.instr_src(intrin, 1));
        let mut b = Builder::at(sh, Cursor::BeforeInstr(intrin));
        let swizzled = super::nir_builder::swizzle(&mut b, value, &swizzle[..c])?;
        /* Rewrite to use the compacted source */
        let s = sh.instr_src(intrin, 1);
        sh.src_rewrite(s, swizzled);
        sh.set_index(intrin, super::NirIndex::WriteMask, new_write_mask as i32);
        if let Kind::Intrinsic { ref mut num_components, .. } = sh.instr_mut(intrin).kind {
            *num_components = c as u8;
        }
    }
    Ok(())
}

/// `nir_shrink_vec_array_vars` (:1740-1811) with `modes`
/// `nir_var_function_temp`, the one call Mesa's pipeline makes
/// (bifrost_nir.c:210).
pub fn shrink_vec_array_vars(sh: &mut Shader, modes: u32) -> R<bool> {
    if modes != mode::FUNCTION_TEMP {
        return refuse_shrink("a mode other than function_temp (only bifrost_nir.c:210's call is ported)");
    }
    /* function_impl_has_vars_with_modes (:1722-1738): Don't even bother
     * crawling the IR if we don't have any variables. */
    if !(0..sh.num_vars()).any(|v| sh.var(VarId(v)).mode == mode::FUNCTION_TEMP) {
        return Ok(sh.progress(false, metadata::NONE));
    }
    let n = sh.num_vars() as usize;
    let mut map = AVec::with_capacity(sh.arena, n).map_err(|_| MaliError::OutOfScratch)?;
    for _ in 0..n {
        map.push(sh.arena, VecUsage::default()).map_err(|_| MaliError::OutOfScratch)?;
    }
    let mut u = Usages {
        map,
        var_copies: AVec::new(),
        level_copies: AVec::new(),
        range_ht: super::range_analysis::RangeHt::new(),
    };
    let r = shrink_vec_array_vars_impl(sh, &mut u, modes);
    let Usages { map, var_copies, level_copies, range_ht } = u;
    range_ht.release(sh);
    level_copies.release(sh.arena);
    var_copies.release(sh.arena);
    map.release(sh.arena);
    r
}

fn shrink_vec_array_vars_impl<'a>(sh: &mut Shader<'_, 'a>, u: &mut Usages<'a>, modes: u32) -> R<bool> {
    find_used_components_impl(sh, u, modes)?;
    let locals_shrunk = shrink_vec_var_list(sh, u)?;
    if locals_shrunk {
        shrink_vec_var_access_impl(sh, u, modes)?;
        Ok(sh.progress(true, metadata::CONTROL_FLOW))
    } else {
        Ok(sh.progress(false, metadata::NONE))
    }
}
