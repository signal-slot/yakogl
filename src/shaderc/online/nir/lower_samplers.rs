// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2005-2007 Brian Paul
// SPDX-FileCopyrightText: 2008 VMware, Inc.
// SPDX-FileCopyrightText: 2014, 2018 Intel Corporation
// SPDX-FileCopyrightText: 2017 Advanced Micro Devices, Inc.
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_lower_samplers.c
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_lower_samplers_as_deref.c
// Upstream: Mesa 26.2.1 src/compiler/glsl/gl_nir_link_uniforms.c (the samplers' opaque indices)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_samplers.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_deref.c (nir_remove_dead_derefs)
// Upstream-Copyright: Copyright (C) 2005-2007 Brian Paul, Copyright (C) 2008 VMware, Inc.,
//    Copyright (C) 2014 Intel Corporation (gl_nir_lower_samplers.c,
//    gl_nir_lower_samplers_as_deref.c, nir_lower_samplers.c)
// Upstream-Copyright: Copyright (C) 2017 Advanced Micro Devices, Inc.
//    (gl_nir_lower_samplers_as_deref.c)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (gl_nir_link_uniforms.c, nir_deref.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `gl_nir_lower_samplers`, the state tracker's `st_nir_lower_samplers`
//! for a driver without `nir_samplers_as_deref` (st_glsl_to_nir.cpp:
//! 669-686; panfrost leaves the cap unset): a texture instruction's
//! texture and sampler derefs become its `texture_index` and
//! `sampler_index`, the sampler uniform's unit in the stage.
//!
//! The unit is the link's: `gl_nir_link_uniforms` gives each sampler
//! uniform of a stage the next indices of that stage, in the order of the
//! stage's uniform variables, as many as its array has elements
//! (`update_uniforms_shader_info` with `get_next_index`,
//! gl_nir_link_uniforms.c:798-829, :863-925, the stage loop :1700-1720),
//! after `update_array_sizes` shrank the arrays: [`opaque_indices`].
//!
//! Then the pass is two (gl_nir_lower_samplers.c:30-39):
//! `gl_nir_lower_samplers_as_deref` (gl_nir_lower_samplers_as_deref.c:
//! 333-377) looks up each variable's binding and rewrites the two deref
//! sources to the same derefs, and on progress
//! removes the derefs nothing uses (`nir_remove_dead_derefs`,
//! nir_deref.c:384-410); `nir_lower_samplers` (nir_lower_samplers.c:
//! 27-149) adds a constant array index to the binding and removes the
//! deref sources.
//!
//! A sampler in a structure is not a variable of its own in Mesa until
//! `gl_nir_lower_samplers_as_deref` splits it out (`lower_deref`,
//! :144-230): a new variable `lower@<path>` of the member's type, an array
//! over the structure arrays around it ([`SPLIT_PREFIX`],
//! [`member_path_eq`]), whose binding is the opaque index the link gave the
//! member. The translation makes that variable directly (from_ir/tex.rs
//! `struct_samplers`), all of a structure's at its first look-up and in
//! the order of the fields, which is the order `get_next_index` gives them
//! their indices in; [`opaque_indices`] then numbers them as any sampler,
//! or, in an array of structures or a structure that holds values too, as
//! the structure's, which is a variable beside them ([`holder_of`]).
//!
//! Refused by name: a sampler array read at a run-time index (the
//! `texture_offset` and `sampler_offset` sources), and a sampler the link
//! gave no index.

use super::nir_builder::{instructions_pass, src_as_const};
use super::{metadata, DerefType, InstrId, Kind, PassError, Shader, TexSrcType, VarId};

type R<T> = Result<T, PassError>;

const PASS: &str = "gl_nir_lower_samplers";

/// The most sampler uniforms of one stage here (`MAX_SAMPLERS`,
/// config.h: 32).
pub const MAX_SAMPLERS: usize = 32;

/// The `opaque[stage].index` `gl_nir_link_uniforms` gives each sampler
/// uniform of a stage.
#[derive(Clone, Copy, Debug)]
pub struct Bindings {
    pub vars: [VarId; MAX_SAMPLERS],
    pub index: [u32; MAX_SAMPLERS],
    pub n: usize,
    /// The variables that number the samplers of a structure the stage
    /// does not read, with the first index of each: a structure uniform
    /// kept whole (all its samplers, read or not), or a split variable the
    /// dead-variable pass removed ([`reserves_indices`]).
    /// [`Bindings::unread_binding`] reads them.
    pub reserved: [(VarId, u32); MAX_SAMPLERS],
    pub nreserved: usize,
}

