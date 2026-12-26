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
//! - [`struct_reads`]: the select's elements are whole reads of one leaf
//!   row (or one element of a member array's row, `s[0].b[1].b[1]` of
//!   the row `s[0].b[1].b`) of each element of the arrays of the chain
//!   that are read at a run-time index (the rows' chains alike but at
//!   those places, `[j]` for element `j`, each array as long as its
//!   select). A chain of several run-time indices (`s[0].b[j].b[i]`,
//!   `s[ui_one].b[ui_two].b[ui_zero + 1]`; plan #494 item
//!   snir-struct-dynidx) is a select over the last index among selects
//!   over the one before it, and so on (lower.rs `uniform_leaf`, which
//!   evaluates an inner index again for every element of the outer one):
//!   level 0 is the last index of the chain, the select whose last
//!   `Bcsel` is the root. GLSL evaluates each index once; the first
//!   select of a level (the one of element 0 of the levels above it,
//!   evaluated first) holds the index made, the other selects' copies of
//!   it (the same variable's read, or the same expression of such reads
//!   and constants) are not made. An array of one element is a select
//!   between two reads of it (lower.rs `uniform_leaf`), so that the index
//!   is read.
//! - [`index_tree`]: the index is a variable's read or an expression of
//!   such reads and constants that nothing else reads; its values are
//!   made at the dereference ([`Chain::Index`] of the select for the read,
//!   of the read for its expression's values, aggregates.rs
//!   `Tx::dynamic_index`), in their order.
//! - [`Tx::struct_element_read`]: the chain with each run-time index at
//!   its place, made from the last to the first, `load_deref` of the
//!   leaf, and the read's conversion (precision.rs `narrow_read`: a
//!   structure is 32-bit, a mediump tree reads it through `f2fmp`).
//!
//! Mesa's `nir_lower_io` then gives the read one `load_uniform` at the
//! offset `index * stride` summed over the indices (io_offset.rs), which
//! `nir_opt_loop_unroll` makes constant for a counted loop's index and
//! the selection reads from the block in memory otherwise (`LD_PKA`).
//!
//! A copy of a whole element of a structure uniform array to a local
//! (`Light l = u[i];`, `u[1]`; [`uniform_copy`]) is the front end's
//! store of each member's row ([`ir::Origin::Whole`] of a variable), at
//! a run-time index a select of each, every one with its own compares
//! and its copy of the index. GLSL keeps one `ir_assignment` of the
//! element's dereference, which glsl_to_nir makes `nir_copy_deref` of
//! the local's chain and `deref_var &u`, `deref_array [index]` (the index
//! evaluated once), split and lowered member by member
//! (`nir_split_var_copies`, `nir_lower_var_copies`: a `deref_struct` and
//! a `load_deref` of each member, aggregates.rs `Tx::split_copy`; Mesa
//! 26.2.1's NIR of deqp_snsx_light_4dir_vs). [`mark_copy`] marks the
//! rows' reads, the selects and the copies of the index not made, the
//! index made at the dereference ([`Tx::uniform_copy_deref`]).
//!
//! Refused by name (the select stays aggregates.rs's otherwise): an index
//! expression of more than [`MAX_TREE`] values, of a value read elsewhere
//! too, or of a value other than an operation, a variable's read or a
//! constant.

use super::aggregates::{select, Select};
use super::struct_uniforms::{links, struct_root, Link, MAX_LINKS};
use super::vars::{uniform_at, uniform_type};
use super::*;
use crate::shaderc::online::ir::Aggregate;
use crate::shaderc::SHC_UNIFORM_NO_BLOCK;

/// The most run-time indices one chain into a structure uniform takes.
const MAX_LEVELS: usize = 4;

/// The most leaf reads of one read at run-time indices (lower.rs
/// `MAX_ARRAY_SLOTS`, aggregates.rs `MAX_ELEMENTS`).
const MAX_LEAVES: usize = 64;

