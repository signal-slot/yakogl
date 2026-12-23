// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A member of an element of a structure uniform array read at a run-time
//! index (`s[i].a`, `s[2 - i].b`; plan #494 item snir-struct-dloop,
//! posvaryres `struct_unif_dloop`), as glsl_to_nir makes it.
//!
//! The front end has one row per leaf (`s[0].a`, `s[1].a`, ...;
//! struct_uniforms.rs) and makes the read a select among the rows of every
//! element (lower.rs `select_among`, [`ir::Origin::Index`]). GLSL keeps
//! one `ir_dereference_array` of the structure array's variable, its index
//! the source's expression: glsl_to_nir evaluates the chain's indices from
//! the last to the first, the expression's values where the index is
//! (glsl_to_nir.cpp:2916-2929; GLSL's tree grafting never moves a value
//! out of an array's index, opt_tree_grafting.cpp:178-300), then
//! `deref_var`, the `deref_array`s and `deref_struct`s outwards and one
//! `load_deref` (Mesa 26.2.1's NIR of the program: `isub` of the
//! `const_temp` 2 and `i`, `deref_var &s`, `deref_array [%isub]`,
//! `deref_struct ->a`, `load_deref`).
//!
//! - [`elements`]: the select's elements are whole reads of one leaf row
//!   of each element of one array of the chain (the rows' names alike but
//!   at that link, `[j]` for element `j`, the array as long as the list).
//! - [`index_tree`]: the index is a variable's read or an expression of
//!   such reads and constants that nothing else reads; its values are
//!   made at the dereference ([`Chain::Index`] of the select for the read,
//!   of the read for its expression's values, aggregates.rs
//!   `Tx::dynamic_index`), in their order.
//! - [`Tx::struct_element_read`]: the chain with the run-time index at its
//!   place, `load_deref` of the leaf, and the read's conversion
//!   (precision.rs `narrow_read`: a structure is 32-bit, a mediump tree
//!   reads it through `f2fmp`).
//!
//! Refused by name (the select stays aggregates.rs's otherwise): an index
//! expression of more than [`MAX_TREE`] values, of a value read elsewhere
//! too, or of a value other than an operation, a variable's read or a
//! constant.

use super::struct_uniforms::{links, struct_root, Link, MAX_LINKS};
use super::vars::{uniform_at, uniform_type};
use super::*;
use crate::shaderc::SHC_UNIFORM_NO_BLOCK;

/// The elements of a select over a structure uniform array: the row of
/// element 0's leaf, the place of the run-time index among its name's
/// links, and the leaf's lanes.
pub(super) struct StructElements {
    u: usize,
    link: usize,
    rows: u8,
}

/// Whether two links are the same.
fn same(a: Link<'_>, b: Link<'_>) -> bool {
    match (a, b) {
        (Link::Elem(x), Link::Elem(y)) => x == y,
        (Link::Field(x), Link::Field(y)) => x == y,
        _ => false,
    }
}

/// [`StructElements`] of the elements `els` of a select (element `j` the
/// select's `j`-th), `None` when they are not that.
pub(super) fn elements(m: &Module<'_>, els: &[Src]) -> Option<StructElements> {
    if els.len() < 2 {
        return None;
    }
    let mut l0 = [Link::Elem(0); MAX_LINKS];
    let (mut root0, mut n0, mut u0, mut rows0, mut link) = ("", 0, 0, 0, None);
    for (j, e) in els.iter().enumerate() {
        let Some(&Op::LoadUniform { dword_off, comps }) = m.def(e.val) else { return None };
        let (u, at) = uniform_at(m, dword_off)?;
        let d = m.uniforms[u];
        let (_, rows, cols, _) = uniform_type(d.gl_type)?;
        let root = struct_root(d.name)?;
        if cols > 1
            || d.array_len > 1
            || d.dword_off == SHC_UNIFORM_NO_BLOCK
            || root.starts_with("gl_")
            || at.elem != 0
            || at.lane != 0
            || comps != rows
            || width(m, e.val) != rows
            || (0..usize::from(rows)).any(|c| usize::from(e.swizzle[c]) != c)
        {
            return None;
        }
        let mut l = [Link::Elem(0); MAX_LINKS];
        let n = links(&d.name[root.len()..], &mut l)?;
        if j == 0 {
            (root0, n0, u0, rows0, l0) = (root, n, u, rows, l);
            continue;
        }
        if root != root0 || n != n0 || rows != rows0 {
            return None;
        }
        for i in 0..n {
            if same(l[i], l0[i]) {
                continue;
            }
            match (l[i], l0[i]) {
                (Link::Elem(k), Link::Elem(0)) if k as usize == j && link.is_none_or(|p| p == i) => link = Some(i),
                _ => return None,
            }
        }
    }
    let link = link?;
    /* the array at that link as long as the list: Mesa's type is as long
     * as the rows' largest index (struct_uniforms.rs `member_type`) */
    let mut len = 0usize;
    for x in m.uniforms.iter() {
        if x.dword_off == SHC_UNIFORM_NO_BLOCK || struct_root(x.name) != Some(root0) {
            continue;
        }
        let mut l = [Link::Elem(0); MAX_LINKS];
        let n = links(&x.name[root0.len()..], &mut l)?;
        if n > link && (0..link).all(|i| same(l[i], l0[i])) {
            let Link::Elem(k) = l[link] else { return None };
            len = len.max(k as usize + 1);
        }
    }
    (len == els.len()).then_some(StructElements { u: u0, link, rows: rows0 })
}