impl Bindings {
    pub const NONE: Bindings = Bindings {
        vars: [VarId(u32::MAX); MAX_SAMPLERS],
        index: [0; MAX_SAMPLERS],
        n: 0,
        reserved: [(VarId(u32::MAX), 0); MAX_SAMPLERS],
        nreserved: 0,
    };

    /// The index of the sampler uniform `v`.
    pub fn of(&self, v: VarId) -> Option<u32> {
        self.vars[..self.n].iter().position(|&x| x == v).map(|k| self.index[k])
    }

    fn reserve(&mut self, v: VarId, first: u32) -> R<()> {
        if self.nreserved == MAX_SAMPLERS {
            return Err(PassError::Refused { pass: "gl_nir_link_uniforms", shape: "more than 32 sampler uniforms" });
        }
        self.reserved[self.nreserved] = (v, first);
        self.nreserved += 1;
        Ok(())
    }

    /// The front end's binding (of `rows`, [`member_binding`]) of the
    /// sampler of a structure at descriptor index `i`, which the stage may
    /// not read: Mesa's `opaque[stage].index` of that member's element is
    /// `i` (`get_next_index`), so `SamplerUnits[i]` is its unit.
    pub fn unread_binding(
        &self,
        sh: &Shader,
        rows: &[crate::shaderc::online::ir::UniformDecl<'_>],
        i: u32,
    ) -> Option<u8> {
        self.reserved[..self.nreserved].iter().find_map(|&(v, first)| {
            let var = sh.var(v);
            let k = i.checked_sub(first)?;
            if !var.ty.holds_struct() {
                let path = var.name.strip_prefix(SPLIT_PREFIX)?;
                return if k < var.ty.array.max(1) { member_binding(rows, path, k as usize) } else { None };
            }
            let mut at = 0;
            let mut found = None;
            struct_sampler_walk(sh, var.ty, var.ty.array.max(1), &mut |path, n| {
                if k >= at + n {
                    at += n;
                    return false;
                }
                let mut buf = [""; MAX_FIELD_DEPTH + 1];
                buf[0] = var.name;
                let mut len = 1;
                for (b, f) in buf[1..].iter_mut().zip(path) {
                    *b = f;
                    len += 1;
                }
                let same = |row: &str| {
                    let bytes = buf[..len].iter().enumerate().flat_map(|(j, f)| {
                        let dot: &[u8] = if j == 0 { b"" } else { b"." };
                        dot.iter().chain(f.as_bytes()).copied()
                    });
                    path_bytes(row).eq(bytes)
                };
                found = element_binding(rows, &same, (k - at) as usize);
                true
            });
            found
        })
    }
}

/// The sampler uniforms' indices of the stage `sh`, as
/// `gl_nir_link_uniforms` gives them (the module's text): its uniform
/// variables in list order (`nir_foreach_gl_uniform_variable`), each
/// sampler the next index, an array as many as its elements.
///
/// A uniform of a structure type (or an array of one) takes the indices
/// of the samplers in it first (`get_next_index`, :797-829, as the type is
/// walked field by field). One the translation made whole with no sampler
/// in it takes none; one whose fields are only those a print names
/// ([`super::StructEntry`]) may hold samplers, so a sampler after it is
/// refused. So is a
/// sampler array `update_array_sizes` left no element (an unsized
/// array).
///
/// A structure the translation made whole that holds samplers beside its
/// values (from_ir/struct_uniforms.rs keeps the sampler fields in its
/// type, as Mesa's) takes as many indices as it has samplers, where it
/// stands ([`struct_sampler_count`]); its split variables `lower@<path>`
/// (from_ir/tex.rs, made after it) take the index of their member in it
/// ([`struct_sampler_index`]), not the next ones. An array of such
/// structures (`uniform S s[2]`) is numbered at the size
/// `update_array_sizes` left it: each sampler member takes one index per
/// element, and the split variable `lower@s.m`, an array over the
/// structures (link_uniforms.rs resizes it with them), starts at its
/// member's first. A member inside nested arrays (`s[2].t[3].m[2]`) takes
/// the product of them all, the innermost running fastest, which is the
/// split variable's element order (from_ir/tex.rs `member_of`).
///
/// The structure takes its indices where its split variables stand: they
/// are made in the source's order among the samplers
/// (from_ir/tex.rs `declare_samplers`), the structure itself among the
/// block's uniforms. One no split variable was made of (the stage looks
/// up none of its samplers) takes them where it stands.
///
/// The split variables of a structure of samplers only are numbered in
/// list order, as any sampler; one the dead-variable pass removed while a
/// split variable of the same structure is read keeps its indices, with
/// no binding of its own ([`reserves_indices`]): Mesa numbers a live
/// structure's unread samplers too.
pub fn opaque_indices(sh: &Shader) -> R<Bindings> {
    let refused = |shape| Err(PassError::Refused { pass: "gl_nir_link_uniforms", shape });
    let mut b = Bindings::NONE;
    let mut next = 0u32;
    let mut after_struct = false;
    for v in (0..sh.num_vars()).map(VarId) {
        let var = sh.var(v);
        if !matches!(var.mode, 0 | super::mode::UNIFORM) {
            continue;
        }
        /* the structure kept whole `v` is, or was split out of */
        let holder = if var.mode == super::mode::UNIFORM && var.ty.holds_struct() {
            /* numbered at its first split variable, read or not */
            if (0..sh.num_vars()).any(|x| split_root(sh.var(VarId(x)).name) == Some(var.name)) {
                continue;
            }
            Some(v)
        } else {
            split_root(var.name).and_then(|root| holder_of(sh, root))
        };
        if let Some(h) = holder {
            let ty = sh.var(h).ty;
            let first = match b.reserved[..b.nreserved].iter().find(|x| x.0 == h) {
                Some(&(_, first)) => first,
                None => {
                    /* an array of structures: each sampler member reserves
                     * an index for every element at its first meeting
                     * (get_next_index, :806-818), of the size
                     * update_array_sizes left it (it ran before, link.rs
                     * `link_uniforms_sizes`) */
                    if ty.is_unsized_array() {
                        return refused("a uniform of an unsized array of structures");
                    }
                    let first = next;
                    match struct_sampler_count(sh, ty) {
                        Some(0) => {}
                        Some(n) => {
                            b.reserve(h, first)?;
                            next += n;
                        }
                        None if h == v => after_struct = true,
                        None => {
                            return refused(
                                "a split sampler variable of a structure uniform whose samplers are not known",
                            )
                        }
                    }
                    first
                }
            };
            if h == v || var.mode == 0 {
                continue;
            }
            let Some((at, _)) = split_member(sh, h, var.name) else {
                return refused("a split sampler variable of no sampler member of its structure");
            };
            if b.n == MAX_SAMPLERS {
                return refused("more than 32 sampler uniforms");
            }
            b.vars[b.n] = v;
            b.index[b.n] = first + at;
            b.n += 1;
            continue;
        }
        if var.mode == 0 {
            /* an unread sampler of a structure one of whose samplers is
             * read: Mesa's variable is the whole structure, live, and
             * get_next_index numbers all its samplers */
            if reserves_indices(sh, v) {
                b.reserve(v, next)?;
                next += var.ty.array.max(1);
            }
            continue;
        }
        if !matches!(var.ty.base, super::BaseType::Sampler(_)) {
            continue;
        }
        if after_struct {
            return Err(PassError::Refused {
                pass: "gl_nir_link_uniforms",
                shape: "a sampler uniform after a uniform of a structure type (the samplers in it are not known)",
            });
        }
        if var.ty.is_unsized_array() {
            return Err(PassError::Refused {
                pass: "gl_nir_link_uniforms",
                shape: "a sampler uniform of an unsized array type",
            });
        }
        if b.n == MAX_SAMPLERS {
            return Err(PassError::Refused { pass: "gl_nir_link_uniforms", shape: "more than 32 sampler uniforms" });
        }
        b.vars[b.n] = v;
        b.index[b.n] = next;
        b.n += 1;
        next += var.ty.array.max(1);
    }
    Ok(b)
}

/// The structure uniform a split variable `lower@<root>.<path>` was split
/// out of: `<root>`.
pub fn split_root(name: &str) -> Option<&str> {
    let path = name.strip_prefix(SPLIT_PREFIX)?;
    path.find(['.', '[']).map(|i| &path[..i])
}

/// The structure uniform `root` the stage keeps whole
/// (from_ir/struct_uniforms.rs, from_ir/tex.rs `struct_samplers`), whose
/// split sampler variables take their indices and sizes from it.
pub fn holder_of(sh: &Shader, root: &str) -> Option<VarId> {
    (0..sh.num_vars()).map(VarId).find(|&x| {
        let x = sh.var(x);
        x.mode == super::mode::UNIFORM && x.ty.holds_struct() && x.name == root
    })
}

/// The first index, and the count of indices, of the member the split
/// variable `name` was split out of the structure uniform `holder` for,
/// within the structure's ([`struct_sampler_index`]).
pub fn split_member(sh: &Shader, holder: VarId, name: &str) -> Option<(u32, u32)> {
    let h = sh.var(holder);
    let path = name.strip_prefix(SPLIT_PREFIX)?.strip_prefix(h.name)?.strip_prefix('.')?;
    struct_sampler_index(sh, h.ty, path)
}

/// Whether the variable `v`, which the dead-variable pass removed (mode
/// 0), still takes its indices in [`opaque_indices`]: a split sampler
/// variable (from_ir/tex.rs `struct_samplers` makes all of a structure's
/// together, in the order of its fields), not of a structure the
/// translation keeps whole ([`holder_of`], which numbers its own), while
/// another split variable of the same structure is still a uniform. Only a
/// structure that is no array gets here: an array of structures is kept
/// whole while a sampler of it is read (remove_dead_variables.rs). Mesa
/// splits only after the link:
/// until then the variable is the whole structure, live while any of its
/// members is read, and `get_next_index` (gl_nir_link_uniforms.c:797-829)
/// gives every sampler in it its indices, read or not.
fn reserves_indices(sh: &Shader, v: VarId) -> bool {
    let Some(root) = split_root(sh.var(v).name) else { return false };
    (0..sh.num_vars()).map(VarId).any(|x| {
        x != v
            && sh.var(x).mode == super::mode::UNIFORM
            && matches!(sh.var(x).ty.base, super::BaseType::Sampler(_))
            && split_root(sh.var(x).name) == Some(root)
    })
}

/// The indices `get_next_index` (:797-829) gives the samplers of a
/// uniform of the structure type `ty`, or of an array of it: each sampler
/// member, at its first meeting in the walk field by field (element 0 of
/// an array of structures), reserves one index for every element of the
/// arrays around it, the uniform's own included, and of its own. None when the samplers
/// are not known: a structure the shader has not made whole
/// ([`Shader::struct_complete`], from_ir/struct_uniforms.rs makes its
/// structure uniforms so) names only the fields a print's deref reaches,
/// and an unnamed one may be a sampler.
pub fn struct_sampler_count(sh: &Shader, ty: super::Type) -> Option<u32> {
    let mut n = 0;
    struct_sampler_walk(sh, ty, ty.array.max(1), &mut |_, k| {
        n += k;
        false
    })?;
    Some(n)
}

/// The index within the structure type `ty` or an array of it (as
/// [`struct_sampler_count`] numbers them) of its sampler member at `path`,
/// the field names of the split variable's name after the structure's
/// (`m2.m1`), element 0's, and the member's count of indices; None when no
/// sampler member is there.
fn struct_sampler_index(sh: &Shader, ty: super::Type, path: &str) -> Option<(u32, u32)> {
    let mut at = 0;
    let mut found = None;
    struct_sampler_walk(sh, ty, ty.array.max(1), &mut |p, k| {
        if p.eq(path.split('.')) {
            found = Some((at, k));
            return true;
        }
        at += k;
        false
    })?;
    found
}

/// The most fields deep [`struct_sampler_walk`] follows (from_ir bounds a
/// structure uniform's nesting at 18).
const MAX_FIELD_DEPTH: usize = 20;

/// The sampler members of the structure type `ty`'s fields in order,
/// depth first: `f` sees each member's path (an iterator of field names)
/// and its count of indices (`outer` times its own array); true from `f`
/// stops the walk. None: a structure not made whole, or nested too deep.
fn struct_sampler_walk(
    sh: &Shader,
    ty: super::Type,
    outer: u32,
    f: &mut dyn FnMut(&mut dyn Iterator<Item = &str>, u32) -> bool,
) -> Option<bool> {
    let mut path = [""; MAX_FIELD_DEPTH];
    walk(sh, ty, outer, &mut path, 0, f)
}

fn walk<'s>(
    sh: &'s Shader,
    ty: super::Type,
    outer: u32,
    path: &mut [&'s str; MAX_FIELD_DEPTH],
    depth: usize,
    f: &mut dyn FnMut(&mut dyn Iterator<Item = &str>, u32) -> bool,
) -> Option<bool> {
    let super::BaseType::Struct(s) = ty.base else { return Some(false) };
    if !sh.struct_is_whole(s) || depth == MAX_FIELD_DEPTH {
        return None;
    }
    let mut k = 0;
    while let Some((name, field)) = sh.struct_field(s, k) {
        k += 1;
        path[depth] = name;
        let n = outer * field.array.max(1);
        if matches!(field.base, super::BaseType::Sampler(_)) {
            if f(&mut path[..=depth].iter().copied(), n) {
                return Some(true);
            }
        } else if field.holds_struct() && walk(sh, field, n, path, depth + 1, f)? {
            return Some(true);
        }
    }
    Some(false)
}

/// The prefix of the variable `gl_nir_lower_samplers_as_deref` makes for
/// a sampler in a structure (`lower_deref`, :158-165: `lower@`, then the
/// members' names from `remove_struct_derefs_prep`).
pub const SPLIT_PREFIX: &str = "lower@";

/// The bytes of the path `remove_struct_derefs_prep` (:85-118) builds for
/// the front end's sampler row `row` (reflect.rs `push_struct_members`:
/// `u[1].s.m`): the names of the members, without the element of an array
/// of structures (it stays an array deref of the new variable, :217-227).
/// An element right before a `.` is such an element; a sampler array's own
/// row has none (`u.m`, its elements are the row's).
fn path_bytes(row: &str) -> impl Iterator<Item = u8> + '_ {
    let b = row.as_bytes();
    let mut i = 0;
    core::iter::from_fn(move || loop {
        let c = *b.get(i)?;
        if c == b'[' {
            if let Some(close) = b[i..].iter().position(|&x| x == b']') {
                if b.get(i + close + 1) == Some(&b'.') {
                    i += close + 1;
                    continue;
                }
            }
        }
        i += 1;
        return Some(c);
    })
}

