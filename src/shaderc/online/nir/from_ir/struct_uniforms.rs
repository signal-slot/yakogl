// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Structure uniforms (`uniform S s;`, `uniform S s[2];`, a member that is
//! a structure or an array of them), as glsl_to_nir makes them: one
//! variable of the structure's type for the whole declaration
//! (`nir_visitor::visit(ir_variable *)`, glsl_to_nir.cpp:442-447), and a
//! read of a member its dereference chain from that variable
//! (`deref_var`, then `deref_struct` of each field and `deref_array` of
//! each element, glsl_to_nir.cpp:2878-2929) and a `load_deref`.
//!
//! The front end's table has no row of the structure: it has one row per
//! leaf member, named by its GL name (`s.a`, `s[1].b.c`, `s.m2` for an
//! array member; reflect.rs `push_struct_members`), in declaration order,
//! depth first. The variable's type is made from those rows
//! ([`Tx::member_type`]): a field per distinct name after a `.`, in the
//! order the rows first name it, an array of structures as long as the
//! rows' largest index (element 0's rows give its type), a leaf of its
//! row's GL type. A structure type is named by its path (`s`, `s.b`): the
//! IR keeps no GLSL type name, and nothing after the print reads one.
//!
//! The layout is Mesa's packed uniforms, made by `nir_lower_io`
//! (io_link.rs `lower_uniforms`, io_offset.rs `io_offset`): each leaf's
//! dwords after the fields before it (`glsl_count_dword_slots`,
//! st_glsl_to_nir.cpp:689-692), the offset of a field
//! `nir_iadd_imm` of the fields before it (`get_io_offset`,
//! nir_lower_io.c:279-290). A structure is never 16-bit (`lower_variables_
//! visitor` lowers a uniform only when its type without arrays is a float,
//! lower_precision.cpp:1022-1031): a mediump member's read in a lowered
//! tree is converted where it is read (`f2fmp`, precision.rs
//! `narrow_read`), as any 32-bit variable's.
//!
//! A member's array read at a run-time index (`s.m2[i]`) is the chain to
//! the member and a `deref_array` by the index, made first (uniform_index.rs).
//!
//! A sampler member is a field of the type too, as in Mesa's (its row has
//! no word, `SHC_UNIFORM_NO_BLOCK`): it takes no dword
//! (`glsl_count_dword_slots`), lower_samplers.rs `opaque_indices` numbers
//! it in the structure's place as `get_next_index` does, and its look-ups
//! read tex.rs's split variable `lower@<path>`, never this one.
//!
//! Refused by name: a built-in structure other than `gl_DepthRange`
//! ([`DEPTH_RANGE`]), a leaf whose
//! row's type is no float, int or bool one, or no sampler2D or
//! samplerCube. A leaf member of an
//! element of an array of structures read at a run-time index (`s[i].a`,
//! which the front end makes a select among the elements' rows) is
//! aggregate_uniform.rs's.

/* the scope this code had in the one file: the parent's imports and items */
use super::super::{SampledType, SamplerDim, SamplerType};
use super::vars::{uniform_type, At};
use super::*;
use crate::shaderc::SHC_UNIFORM_NO_BLOCK;

/// The most links of a member's chain (lower.rs bounds a structure's
/// nesting at 16, an element and a column at most two more).
pub(super) const MAX_LINKS: usize = 20;

/// One link of a member's chain, as its name spells it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Link<'a> {
    /// `[k]`: an array's element (or a matrix's column).
    Elem(u32),
    /// `.f`: a structure's field.
    Field(&'a str),
}

/// The structure uniform a member row `name` is of: `s` of `s.a` and of
/// `s[1].b`. None for a row of a variable of its own (`u`, `a[0]`).
pub(super) fn struct_root(name: &str) -> Option<&str> {
    if !name.contains('.') {
        return None;
    }
    name.find(['.', '[']).map(|i| &name[..i])
}

/// The built-in structure uniform this file takes: `gl_DepthRange`
/// (`gl_DepthRangeParameters`, builtin_variables.cpp:1034). Panfrost sets
/// `PackedDriverUniformStorage`, so the state tracker does not lower the
/// built-in (`st_nir_lower_builtin` runs only without it,
/// st_glsl_to_nir.cpp:280-286): glsl_to_nir's variable of the structure
/// stays, its fields read as any structure uniform's. The front end gives
/// its three rows `gl_DepthRange.near`, `.far`, `.diff` after the
/// application's uniforms (reflect.rs `DEPTH_RANGE_MEMBERS`), where the
/// state tracker adds its state parameter (st_glsl_to_nir.cpp:249-270,
/// `_mesa_add_sized_state_reference` unpadded); io_link.rs
/// `lower_uniforms` places it there.
pub const DEPTH_RANGE: &str = "gl_DepthRange";