/// A read of a structure uniform array's leaf at run-time indices: the
/// row of leaf 0 and its element (a member array's row), the leaf's
/// lanes, and per level the index made, the array's length, the place of
/// the index among the chain's links and how many compares read it.
pub(super) struct StructReads {
    u: usize,
    elem: Option<u16>,
    rows: u8,
    levels: usize,
    index: [Src; MAX_LEVELS],
    len: [usize; MAX_LEVELS],
    place: [usize; MAX_LEVELS],
    eqs: [u16; MAX_LEVELS],
    /// The leaves, in the order of their indices (level 0's first).
    leaves: [Src; MAX_LEAVES],
    n: usize,
    /// The compares, and the selects but the root.
    inner: [ValueId; 2 * MAX_LEAVES],
    n_inner: usize,
    /// The other selects' copies of a level's index, and how many
    /// compares read each.
    spare: [(ValueId, u16); MAX_LEAVES],
    n_spare: usize,
}

/// Whether two links are the same.
fn same(a: Link<'_>, b: Link<'_>) -> bool {
    match (a, b) {
        (Link::Elem(x), Link::Elem(y)) => x == y,
        (Link::Field(x), Link::Field(y)) => x == y,
        _ => false,
    }
}

/// Whether the index values `a` and `b` are one value evaluated twice:
/// the same variable's read, a constant of the same value, or the same
/// operation of such values.
fn same_index(m: &Module<'_>, a: Src, b: Src, depth: u32) -> bool {
    if a.swizzle[0] != b.swizzle[0] || depth > 8 {
        return false;
    }
    if a.val == b.val {
        return true;
    }
    match (m.def(a.val), m.def(b.val)) {
        (Some(&Op::ConstI32(x)), Some(&Op::ConstI32(y))) => {
            x[usize::from(a.swizzle[0] & 3)] == y[usize::from(b.swizzle[0] & 3)]
        }
        (Some(&Op::LoadUniform { dword_off: x, comps: cx }), Some(&Op::LoadUniform { dword_off: y, comps: cy })) => {
            x == y && cx == cy
        }
        (
            Some(&Op::LoadLocal { local: x, index: None, comps: cx }),
            Some(&Op::LoadLocal { local: y, index: None, comps: cy }),
        ) => {
            /* no store to the local between the two reads (an index's
             * `j++` evaluated again) */
            let (lo, hi) = (a.val.0.min(b.val.0) as usize, a.val.0.max(b.val.0) as usize);
            x == y
                && cx == cy
                && !m.instrs[lo..hi].iter().any(|op| matches!(op, Op::StoreLocal { local, .. } if *local == x))
        }
        (Some(&Op::LoadInput { slot: x, comps: cx }), Some(&Op::LoadInput { slot: y, comps: cy })) => {
            x == y && cx == cy
        }
        (Some(&Op::Alu(x, xs)), Some(&Op::Alu(y, ys))) if x == y && x != AluOp::Bcsel => {
            (0..x.arity()).all(|k| same_index(m, xs[k], ys[k], depth + 1))
        }
        _ => false,
    }
}

/// The selects of `r` from the one whose last `Bcsel` is `at`, at level
/// `level`: its compares and selects, then its elements, each the select
/// of the next level or, all of them, a leaf's read.
fn gather(m: &Module<'_>, at: ValueId, level: usize, first: bool, r: &mut StructReads) -> Option<()> {
    let s: Select = select(m, at).ok()?;
    if level == r.levels {
        if level == MAX_LEVELS || !first {
            return None;
        }
        r.levels += 1;
        r.index[level] = s.index;
        r.len[level] = s.n;
        r.eqs[level] = (s.n - 1) as u16;
    } else if r.len[level] != s.n || !same_index(m, r.index[level], s.index, 0) {
        return None;
    } else if s.index.val == r.index[level].val {
        r.eqs[level] += (s.n - 1) as u16;
    } else {
        /* a copy of the level's index, evaluated again (lower.rs
         * `uniform_leaf`) */
        if r.n_spare == MAX_LEAVES {
            return None;
        }
        r.spare[r.n_spare] = (s.index.val, (s.n - 1) as u16);
        r.n_spare += 1;
    }
    for k in 0..s.n - 1 {
        for (x, own) in [(s.eqs[k], true), (s.sels[k], level > 0 || k > 0)] {
            if !own {
                continue;
            }
            if r.n_inner == r.inner.len() {
                return None;
            }
            r.inner[r.n_inner] = x;
            r.n_inner += 1;
        }
    }
    let nested =
        |e: &Src| m.origin_of(e.val) == Some(Origin::Index) && matches!(m.def(e.val), Some(Op::Alu(AluOp::Bcsel, _)));
    let deeper = s.els[..s.n].iter().filter(|e| nested(e)).count();
    if deeper == s.n {
        for (k, e) in s.els[..s.n].iter().enumerate() {
            let w = usize::from(width(m, e.val));
            if (0..w).any(|c| usize::from(e.swizzle[c]) != c) {
                return None;
            }
            gather(m, e.val, level + 1, first && k == 0, r)?;
        }
        return Some(());
    }
    /* the leaves all at one level, the last */
    if deeper != 0 || level + 1 != r.levels || r.n + s.n > MAX_LEAVES {
        return None;
    }
    r.leaves[r.n..r.n + s.n].copy_from_slice(&s.els[..s.n]);
    r.n += s.n;
    Some(())
}