/// Whether the front end's rows `a` and `b` are members of one split
/// variable ([`path_bytes`]).
pub fn same_member(a: &str, b: &str) -> bool {
    path_bytes(a).eq(path_bytes(b))
}

/// Whether the front end's row `row` is a member of the split variable of
/// path `path` (its name without [`SPLIT_PREFIX`]).
pub fn member_path_eq(row: &str, path: &str) -> bool {
    path_bytes(row).eq(path.bytes())
}

/// The path of the row `row` ([`path_bytes`]) after `prefix`, in the arena.
pub fn member_name<'a>(
    a: &crate::shaderc::online::arena::Arena<'a>,
    prefix: &str,
    row: &str,
) -> Result<&'a str, crate::shaderc::online::arena::ArenaError> {
    let n = prefix.len() + path_bytes(row).count();
    let buf = a.alloc_filled::<u8>(n, 0)?;
    for (d, c) in buf.iter_mut().zip(prefix.bytes().chain(path_bytes(row))) {
        *d = c;
    }
    /* the bytes of two `str`s, cut only at ASCII brackets */
    Ok(core::str::from_utf8(buf).unwrap_or(""))
}

/// The binding of element `e` of the split variable of path `path`: the
/// front end's sampler rows of that path, in their order (an array of
/// structures' element k is its k-th row, of nested ones the innermost
/// running fastest), each as many elements as its array has.
pub fn member_binding(rows: &[crate::shaderc::online::ir::UniformDecl<'_>], path: &str, e: usize) -> Option<u8> {
    element_binding(rows, &|row| member_path_eq(row, path), e)
}

/// [`member_binding`] of the rows whose name `same` takes.
fn element_binding(
    rows: &[crate::shaderc::online::ir::UniformDecl<'_>],
    same: &dyn Fn(&str) -> bool,
    e: usize,
) -> Option<u8> {
    let mut e = e;
    for r in rows
        .iter()
        .filter(|r| r.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK && r.name.contains('.') && same(r.name))
    {
        let n = usize::from(r.array_len.max(1));
        if e < n {
            return u8::try_from(usize::from(r.binding) + e).ok();
        }
        e -= n;
    }
    None
}

/// `nir_deref_instr_remove_if_unused` (nir_deref.c:107-122): the deref
/// and then each parent go while nothing uses them.
fn remove_if_unused(sh: &mut Shader, i: InstrId) -> bool {
    let mut progress = false;
    let mut d = i;
    loop {
        if !sh.def_is_unused(sh.instr(d).def) {
            break;
        }
        let parent = match sh.instr(d).kind {
            Kind::Deref(dr) if dr.deref_type != DerefType::Var => Some(sh.def_instr(sh.src_def(sh.instr_src(d, 0)))),
            _ => None,
        };
        sh.instr_remove(d);
        progress = true;
        match parent {
            Some(p) => d = p,
            None => break,
        }
    }
    progress
}

/// `nir_remove_dead_derefs` (nir_deref.c:384-410).
fn remove_dead_derefs(sh: &mut Shader) -> bool {
    let progress = instructions_pass::<PassError>(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        Ok(matches!(sh.instr(i).kind, Kind::Deref(_)) && remove_if_unused(sh, i))
    });
    progress.unwrap_or(false)
}

/// The variable at the root of the deref chain `d`, and the deref right
/// under it when that is an array element's.
fn chain(sh: &Shader, d: InstrId) -> R<(VarId, Option<InstrId>)> {
    let mut at = d;
    let mut under = None;
    loop {
        let Kind::Deref(dr) = sh.instr(at).kind else {
            return Err(PassError::Refused { pass: PASS, shape: "a texture source that is no deref" });
        };
        match dr.deref_type {
            DerefType::Var => return Ok((dr.var, under)),
            DerefType::Array if under.is_none() => {
                under = Some(at);
                at = sh.def_instr(sh.src_def(sh.instr_src(at, 0)));
            }
            _ => {
                return Err(PassError::Refused {
                    pass: PASS,
                    shape: "a sampler deref other than a variable or its element",
                })
            }
        }
    }
}

/// `lower_tex_src_to_offset` (nir_lower_samplers.c:28-111) for a constant
/// index: the binding plus the element (clamped to the last one), and
/// the source goes.
fn lower_tex_src_to_offset(sh: &mut Shader, i: InstrId, n: u32, k: u32, bindings: &Bindings) -> R<()> {
    let s = sh.instr_src(i, k);
    let is_sampler = sh.src(s).tex_src_type == TexSrcType::SamplerDeref;
    /* `check` made sure of the chain, the index and the binding */
    let (var, element) = chain(sh, sh.def_instr(sh.src_def(s)))?;
    let mut base_index = 0u32;
    if let Some(index) = element.and_then(|e| src_as_const(sh, sh.instr_src(e, 1))) {
        let size = sh.var(var).ty.array;
        base_index = if (index as u32) < size { index as u32 } else { size - 1 };
    }
    base_index += bindings.of(var).unwrap_or(0);
    sh.tex_remove_src(i, k);
    let tex = sh.tex_mut(n);
    if is_sampler {
        tex.sampler_index = base_index;
    } else {
        tex.texture_index = base_index;
    }
    Ok(())
}

/// The refusals, before any change: each deref source reaches a sampler
/// uniform the link indexed, directly or by a constant element.
fn check(sh: &Shader, bindings: &Bindings) -> R<()> {
    let mut b = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            if !matches!(sh.instr(i).kind, Kind::Tex(_)) {
                continue;
            }
            for s in sh.instr_srcs(i) {
                if !matches!(sh.src(s).tex_src_type, TexSrcType::TextureDeref | TexSrcType::SamplerDeref) {
                    continue;
                }
                let (var, element) = chain(sh, sh.def_instr(sh.src_def(s)))?;
                if sh.var(var).mode != super::mode::UNIFORM || bindings.of(var).is_none() {
                    return Err(PassError::Refused { pass: PASS, shape: "a sampler the link gave no index" });
                }
                if element.is_some_and(|e| src_as_const(sh, sh.instr_src(e, 1)).is_none()) {
                    return Err(PassError::Refused { pass: PASS, shape: "a sampler array read at a run-time index" });
                }
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

/// `gl_nir_lower_samplers` (gl_nir_lower_samplers.c:30-39) with the
/// stage's sampler indices: true when a texture instruction was seen (the
/// `as_deref` pass reports every one as progress).
pub fn gl_nir_lower_samplers(sh: &mut Shader, bindings: &Bindings) -> R<bool> {
    check(sh, bindings)?;
    /* gl_nir_lower_samplers_as_deref: each deref source is rewritten to
     * its own deref (`lower_sampler`, :297-325, the fast path of
     * `lower_deref`, :197-201), the texture's first */
    let as_deref = instructions_pass::<PassError>(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        if !matches!(sh.instr(i).kind, Kind::Tex(_)) {
            return Ok(false);
        }
        for t in [TexSrcType::TextureDeref, TexSrcType::SamplerDeref] {
            if let Some(k) = sh.tex_src_index(i, t) {
                let s = sh.instr_src(i, k);
                let d = sh.src_def(s);
                sh.src_rewrite(s, d);
            }
        }
        Ok(true)
    })?;
    if as_deref {
        remove_dead_derefs(sh);
    }
    /* nir_lower_samplers (nir_lower_samplers.c:113-149) */
    let lowered = instructions_pass::<PassError>(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Kind::Tex(n) = sh.instr(i).kind else { return Ok(false) };
        let texture = sh.tex_src_index(i, TexSrcType::TextureDeref);
        if let Some(k) = texture {
            lower_tex_src_to_offset(sh, i, n, k, bindings)?;
        }
        let sampler = sh.tex_src_index(i, TexSrcType::SamplerDeref);
        if let Some(k) = sampler {
            lower_tex_src_to_offset(sh, i, n, k, bindings)?;
        }
        Ok(texture.is_some() || sampler.is_some())
    })?;
    Ok(as_deref || lowered)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::*;

    fn lower(sh: &mut Shader) -> R<bool> {
        let b = opaque_indices(sh)?;
        gl_nir_lower_samplers(sh, &b)
    }

    /// A sampler after a uniform of a structure type is refused: the
    /// structure's samplers take their units first, and its fields are
    /// only those a print names. Before it, a sampler takes its unit.
    #[test]
    fn a_sampler_after_a_structure_is_refused() {
        let indices = |decls: &str| {
            let t: &'static str = std::boxed::Box::leak(
                std::format!(
                    "{decls}impl main {{\n    block b0:  // preds:\n               // succs: b1\n    block b1:\n}}\n"
                )
                .into_boxed_str(),
            );
            super::super::parse::run(Stage::Fragment, t, &mut |sh| opaque_indices(sh).map(|b| b.n == 1))
        };
        let s = "decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)\n";
        let st = "decl_var uniform INTERP_MODE_NONE none structType u_var (~0, 0, 0)\n";
        assert_eq!(indices(&std::format!("{s}{st}")), Ok(true));
        assert_eq!(
            indices(&std::format!("{st}{s}")),
            Err(PassError::Refused {
                pass: "gl_nir_link_uniforms",
                shape: "a sampler uniform after a uniform of a structure type (the samplers in it are not known)",
            })
        );
    }

    /// Two samplers take units 0 and 1 in declaration order; the deref
    /// sources go and the derefs stay for nir_opt_dce. texmore_2
    /// (fragment), Mesa's print before and after gl_nir_lower_samplers.
    #[test]
    fn two_samplers_take_their_units() {
        check(Stage::Fragment, TWO_BEFORE, Some(TWO_AFTER), &mut lower);
    }

    /// An element of a sampler array at a constant index: the array's
    /// first unit plus the index; the uniform's dead deref left by the
    /// uniform lowering goes (`nir_remove_dead_derefs`).
    /// fstex_cubeno_texarrayelement_bias (fragment), Mesa's print before
    /// and after gl_nir_lower_samplers.
    #[test]
    fn an_array_element_adds_its_index() {
        check(Stage::Fragment, ARRAY_BEFORE, Some(ARRAY_AFTER), &mut lower);
    }

    const TWO_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex0 (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none lowp sampler2D u_tex1 (1, 0, 0)
impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    16     %2 = load_const (0x3c00 = 1.000000)
    32     %3 = deref_var &u_tex0 (uniform lowp sampler2D)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %7 = mov %6.x
    32     %8 = mov %6.y
    32x2   %9 = vec2 %7, %8
    16x4  %10 = (float16)tex %3 (texture_deref), %3 (sampler_deref), %9 (coord), 2D
    16x3  %11 = fmul %10.xyz, %0 (0.500000).xxx
    32    %12 = deref_var &u_tex1 (uniform lowp sampler2D)
    16x4  %13 = (float16)tex %12 (texture_deref), %12 (sampler_deref), %9 (coord), 2D
    16x3  %14 = fmul %13.xyz, %1 (0.250000).xxx
    16x3  %15 = fadd %11, %14
    16x4  %16 = vec4 %15.x, %15.y, %15.z, %2 (0x3c00)
    32x4  %17 = f2f32 %16
                @store_output (%17, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
    const TWO_AFTER: &str = r"impl main {
    block b0:   // preds:
    16     %0 = load_const (0x3800 = 0.500000)
    16     %1 = load_const (0x3400 = 0.250000)
    16     %2 = load_const (0x3c00 = 1.000000)
    32     %3 = deref_var &u_tex0 (uniform lowp sampler2D)
    32     %4 = load_const (0x00000000)
    32x2   %5 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %6 = @load_interpolated_input (%5, %4 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %7 = mov %6.x
    32     %8 = mov %6.y
    32x2   %9 = vec2 %7, %8
    16x4  %10 = (float16)tex %9 (coord), 0 (texture), 0 (sampler), 2D
    16x3  %11 = fmul %10.xyz, %0 (0.500000).xxx
    32    %12 = deref_var &u_tex1 (uniform lowp sampler2D)
    16x4  %13 = (float16)tex %9 (coord), 1 (texture), 1 (sampler), 2D
    16x3  %14 = fmul %13.xyz, %1 (0.250000).xxx
    16x3  %15 = fadd %11, %14
    16x4  %16 = vec4 %15.x, %15.y, %15.z, %2 (0x3c00)
    32x4  %17 = f2f32 %16
                @store_output (%17, %4 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
    const ARRAY_BEFORE: &str = r"decl_var uniform INTERP_MODE_NONE none lowp samplerCube[2] sa (0, 0, 0)
decl_var uniform INTERP_MODE_NONE none mediump float16_t u (1, 0, 0)
decl_var ubo INTERP_MODE_NONE none vec4[1] uniform_0 (0, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    16     %1 = load_const (0x3c00 = 1.000000)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32x2   %7 = vec2 %5, %6
    16x2   %8 = f2fmp %7
    32     %9 = deref_var &sa (uniform lowp samplerCube[2])
    32    %10 = deref_array &(*%9)[1] (uniform lowp samplerCube)  // &sa[1]
    16x3  %11 = vec3 %8.x, %8.y, %1 (0x3c00)
    32x3  %12 = f2f32 %11
    32    %13 = deref_var &u (uniform mediump float16_t)
    32    %14 = load_const (0x00000000)
    32    %15 = load_const (0x00000000 = 0.000000)
    32    %16 = load_const (0x00000002)
    32    %17 = ishl %14 (0x0), %16 (0x2)
    16    %18 = @load_ubo (%15 (0x0), %17) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %19 = f2f32 %18
    16x4  %20 = (float16)txb %10 (texture_deref), %10 (sampler_deref), %12 (coord), %19 (bias), Cube
    32x4  %21 = f2f32 %20
                @store_output (%21, %2 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
    const ARRAY_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000001 = 0.000000)
    16     %1 = load_const (0x3c00 = 1.000000)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32x2   %4 = @load_interpolated_input (%3, %2 (0x0)) (base=0, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump)
    32     %5 = mov %4.x
    32     %6 = mov %4.y
    32x2   %7 = vec2 %5, %6
    16x2   %8 = f2fmp %7
    32     %9 = deref_var &sa (uniform lowp samplerCube[2])
    32    %10 = deref_array &(*%9)[1] (uniform lowp samplerCube)  // &sa[1]
    16x3  %11 = vec3 %8.x, %8.y, %1 (0x3c00)
    32x3  %12 = f2f32 %11
    32    %13 = load_const (0x00000000)
    32    %14 = load_const (0x00000000 = 0.000000)
    32    %15 = load_const (0x00000002)
    32    %16 = ishl %13 (0x0), %15 (0x2)
    16    %17 = @load_ubo (%14 (0x0), %16) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32    %18 = f2f32 %17
    16x4  %19 = (float16)txb %12 (coord), %18 (bias), 1 (texture), 1 (sampler), Cube
    32x4  %20 = f2f32 %19
                @store_output (%20, %2 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_COLOR slots=1 mediump, xfb())  // gl_FragColor
                // succs: b1
    block b1:
}
";
}
