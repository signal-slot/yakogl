// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_split_vars.c (MIT; holder
// from that file's header). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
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
/// a matrix's column.
fn array_element(t: Type) -> Type {
    if t.array != 0 || t.unsized_array {
        t.without_array()
    } else {
        Type::vec(t.base, t.vec)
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