/// The links of leaf read `e` (a `LoadUniform` of a structure uniform's
/// row, whole), with its element as a last link when the row is a member
/// array's: the row, its root's length in the name, the links, and the
/// leaf's lanes.
fn leaf_links<'a>(m: &Module<'a>, e: Src, out: &mut [Link<'a>; MAX_LINKS]) -> Option<(usize, Option<u16>, usize, u8)> {
    let Some(&Op::LoadUniform { dword_off, comps }) = m.def(e.val) else { return None };
    let (u, at) = uniform_at(m, dword_off)?;
    let d = m.uniforms[u];
    let (_, rows, cols, _) = uniform_type(d.gl_type)?;
    let root = struct_root(d.name)?;
    if cols > 1
        || d.dword_off == SHC_UNIFORM_NO_BLOCK
        || root.starts_with("gl_")
        || (d.array_len <= 1 && at.elem != 0)
        || at.lane != 0
        || comps != rows
        || width(m, e.val) != rows
        || (0..usize::from(rows)).any(|c| usize::from(e.swizzle[c]) != c)
    {
        return None;
    }
    let mut n = links(&d.name[root.len()..], out)?;
    let elem = (d.array_len > 1).then_some(at.elem);
    if let Some(k) = elem {
        if n == MAX_LINKS {
            return None;
        }
        out[n] = Link::Elem(u32::from(k));
        n += 1;
    }
    Some((u, elem, n, rows))
}

/// The length of the array at link `at` of the chains of structure `root`
/// that are `l0` up to there: as long as the rows' largest index there
/// (struct_uniforms.rs `member_type`), or a member array row's length.
fn array_len(m: &Module<'_>, root: &str, l0: &[Link<'_>; MAX_LINKS], at: usize) -> Option<usize> {
    let mut len = 0usize;
    for x in m.uniforms.iter() {
        if x.dword_off == SHC_UNIFORM_NO_BLOCK || struct_root(x.name) != Some(root) {
            continue;
        }
        let mut l = [Link::Elem(0); MAX_LINKS];
        let n = links(&x.name[root.len()..], &mut l)?;
        if !(0..at.min(n)).all(|i| same(l[i], l0[i])) {
            continue;
        }
        if n > at {
            let Link::Elem(k) = l[at] else { return None };
            len = len.max(k as usize + 1);
        } else if n == at {
            /* the element of a member array's row */
            len = len.max(usize::from(x.array_len));
        }
    }
    Some(len)
}