/// Whether row `name` is a member of a structure uniform this file takes:
/// the application's, or [`DEPTH_RANGE`]'s.
pub(super) fn is_struct_row(name: &str) -> bool {
    struct_root(name).is_some_and(|r| !r.starts_with("gl_") || r == DEPTH_RANGE)
}

/// Whether row `u` is the first of a structure uniform of the block (not
/// a built-in's but [`DEPTH_RANGE`]): where [`Tx::declare_uniforms`] makes
/// its variable.
pub(super) fn declares(m: &Module<'_>, u: usize) -> bool {
    let d = m.uniforms[u];
    let Some(root) = struct_root(d.name) else { return false };
    d.dword_off != SHC_UNIFORM_NO_BLOCK
        && is_struct_row(d.name)
        && m.uniforms.iter().position(|x| x.dword_off != SHC_UNIFORM_NO_BLOCK && under(x.name, root)) == Some(u)
}

/// Whether the row `name` is under the path `p`: `p` itself, or `p`
/// followed by a `.` or a `[`.
fn under(name: &str, p: &str) -> bool {
    name.starts_with(p) && matches!(name.as_bytes().get(p.len()), None | Some(b'.' | b'['))
}

/// The links of `rest`, the part of a row's name after a path.
pub(super) fn links<'a>(rest: &'a str, out: &mut [Link<'a>; MAX_LINKS]) -> Option<usize> {
    let mut n = 0;
    let mut r = rest;
    while !r.is_empty() {
        if n == MAX_LINKS {
            return None;
        }
        if let Some(t) = r.strip_prefix('[') {
            let e = t.find(']')?;
            out[n] = Link::Elem(t[..e].parse().ok()?);
            r = &t[e + 1..];
        } else {
            let t = r.strip_prefix('.')?;
            let e = t.find(['.', '[']).unwrap_or(t.len());
            out[n] = Link::Field(&t[..e]);
            r = &t[e..];
        }
        n += 1;
    }
    Some(n)
}

/// The paths (`p.f`, a prefix of a row's name) of the fields of the
/// structure at path `p`, in the declaration's order as far as the table
/// tells it: the fields the value rows name, in the order they first name
/// them, merged with those the sampler rows (`SHC_UNIFORM_NO_BLOCK`) name,
/// in theirs; a field named by both kinds stands where both orders put it,
/// and a field of samplers only before the next one of values. Both orders
/// are the declaration's (reflect.rs lists each kind depth first), so only
/// the places of the sampler-only fields among the value-only ones are
/// not known, which neither a word (a sampler takes none) nor an index
/// (values take none) depends on.
fn declared_order<'a>(m: &Module<'a>, p: &str, out: &mut [&'a str; 64]) -> Result<usize, PassError> {
    /* each kind's fields in the order its rows first name them */
    let names = |values: bool, list: &mut [&'a str; 64]| -> Result<usize, PassError> {
        let mut n = 0;
        for u in m.uniforms.iter().filter(|u| under(u.name, p) && (u.dword_off != SHC_UNIFORM_NO_BLOCK) == values) {
            let mut l = [Link::Elem(0); MAX_LINKS];
            let k = links(&u.name[p.len()..], &mut l).ok_or(shape("a structure uniform's row name"))?;
            let (true, Link::Field(f)) = (k > 0, l[0]) else {
                return Err(shape("a structure uniform's row name"));
            };
            let path = &u.name[..p.len() + 1 + f.len()];
            if list[..n].contains(&path) {
                continue;
            }
            if n == list.len() {
                return Err(shape("a structure uniform of more than 64 fields"));
            }
            list[n] = path;
            n += 1;
        }
        Ok(n)
    };
    let (mut v, mut s) = ([""; 64], [""; 64]);
    let (nv, ns) = (names(true, &mut v)?, names(false, &mut s)?);
    let (v, s) = (&v[..nv], &s[..ns]);
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < nv || j < ns {
        let next = if j < ns && !v.contains(&s[j]) {
            j += 1;
            s[j - 1]
        } else if i < nv && !s.contains(&v[i]) {
            i += 1;
            v[i - 1]
        } else if i < nv && j < ns && v[i] == s[j] {
            i += 1;
            j += 1;
            v[i - 1]
        } else {
            return Err(shape("a structure uniform whose value and sampler rows name its fields in two orders"));
        };
        if n == out.len() {
            return Err(shape("a structure uniform of more than 64 fields"));
        }
        out[n] = next;
        n += 1;
    }
    Ok(n)
}