/// The most values of a run-time index's expression.
const MAX_TREE: usize = 16;

/// The run-time index `x` of the select whose last `Bcsel` is `root`, read
/// by the select's `want` compares: its read marked [`Chain::Index`] of
/// the select and counted once, the values of its expression each marked
/// [`Chain::Index`] of the read (made at the dereference before it, in
/// their order, as aggregates.rs `index_tree`).
pub(super) fn index_tree(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    x: ValueId,
    want: u16,
    root: ValueId,
) -> Result<(), PassError> {
    let read = |v: ValueId| {
        matches!(m.def(v), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }))
    };
    let xi = x.0 as usize;
    if uses.get(xi) != Some(&want) || chain.get(xi) != Some(&Chain::No) {
        return Err(shape("a run-time index whose read is read for something else too"));
    }
    if read(x) && m.origin_of(x) != Some(Origin::Plain) {
        return Err(shape("a run-time index whose read is read for something else too"));
    }
    let mut tree = [x; MAX_TREE];
    let mut n = 1;
    let mut k = 0;
    while k < n {
        let v = tree[k];
        k += 1;
        if read(v) {
            continue;
        }
        let Some(&Op::Alu(a, srcs)) = m.def(v) else {
            return Err(shape("a run-time index of a value other than an operation or a variable's read"));
        };
        for s in &srcs[..a.arity()] {
            if int_bool::is_konst(m, s.val) || tree[..n].contains(&s.val) {
                continue;
            }
            let si = s.val.0 as usize;
            if n == MAX_TREE {
                return Err(shape("a run-time index's expression of more than 16 values"));
            }
            if uses.get(si) != Some(&1) || chain.get(si) != Some(&Chain::No) {
                return Err(shape("a run-time index's expression whose values are read for something else too"));
            }
            tree[n] = s.val;
            n += 1;
        }
    }
    for v in &tree[1..n] {
        chain[v.0 as usize] = Chain::Index(x.0);
    }
    chain[xi] = Chain::Index(root.0);
    uses[xi] = 1;
    Ok(())
}

impl Tx<'_, '_, '_, '_> {
    /// The read at a run-time index of the select whose last `Bcsel` is
    /// `root`, index `index`, over a structure uniform array's elements
    /// `e`: the chain's indices from the last to the first, the run-time
    /// one's values made at its place (aggregates.rs `Tx::dynamic_index`),
    /// `deref_var`, the links outwards, `load_deref` and the read's
    /// conversion.
    pub(super) fn struct_element_read(
        &mut self,
        root: ValueId,
        index: Src,
        e: &StructElements,
    ) -> Result<Val, PassError> {
        let mark = self.mark(self.b.cursor);
        let name = self.m.uniforms[e.u].name;
        let r = struct_root(name).ok_or(shape("a structure uniform's row name"))?;
        let mut l = [Link::Elem(0); MAX_LINKS];
        let n = links(&name[r.len()..], &mut l).ok_or(shape("a structure uniform's row name"))?;
        let mut idx = [DefId::NONE; MAX_LINKS];
        for i in (0..n).rev() {
            if let Link::Elem(k) = l[i] {
                idx[i] = if i == e.link { self.dynamic_index(root, index)? } else { self.index(k)? };
            }
        }
        let var = self.struct_uniform_var(e.u)?;
        let mut d = self.b.deref_var(var)?;
        for i in 0..n {
            let x = match l[i] {
                Link::Elem(_) => self.b.sh.deref_array_create(d, idx[i])?,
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
        let def = self.load_deref(d, e.rows)?;
        let def = self.narrow_read(root, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }
}