/// [`StructReads`] of the read at run-time indices whose select's last
/// `Bcsel` is `root`, `None` when it is not one of a structure uniform.
pub(super) fn struct_reads<'a>(m: &Module<'a>, root: ValueId) -> Option<StructReads> {
    let mut r = StructReads {
        u: 0,
        elem: None,
        rows: 0,
        levels: 0,
        index: [Src::id(root); MAX_LEVELS],
        len: [0; MAX_LEVELS],
        place: [0; MAX_LEVELS],
        eqs: [0; MAX_LEVELS],
        leaves: [Src::id(root); MAX_LEAVES],
        n: 0,
        inner: [root; 2 * MAX_LEAVES],
        n_inner: 0,
        spare: [(root, 0); MAX_LEAVES],
        n_spare: 0,
    };
    gather(m, root, 0, true, &mut r)?;
    /* element (j0, j1, ..) is the leaf at sum(j_d * stride_d) */
    let mut stride = [1usize; MAX_LEVELS];
    for d in (0..r.levels - 1).rev() {
        stride[d] = stride[d + 1] * r.len[d + 1];
    }
    if stride[0] * r.len[0] != r.n {
        return None;
    }
    let mut l0 = [Link::Elem(0); MAX_LINKS];
    let (u0, elem0, n0, rows0) = leaf_links(m, r.leaves[0], &mut l0)?;
    let root0 = struct_root(m.uniforms[u0].name)?;
    let gl0 = m.uniforms[u0].gl_type;
    /* an array of one element: the front end's select is between two reads
     * of it (lower.rs `uniform_leaf`), the index's link the one of length 1 */
    if (r.levels, r.n) == (1, 2) {
        let mut l = [Link::Elem(0); MAX_LINKS];
        if leaf_links(m, r.leaves[1], &mut l)? == (u0, elem0, n0, rows0) {
            let one = |i: &usize| matches!(l0[*i], Link::Elem(0)) && array_len(m, root0, &l0, *i) == Some(1);
            let mut at = (0..n0).filter(one);
            let (Some(i), None) = (at.next(), at.next()) else { return None };
            r.place[0] = i;
            (r.u, r.elem, r.rows) = (u0, elem0, rows0);
            return Some(r);
        }
    }
    let leaf = |k: usize, l: &mut [Link<'a>; MAX_LINKS]| -> Option<()> {
        let (u, _, n, rows) = leaf_links(m, r.leaves[k], l)?;
        let d = m.uniforms[u];
        (struct_root(d.name) == Some(root0) && n == n0 && rows == rows0 && d.gl_type == gl0).then_some(())
    };
    /* each level's place: where its element 1 (0 of the others) differs */
    for d in 0..r.levels {
        let mut l = [Link::Elem(0); MAX_LINKS];
        leaf(stride[d], &mut l)?;
        let mut diff = (0..n0).filter(|&i| !same(l[i], l0[i]));
        let (Some(i), None) = (diff.next(), diff.next()) else { return None };
        if !matches!((l[i], l0[i]), (Link::Elem(1), Link::Elem(0)))
            || r.place[..d].contains(&i)
            || array_len(m, root0, &l0, i)? != r.len[d]
        {
            return None;
        }
        r.place[d] = i;
    }
    for k in 0..r.n {
        let mut l = [Link::Elem(0); MAX_LINKS];
        leaf(k, &mut l)?;
        for i in 0..n0 {
            let want = match r.place[..r.levels].iter().position(|&p| p == i) {
                Some(d) => Link::Elem(((k / stride[d]) % r.len[d]) as u32),
                None => l0[i],
            };
            if !same(l[i], want) {
                return None;
            }
        }
    }
    (r.u, r.elem, r.rows) = (u0, elem0, rows0);
    Some(r)
}

/// The reads of [`StructReads`] `r` of the select whose last `Bcsel` is
/// `root` marked: each level's index made at the dereference
/// ([`index_tree`]), the copies of it, the leaves, the compares and the
/// selects but the root not made ([`Chain::Inner`]).
pub(super) fn mark_reads(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    root: ValueId,
    r: &StructReads,
) -> Result<(), PassError> {
    let one = |uses: &[u16], x: ValueId| uses.get(x.0 as usize) == Some(&1);
    if r.leaves[..r.n].iter().any(|e| !one(uses, e.val) || chain[e.val.0 as usize] != Chain::No)
        || r.inner[..r.n_inner].iter().any(|&x| !one(uses, x))
    {
        return Err(shape("a run-time index's select whose values are read for something else too"));
    }
    for d in 0..r.levels {
        if r.index[..d].iter().any(|y| y.val == r.index[d].val) {
            return Err(shape("a run-time index whose read is read for something else too"));
        }
        index_tree(m, uses, chain, r.index[d].val, r.eqs[d], root)?;
    }
    for &(x, want) in &r.spare[..r.n_spare] {
        spare_tree(m, uses, chain, x, want)?;
    }
    for e in &r.leaves[..r.n] {
        chain[e.val.0 as usize] = Chain::Inner;
    }
    for &x in &r.inner[..r.n_inner] {
        chain[x.0 as usize] = Chain::Inner;
    }
    Ok(())
}