/// The deepest type [`Tx::member_type`] follows.
const MAX_DEPTH: u32 = 18;

/// The index a member chain's element is read at: a constant, or a def
/// made before the chain (a run-time index, uniform_index.rs).
#[derive(Clone, Copy, Debug)]
pub(super) enum ElemIndex {
    Const(u16),
    Def(DefId),
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The NIR type of the path `p` of a structure uniform (a prefix of
    /// its rows' names): a leaf, an array of structures or a structure.
    fn member_type(&mut self, p: &'a str, depth: u32) -> Result<Type, PassError> {
        let m = self.m;
        if depth > MAX_DEPTH {
            return Err(shape("a structure uniform nested deeper than the front end's rows describe"));
        }
        let mut rows = m.uniforms.iter().filter(|u| under(u.name, p));
        let first = rows.next().ok_or(shape("a structure uniform's member of no row"))?;
        if first.dword_off == SHC_UNIFORM_NO_BLOCK && first.name.len() == p.len() {
            /* a sampler field, as Mesa's type has it: no word
             * (`glsl_count_dword_slots`), its indices `get_next_index`'s
             * (lower_samplers.rs `opaque_indices`) */
            let dim = match first.gl_type {
                super::tex::GL_SAMPLER_2D => SamplerDim::D2,
                super::tex::GL_SAMPLER_CUBE => SamplerDim::Cube,
                _ => return Err(shape("a structure uniform's sampler of a type other than sampler2D or samplerCube")),
            };
            let ty = BaseType::Sampler(SamplerType { dim, array: false, shadow: false, sampled: SampledType::Float });
            let array = if first.array_len > 1 { u32::from(first.array_len) } else { 0 };
            return Ok(Type { array, ..Type::vec(ty, 1) });
        }
        if first.name.len() == p.len() {
            let (_, vec, cols, base) = uniform_type(first.gl_type)
                .ok_or(shape("a structure uniform's member of a type other than float, int or bool"))?;
            let array = if first.array_len > 1 { u32::from(first.array_len) } else { 0 };
            return Ok(Type { base, vec, cols, unsized_array: false, array });
        }
        let next = first.name.as_bytes()[p.len()];
        if next == b'[' {
            /* an array of structures: element 0's rows come first */
            let elem0 = &first.name[..p.len() + 3];
            if !elem0.ends_with("[0]") {
                return Err(shape("a structure uniform's array whose first row is not element 0"));
            }
            let mut len = 0u32;
            for u in m.uniforms.iter().filter(|u| under(u.name, p)) {
                let mut l = [Link::Elem(0); MAX_LINKS];
                let n = links(&u.name[p.len()..], &mut l).ok_or(shape("a structure uniform's row name"))?;
                let (true, Link::Elem(k)) = (n > 0, l[0]) else {
                    return Err(shape("a structure uniform's row name"));
                };
                len = len.max(k + 1);
            }
            let e = self.member_type(elem0, depth + 1)?;
            if e.array != 0 {
                return Err(shape("an array of arrays (ES 3.10)"));
            }
            return Ok(Type { array: len, ..e });
        }
        /* a structure: its fields in the order the rows first name them.
         * The table lists a structure's sampler rows after all its value
         * rows (reflect.rs), each kind in the declaration's order, so the
         * two orders are merged ([`declared_order`]): the samplers'
         * indices follow it (lower_samplers.rs `opaque_indices`) */
        let mut paths = [""; 64];
        let n = declared_order(m, p, &mut paths)?;
        let mut fields: [(&'a str, Type); 64] = [("", Type::vec(BaseType::Float, 1)); 64];
        for (x, &path) in fields.iter_mut().zip(&paths[..n]) {
            *x = (&path[p.len() + 1..], self.member_type(path, depth + 1)?);
        }
        let id = self.b.sh.struct_create(p)?;
        for &(f, t) in &fields[..n] {
            self.b.sh.struct_field_add(id, f, t)?;
        }
        self.b.sh.struct_complete(id);
        Ok(Type::structure(id))
    }

    /// The variable of the structure uniform row `u` is a member of, made
    /// once, held at the structure's first row ([`Tx::declare_uniforms`]
    /// makes it in the order of the declarations).
    pub(super) fn struct_uniform_var(&mut self, u: usize) -> Result<VarId, PassError> {
        let m = self.m;
        let name = m.uniforms[u].name;
        let root = struct_root(name).ok_or(shape("a structure uniform's row name"))?;
        if !is_struct_row(name) {
            return Err(shape("a built-in structure uniform other than gl_DepthRange"));
        }
        /* held at its first row of the block ([`declares`]): a sampler
         * row's place holds its split variable (tex.rs `struct_samplers`) */
        let first = m
            .uniforms
            .iter()
            .position(|d| d.dword_off != SHC_UNIFORM_NO_BLOCK && under(d.name, root))
            .ok_or(shape("a structure uniform's row name"))?;
        if self.uniforms[first].is_none() {
            self.uniforms[first] = self.whole_struct_var(root)?;
        }
        Ok(self.uniforms[first])
    }

    /// The variable of the whole structure uniform `root` (a structure or
    /// an array of them), of the type its rows give.
    pub(super) fn whole_struct_var(&mut self, root: &'a str) -> Result<VarId, PassError> {
        let ty = self.member_type(root, 0)?;
        /* a structure has no precision (ast_to_hir.cpp
         * `select_gles_precision`) */
        Ok(self.b.sh.var_create(Var {
            mode: mode::UNIFORM,
            ty,
            precision: 0,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            driver_location: 0,
            name: root,
        })?)
    }

    /// The dereference of the row `u`'s member, at element `elem` of the
    /// row's own array and column `col` of its matrix: the chain's
    /// constant indices from the last to the first (glsl_to_nir.cpp
    /// :2916-2929 evaluates an array's index before the array; a run-time
    /// one is made by the caller before), then `deref_var` and the links.
    pub(super) fn member_deref(
        &mut self,
        u: usize,
        elem: Option<ElemIndex>,
        col: Option<u8>,
    ) -> Result<DefId, PassError> {
        let name = self.m.uniforms[u].name;
        let root = struct_root(name).ok_or(shape("a structure uniform's row name"))?;
        let mut l = [Link::Elem(0); MAX_LINKS];
        let mut n = links(&name[root.len()..], &mut l).ok_or(shape("a structure uniform's row name"))?;
        let mut dynamic = [None; MAX_LINKS];
        for (i, x) in [elem, col.map(|c| ElemIndex::Const(u16::from(c)))].into_iter().enumerate() {
            let Some(x) = x else { continue };
            if n == MAX_LINKS {
                return Err(shape("a structure uniform's row name"));
            }
            match x {
                ElemIndex::Const(k) => l[n] = Link::Elem(u32::from(k)),
                ElemIndex::Def(d) => {
                    debug_assert_eq!(i, 0);
                    l[n] = Link::Elem(0);
                    dynamic[n] = Some(d);
                }
            }
            n += 1;
        }
        let mut index = [DefId::NONE; MAX_LINKS];
        for i in (0..n).rev() {
            if let Link::Elem(k) = l[i] {
                index[i] = match dynamic[i] {
                    Some(d) => d,
                    None => self.index(k)?,
                };
            }
        }
        let var = self.struct_uniform_var(u)?;
        let mut d = self.b.deref_var(var)?;
        for i in 0..n {
            let x = match l[i] {
                Link::Elem(_) => self.b.sh.deref_array_create(d, index[i])?,
                Link::Field(f) => {
                    let ty = match self.b.sh.instr(self.b.sh.def_instr(d)).kind {
                        Kind::Deref(x) => x.ty,
                        _ => return Err(shape("a structure uniform's row name")),
                    };
                    let BaseType::Struct(s) = ty.base else { return Err(shape("a structure uniform's row name")) };
                    let f = self.b.sh.struct_field_index(s, f).ok_or(shape("a structure uniform's row name"))?;
                    self.b.sh.deref_struct_create(d, f)?
                }
            };
            self.b.insert(x)?;
            d = self.b.sh.instr(x).def;
        }
        Ok(d)
    }

    /// A read of the member row `u` at `at` (`comps` lanes, [`Tx::load`]'s
    /// `LoadUniform`): its chain and `load_deref` of the whole leaf or
    /// column, read through the lanes from `at.lane`.
    pub(super) fn struct_member_load(&mut self, u: usize, at: At, comps: u8) -> Result<Val, PassError> {
        let d = self.m.uniforms[u];
        let (_, rows, cols, _) = uniform_type(d.gl_type)
            .ok_or(shape("a structure uniform's member of a type other than float, int or bool"))?;
        if at.lane + comps > rows {
            return Err(shape("a uniform read across columns"));
        }
        let elem = (d.array_len > 1).then_some(ElemIndex::Const(at.elem));
        let col = (cols > 1).then_some(at.col);
        let deref = self.member_deref(u, elem, col)?;
        let def = self.load_deref(deref, rows)?;
        let mut swz = [0u8; 4];
        for (k, l) in swz.iter_mut().enumerate() {
            *l = (at.lane + k as u8).min(rows - 1);
        }
        Ok(Val { def, swz })
    }
}