/// The values the read [`StructReads`] `r` of the select whose last
/// `Bcsel` is `v` reads, written to `out` (aggregates.rs
/// `index_read_values`): its leaves' reads, and each level's index with
/// the values of its expression. `None` when the indices are not marked
/// ([`mark_reads`]) or `out` is too short.
pub(super) fn read_values(chain: &[Chain], v: ValueId, r: &StructReads, out: &mut [ValueId]) -> Option<usize> {
    let mut n = 0;
    let mut put = |x: ValueId| -> Option<()> {
        *out.get_mut(n)? = x;
        n += 1;
        Some(())
    };
    for e in &r.leaves[..r.n] {
        put(e.val)?;
    }
    for d in 0..r.levels {
        let x = r.index[d].val;
        if chain.get(x.0 as usize) != Some(&Chain::Index(v.0)) {
            return None;
        }
        put(x)?;
        for (k, c) in chain.iter().enumerate() {
            if *c == Chain::Index(x.0) {
                put(ValueId(k as u32))?;
            }
        }
    }
    Some(n)
}

/// A copy `x` of a level's index, read by `want` compares: it and the
/// values of its expression but the constants not made ([`Chain::Inner`]),
/// each read by the copy alone.
fn spare_tree(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], x: ValueId, want: u16) -> Result<(), PassError> {
    let bad = || shape("a run-time index's copy whose values are read for something else too");
    if uses.get(x.0 as usize) != Some(&want) || chain.get(x.0 as usize) != Some(&Chain::No) {
        return Err(bad());
    }
    let mut tree = [x; MAX_TREE];
    let mut n = 1;
    let mut k = 0;
    while k < n {
        let v = tree[k];
        k += 1;
        let Some(&Op::Alu(a, srcs)) = m.def(v) else { continue };
        for s in &srcs[..a.arity()] {
            if int_bool::is_konst(m, s.val) || tree[..n].contains(&s.val) {
                continue;
            }
            let si = s.val.0 as usize;
            if n == MAX_TREE || uses.get(si) != Some(&1) || chain.get(si) != Some(&Chain::No) {
                return Err(bad());
            }
            tree[n] = s.val;
            n += 1;
        }
    }
    for v in &tree[..n] {
        chain[v.0 as usize] = Chain::Inner;
    }
    Ok(())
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
    /// The read at run-time indices `r` of the select whose last `Bcsel`
    /// is `root`: the chain's indices from the last to the first, each
    /// run-time one's values made at its place (aggregates.rs
    /// `Tx::dynamic_index`), `deref_var`, the links outwards, `load_deref`
    /// and the read's conversion.
    pub(super) fn struct_element_read(&mut self, root: ValueId, r: &StructReads) -> Result<Val, PassError> {
        let mark = self.mark(self.b.cursor);
        let name = self.m.uniforms[r.u].name;
        let base = struct_root(name).ok_or(shape("a structure uniform's row name"))?;
        let mut l = [Link::Elem(0); MAX_LINKS];
        let mut n = links(&name[base.len()..], &mut l).ok_or(shape("a structure uniform's row name"))?;
        if let Some(k) = r.elem {
            if n == MAX_LINKS {
                return Err(shape("a structure uniform's row name"));
            }
            l[n] = Link::Elem(u32::from(k));
            n += 1;
        }
        let mut idx = [DefId::NONE; MAX_LINKS];
        for i in (0..n).rev() {
            if let Link::Elem(k) = l[i] {
                idx[i] = match r.place[..r.levels].iter().position(|&p| p == i) {
                    Some(d) => self.dynamic_index(root, r.index[d])?,
                    None => self.index(k)?,
                };
            }
        }
        let var = self.struct_uniform_var(r.u)?;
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
        let def = self.load_deref(d, r.rows)?;
        let def = self.narrow_read(root, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// The source's dereference of the copy `c`: the element's indices
    /// from the last to the first (the run-time one's values made there,
    /// aggregates.rs `Tx::dynamic_index`), `deref_var` and the links to
    /// the element.
    pub(super) fn uniform_copy_deref(&mut self, c: &UniformCopy) -> Result<DefId, PassError> {
        let bad = || shape("a structure uniform's row name");
        let name = self.m.uniforms[c.u].name;
        let base = struct_root(name).ok_or_else(bad)?;
        let mut l = [Link::Elem(0); MAX_LINKS];
        if links(&name[base.len()..], &mut l).is_none_or(|n| n <= c.n) {
            return Err(bad());
        }
        let mut idx = [DefId::NONE; MAX_LINKS];
        for i in (0..c.n).rev() {
            if let Link::Elem(k) = l[i] {
                idx[i] = match c.index {
                    Some((root, x, place)) if place == i => self.dynamic_index(root, x)?,
                    _ => self.index(k)?,
                };
            }
        }
        let var = self.struct_uniform_var(c.u)?;
        let mut d = self.b.deref_var(var)?;
        for (i, x) in l[..c.n].iter().enumerate() {
            let x = match *x {
                Link::Elem(_) => self.b.sh.deref_array_create(d, idx[i])?,
                Link::Field(f) => {
                    let ty = match self.b.sh.instr(self.b.sh.def_instr(d)).kind {
                        Kind::Deref(x) => x.ty,
                        _ => return Err(bad()),
                    };
                    let BaseType::Struct(s) = ty.base else { return Err(bad()) };
                    let f = self.b.sh.struct_field_index(s, f).ok_or_else(bad)?;
                    self.b.sh.deref_struct_create(d, f)?
                }
            };
            self.b.insert(x)?;
            d = self.b.sh.instr(x).def;
        }
        Ok(d)
    }
}

/// A copy of a whole element of a structure uniform (array) to a local
/// (the module doc): the row of the element's first member, how many
/// links of its name lead to the element, and the run-time index (the
/// select of member 0 it is marked of, the index, its link).
pub(super) struct UniformCopy {
    u: usize,
    n: usize,
    index: Option<(ValueId, Src, usize)>,
}

/// One member's read of a [`UniformCopy`]: the row read whole at
/// constant indices, or the select (its last `Bcsel`) among the rows of
/// the elements at one run-time index ([`StructReads`] of one level).
#[derive(Clone, Copy)]
enum MemberRead {
    Row(ValueId),
    Select(ValueId),
}

/// The members' reads of the copy whose stores are `stores` (of a local
/// structure of type `dty`, members of one slot each), in order, with
/// the [`UniformCopy`]; `None` when they are not one element of one
/// structure uniform's members in the structure's order.
fn member_reads(
    m: &Module<'_>,
    stores: &[ValueId],
    dty: u16,
) -> Option<(UniformCopy, [Option<MemberRead>; MAX_LEAVES])> {
    let Some(&Aggregate::Struct { fields, .. }) = m.aggregates.get(usize::from(dty)) else { return None };
    if usize::from(fields) != stores.len() || stores.len() > MAX_LEAVES || stores.is_empty() {
        return None;
    }
    let mut reads = [None::<MemberRead>; MAX_LEAVES];
    let mut l0 = [Link::Elem(0); MAX_LINKS];
    let (mut u0, mut n0, mut root0) = (0usize, 0usize, "");
    let mut index: Option<(ValueId, Src, usize)> = None;
    for (k, st) in stores.iter().enumerate() {
        let Some(&Op::StoreLocal { src, index: None, .. }) = m.def(*st) else { return None };
        let w = usize::from(width(m, src.val));
        if (0..w).any(|c| usize::from(src.swizzle[c]) != c) {
            return None;
        }
        let (leaf, read, dynamic) = match m.def(src.val) {
            Some(Op::LoadUniform { .. }) => (src, MemberRead::Row(src.val), None),
            Some(Op::Alu(AluOp::Bcsel, _)) if m.origin_of(src.val) == Some(Origin::Index) => {
                let r = struct_reads(m, src.val)?;
                if r.levels != 1 || r.elem.is_some() {
                    return None;
                }
                let (leaf, x, place) = (r.leaves[0], r.index[0], r.place[0]);
                (leaf, MemberRead::Select(src.val), Some((src.val, x, place)))
            }
            _ => return None,
        };
        let mut l = [Link::Elem(0); MAX_LINKS];
        let (u, elem, n, _) = leaf_links(m, leaf, &mut l)?;
        let root = struct_root(m.uniforms[u].name)?;
        /* the member: the last link, field `k` of the local's type */
        let Link::Field(f) = l[n.checked_sub(1)?] else { return None };
        let Some(&Aggregate::Field { name, ty }) = m.aggregates.get(usize::from(dty) + 1 + k) else { return None };
        if name != f
            || elem.is_some()
            || !matches!(m.aggregates.get(usize::from(ty)), Some(Aggregate::Leaf { cols: 1, .. }))
        {
            return None;
        }
        if k == 0 {
            (u0, n0, root0, l0) = (u, n, root, l);
            index = dynamic;
            if index.is_some_and(|(_, _, p)| p + 1 >= n) {
                return None;
            }
        } else {
            if root != root0 || n != n0 || !(0..n - 1).all(|i| same(l[i], l0[i])) {
                return None;
            }
            match (index, dynamic) {
                (None, None) => {}
                (Some((_, x0, p0)), Some((_, x, p))) if p == p0 && same_index(m, x0, x, 0) => {}
                _ => return None,
            }
        }
        reads[k] = Some(read);
    }
    Some((UniformCopy { u: u0, n: n0 - 1, index }, reads))
}

/// [`UniformCopy`] of the copy whose stores are `stores` (of a local
/// structure of type `dty`), `None` when it is no copy of a structure
/// uniform's element.
pub(super) fn uniform_copy(m: &Module<'_>, stores: &[ValueId], dty: u16) -> Option<UniformCopy> {
    member_reads(m, stores, dty).map(|(c, _)| c)
}

/// The values of the copy whose stores are `stores` marked (the module
/// doc): the rows' reads, the selects, their compares and the copies of
/// the index not made ([`Chain::Inner`]); the index of member 0's select
/// made at the dereference ([`index_tree`]). False when it is no copy of
/// a structure uniform's element.
pub(super) fn mark_copy(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    stores: &[ValueId],
    dty: u16,
) -> Result<bool, PassError> {
    let Some((c, reads)) = member_reads(m, stores, dty) else { return Ok(false) };
    let bad = || shape("a copy of a structure uniform's element whose reads are read for something else too");
    let one = |uses: &[u16], x: ValueId| uses.get(x.0 as usize) == Some(&1);
    let mut want = 0u16;
    for r in reads.iter().take(stores.len()) {
        match *r {
            Some(MemberRead::Row(x)) => {
                if !one(uses, x) || chain[x.0 as usize] != Chain::No {
                    return Err(bad());
                }
                chain[x.0 as usize] = Chain::Inner;
            }
            Some(MemberRead::Select(root)) => {
                let r = struct_reads(m, root).ok_or_else(bad)?;
                if !one(uses, root)
                    || r.leaves[..r.n].iter().any(|e| !one(uses, e.val) || chain[e.val.0 as usize] != Chain::No)
                    || r.inner[..r.n_inner].iter().any(|&x| !one(uses, x))
                {
                    return Err(bad());
                }
                let Some((_, x0, _)) = c.index else { return Err(bad()) };
                if r.index[0].val == x0.val {
                    want += r.eqs[0];
                } else {
                    spare_tree(m, uses, chain, r.index[0].val, r.eqs[0])?;
                }
                for e in &r.leaves[..r.n] {
                    chain[e.val.0 as usize] = Chain::Inner;
                }
                for &x in &r.inner[..r.n_inner] {
                    chain[x.0 as usize] = Chain::Inner;
                }
                chain[root.0 as usize] = Chain::Inner;
            }
            None => return Err(bad()),
        }
    }
    if let Some((root, x, _)) = c.index {
        index_tree(m, uses, chain, x.val, want, root)?;
    }
    Ok(true)
}

/// A copy of a whole element of a structure uniform array read at a
/// run-time index into a local structure (`Light light = u_lights[ndx];`,
/// dEQP-GLES2 light_amount.*): the front end stores each leaf of the
/// element in turn, each a select among the element's rows (one level,
/// the same index read by every select). GLSL keeps one copy of the
/// element's dereference (glsl_to_nir.cpp:1903-1913), its index evaluated
/// once (:2916-2929); aggregates.rs `Tx::whole_store` makes it.
/// The reads of slot 0's select, `None` for a copy of any other form:
/// `stores` the copy's stores in order, `fields` the local structure's
/// field names, each field one leaf of one slot.
pub(super) fn element_copy(m: &Module<'_>, stores: &[ValueId], fields: &[&str]) -> Option<StructReads> {
    if stores.len() != fields.len() || stores.is_empty() {
        return None;
    }
    let mut first: Option<StructReads> = None;
    for (k, s) in stores.iter().enumerate() {
        let Some(&Op::StoreLocal { src, .. }) = m.def(*s) else { return None };
        if m.origin_of(src.val) != Some(Origin::Index) || src.swizzle != [0, 1, 2, 3] {
            return None;
        }
        let r = struct_reads(m, src.val)?;
        if r.levels != 1 || r.n_spare != 0 || r.elem.is_some() || r.place[0] != 0 {
            return None;
        }
        /* the row of element 0's field `k` */
        let name = m.uniforms[r.u].name;
        let root = struct_root(name)?;
        let mut l = [Link::Elem(0); MAX_LINKS];
        let n = links(&name[root.len()..], &mut l)?;
        if n != 2 || !same(l[0], Link::Elem(0)) || !same(l[1], Link::Field(fields[k])) {
            return None;
        }
        match &first {
            None => first = Some(r),
            Some(f) => {
                let f0 = m.uniforms[f.u].name;
                if struct_root(f0) != Some(root) || !same_index(m, r.index[0], f.index[0], 0) || r.len[0] != f.len[0] {
                    return None;
                }
            }
        }
    }
    first
}

/// [`element_copy`]'s reads marked: each select's leaves, compares and
/// selects, and the select itself, not made ([`Chain::Inner`]); the index
/// made once at the copy, as slot 0's select's ([`index_tree`] of slot
/// 0's select), the other selects' copies of it not made
/// ([`spare_tree`]).
pub(super) fn mark_element_copy(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    stores: &[ValueId],
) -> Result<(), PassError> {
    let bad = || shape("a copy of a structure uniform's element whose values are read for something else too");
    let one = |uses: &[u16], x: ValueId| uses.get(x.0 as usize) == Some(&1);
    let mut eqs = 0u16;
    let mut root0 = None;
    let mut index = None;
    for s in stores {
        let Some(&Op::StoreLocal { src, .. }) = m.def(*s) else { return Err(bad()) };
        let r = struct_reads(m, src.val).ok_or_else(bad)?;
        if !one(uses, src.val)
            || chain[src.val.0 as usize] != Chain::No
            || r.leaves[..r.n].iter().any(|e| !one(uses, e.val) || chain[e.val.0 as usize] != Chain::No)
            || r.inner[..r.n_inner].iter().any(|&x| !one(uses, x))
        {
            return Err(bad());
        }
        for e in &r.leaves[..r.n] {
            chain[e.val.0 as usize] = Chain::Inner;
        }
        for &x in &r.inner[..r.n_inner] {
            chain[x.0 as usize] = Chain::Inner;
        }
        chain[src.val.0 as usize] = Chain::Inner;
        root0.get_or_insert(src.val);
        let x = *index.get_or_insert(r.index[0].val);
        /* another select's copy of the index (the same variable read
         * again, [`same_index`]): not made */
        if r.index[0].val == x {
            eqs = eqs.saturating_add(r.eqs[0]);
        } else {
            spare_tree(m, uses, chain, r.index[0].val, r.eqs[0])?;
        }
    }
    let (Some(root0), Some(index)) = (root0, index) else { return Err(bad()) };
    index_tree(m, uses, chain, index, eqs, root0)
}

impl Tx<'_, '_, '_, '_> {
    /// The dereference of the element at a run-time index of
    /// [`element_copy`]'s reads `r` (slot 0's select `root`): the index's
    /// values made at its place (aggregates.rs `Tx::dynamic_index`), then
    /// `deref_var` and `deref_array`.
    pub(super) fn struct_element_deref(&mut self, root: ValueId, r: &StructReads) -> Result<DefId, PassError> {
        let i = self.dynamic_index(root, r.index[0])?;
        let var = self.struct_uniform_var(r.u)?;
        let d = self.b.deref_var(var)?;
        let x = self.b.sh.deref_array_create(d, i)?;
        self.b.insert(x)?;
        Ok(self.b.sh.instr(x).def)
    }
}
