// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector's lane chosen at run time (#11251, the CONST_FOLD indexing
//! modes `vecsub` of dEQP-GLES2 functional.shaders.indexing.*): `v[i]`
//! read and `v[i] = x` written where `i` is no constant.
//!
//! GLSL's lower_vector_derefs (lower_vector_derefs.cpp:56-160, run from
//! glsl_parser_extras.cpp:2313) makes the read `vector_extract(v, i)` and
//! the write `v = vector_insert(v, x, i)`; glsl_to_nir makes them
//! `nir_vector_extract` and `nir_vector_insert` (glsl_to_nir.cpp:
//! 2561-2566), the operands evaluated in order (the vector's read, then
//! the index's).
//!
//! - The write: `nir_vector_insert` of a run-time index is `bcsel(ieq(i,
//!   (0, 1, 2, 3)), x, v)` (nir_builder.h:1025-1038), the shape the front
//!   end makes for it (lower.rs `A lane chosen at run time`): the one
//!   `Bcsel` is admitted ([`lane_insert`]) and made as any other.
//! - The read: the front end makes a chain `bcsel(ieq(i, 0), v.x,
//!   bcsel(ieq(i, 1), v.y, ... v.w))` (lower.rs `vector_lane_select`);
//!   `nir_vector_extract` makes `nir_channel`s of the vector and the
//!   binary tree of `ilt`s of `_nir_select_from_array_helper`
//!   (nir_builder.h:946-984). The chain's `Bcsel`s and `Ieq`s are not
//!   made; at its last `Bcsel` the index's read is made, then the tree
//!   (locals.rs [`Tx::select`]) ([`lane_reads`], [`Tx::lane_read`]).
//!
//! The vector is a variable's read or a matrix uniform's column, itself at
//! a run-time index (`k[i][j]`, aggregates.rs `uniform_column_read`).
//!
//! Refused by name: a chain whose vector or index is read for something
//! else too, or is neither.

use super::*;

/// A read of a vector's lane at a run-time index (lower.rs
/// `vector_lane_select`): the vector's read, the index, and the chain's
/// `Bcsel`s and `Ieq`s from the first (lane 0) on.
struct LaneSel {
    vec: ValueId,
    index: Src,
    w: u8,
    sels: [ValueId; 3],
    eqs: [ValueId; 3],
}

/// The read of a vector `vec` at a run-time index whose chain starts at
/// `at` with lane `start`: `bcsel(ieq(i, start), vec[start], ...
/// vec[w - 1])`.
fn chain_from(m: &Module<'_>, at: ValueId, start: u8) -> Option<LaneSel> {
    let Some(&Op::Alu(AluOp::Bcsel, [_, e, _])) = m.def(at) else { return None };
    let vec = e.val;
    /* a matrix uniform's column at a run-time index is one read too
     * (`k[i][j]`: the column's `load_deref`, then its lane) */
    let read =
        matches!(m.def(vec), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }))
            || super::aggregates::uniform_column_of(m, vec).is_some();
    if !read {
        return None;
    }
    let w = width(m, vec);
    if !(2..=4).contains(&w) || start >= w - 1 {
        return None;
    }
    let lane = |s: Src, k: u8| s.val == vec && s.swizzle == [k; 4];
    let mut s = LaneSel { vec, index: Src::id(at), w, sels: [at; 3], eqs: [at; 3] };
    let mut v = at;
    for k in start..w - 1 {
        let Some(&Op::Alu(AluOp::Bcsel, [c, e, rest])) = m.def(v) else { return None };
        if m.origin_of(v).is_some_and(|o| o != Origin::Plain) || !lane(e, k) {
            return None;
        }
        let Some(&Op::Alu(AluOp::Ieq, [i, kc, _])) = m.def(c.val) else { return None };
        let Some(&Op::ConstI32(kv)) = m.def(kc.val) else { return None };
        if kv[kc.swizzle[0] as usize & 3] != i32::from(k) || c.swizzle != [0, 1, 2, 3] {
            return None;
        }
        let one = Src { val: i.val, swizzle: [i.swizzle[0]; 4] };
        if k > start && (one.val != s.index.val || one.swizzle != s.index.swizzle) {
            return None;
        }
        s.index = one;
        s.sels[usize::from(k)] = v;
        s.eqs[usize::from(k)] = c.val;
        if k + 1 == w - 1 {
            return lane(rest, w - 1).then_some(s);
        }
        v = rest.val;
    }
    None
}

/// `v` is the vector a run-time lane read takes its lane of.
pub(super) fn lane_vector(m: &Module<'_>, v: ValueId) -> bool {
    m.instrs.iter().enumerate().any(|(i, op)| {
        matches!(*op, Op::Alu(AluOp::Bcsel, [_, e, _]) if e.val == v) && chain_from(m, ValueId(i as u32), 0).is_some()
    })
}

/// `v` is a `Bcsel` of a run-time lane read's chain (its first one or an
/// inner one) or a run-time lane write ([`lane_insert`]).
pub(super) fn lane_bcsel(m: &Module<'_>, v: ValueId) -> bool {
    lane_insert(m, v) || (0..3).any(|k| chain_from(m, v, k).is_some())
}

/// What the run-time lane read whose first `Bcsel` is `v` reads: the
/// vector and the index.
pub(super) fn lane_operands(m: &Module<'_>, v: ValueId) -> Option<(ValueId, ValueId)> {
    chain_from(m, v, 0).map(|s| (s.vec, s.index.val))
}

/// `v` is the `Bcsel` of `v[i] = x` at a run-time `i` (lower.rs `A lane
/// chosen at run time`): `bcsel(ieq(i.xxxx, (0, 1, 2, 3)), x.xxxx, old)`,
/// `old` a read of the local the select is stored to, whole.
pub(super) fn lane_insert(m: &Module<'_>, v: ValueId) -> bool {
    let Some(&Op::Alu(AluOp::Bcsel, [c, x, old])) = m.def(v) else { return false };
    if m.origin_of(v).is_some_and(|o| o != Origin::Plain)
        || x.swizzle != [x.swizzle[0]; 4]
        || old.swizzle != [0, 1, 2, 3]
    {
        return false;
    }
    let Some(&Op::Alu(AluOp::Ieq, [i, lanes, _])) = m.def(c.val) else { return false };
    if i.swizzle != [i.swizzle[0]; 4] || lanes.swizzle != [0, 1, 2, 3] || c.swizzle != [0, 1, 2, 3] {
        return false;
    }
    if !matches!(m.def(lanes.val), Some(Op::ConstI32([0, 1, 2, 3]))) {
        return false;
    }
    let Some(&Op::LoadLocal { local, index: None, comps }) = m.def(old.val) else { return false };
    m.instrs.iter().any(|op| {
        matches!(*op, Op::StoreLocal { local: l, index: None, src, write_mask }
            if l == local && src.val == v && src.swizzle == [0, 1, 2, 3]
                && write_mask & ((1 << comps) - 1) == (1 << comps) - 1)
    })
}

/// The run-time lane reads: each chain's inner `Bcsel`s and `Ieq`s are
/// [`Chain::Inner`] (not made), the vector's read is read once (by the
/// tree), and the index's read is [`Chain::Index`] of the chain's first
/// `Bcsel`, made there ([`Tx::lane_read`]).
pub(super) fn lane_reads(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    for i in 0..m.instrs.len() {
        /* a write's compare: made by its `Bcsel` ([`Tx::lane_write`]) */
        if let Some(&Op::Alu(AluOp::Bcsel, [c, ..])) =
            m.def(ValueId(i as u32)).filter(|_| lane_insert(m, ValueId(i as u32)))
        {
            if uses.get(c.val.0 as usize) != Some(&1) || chain[c.val.0 as usize] != Chain::No {
                return Err(shape(
                    "a vector's lane written at a run-time index whose compare is read for something else",
                ));
            }
            chain[c.val.0 as usize] = Chain::Inner;
            continue;
        }
        let Some(s) = chain_from(m, ValueId(i as u32), 0) else { continue };
        let n = usize::from(s.w) - 1;
        let one = |x: ValueId| uses.get(x.0 as usize) == Some(&1);
        if s.eqs[..n].iter().any(|&e| !one(e)) || s.sels[1..n].iter().any(|&b| !one(b)) {
            return Err(shape("a vector's lane at a run-time index whose compares are read for something else too"));
        }
        let (x, vec) = (s.index.val.0 as usize, s.vec.0 as usize);
        if !matches!(
            m.def(s.index.val),
            Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        ) {
            return Err(shape("a vector's lane at a run-time index that is no variable's read (not built)"));
        }
        if uses.get(x) != Some(&(n as u16))
            || uses.get(vec) != Some(&(n as u16 + 1))
            || chain[x] != Chain::No
            || chain[vec] != Chain::No
            || m.origin_of(s.index.val).is_some_and(|o| o != Origin::Plain)
        {
            return Err(shape("a vector's lane at a run-time index whose vector or index is read for something else"));
        }
        for k in 0..n {
            chain[s.eqs[k].0 as usize] = Chain::Inner;
            if k > 0 {
                chain[s.sels[k].0 as usize] = Chain::Inner;
            }
        }
        chain[x] = Chain::Index(i as u32);
        uses[x] = 1;
        uses[vec] = 1;
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// `v[i] = x` at a run-time `i` ([`lane_insert`]): `nir_vector_insert`
    /// of the old value, `x` and `i`, `bcsel(ieq(i, (0, 1, ..)), x, v)`,
    /// the scalars broadcast as nir_build_alu broadcasts them
    /// (nir_builder.c:115-120).
    pub(super) fn lane_write(&mut self, v: ValueId) -> Result<Option<DefId>, PassError> {
        if !lane_insert(self.m, v) {
            return Ok(None);
        }
        let Some(&Op::Alu(AluOp::Bcsel, [c, x, old])) = self.m.def(v) else { return Ok(None) };
        let Some(&Op::Alu(AluOp::Ieq, [i, ..])) = self.m.def(c.val) else { return Ok(None) };
        let w = width(self.m, old.val);
        let old = self.src(old, w)?;
        let scalar = |t: &mut Self, s: Src| -> Result<DefId, PassError> {
            let a = t.src(Src { val: s.val, swizzle: [s.swizzle[0]; 4] }, 1)?;
            if t.b.sh.def(a.def).comps == 1 {
                Ok(a.def)
            } else {
                t.swizzle(a, 1)
            }
        };
        let x = scalar(self, x)?;
        let i = scalar(self, i)?;
        let lanes: [u64; 4] = [0, 1, 2, 3];
        let k = self.b.load_const(32, &lanes[..usize::from(w)])?;
        let splat = [0u8; 4];
        let mask = self.b.alu_comps(NirOp::Ieq, w, &[AluSrc::swz(i, &splat[..usize::from(w)]), k.into()])?;
        Ok(Some(self.b.alu_comps(NirOp::Bcsel, w, &[mask.into(), AluSrc::swz(x, &splat[..usize::from(w)]), old])?))
    }

    /// The read at a run-time lane whose chain's first `Bcsel` is `root`
    /// ([`lane_reads`]): `nir_vector_extract` of the vector's read and the
    /// index's, made here.
    pub(super) fn lane_read(&mut self, root: ValueId) -> Result<Option<Val>, PassError> {
        let Some(s) = chain_from(self.m, root, 0) else { return Ok(None) };
        if self.chain[s.index.val.0 as usize] != Chain::Index(root.0) {
            return Ok(None);
        }
        let mark = self.mark(self.b.cursor);
        let vec = self.value(s.vec, s.w)?;
        self.chain[s.index.val.0 as usize] = Chain::No;
        self.instr(s.index.val)?;
        let x = self.src(s.index, 1)?;
        let index = if self.b.sh.def(x.def).comps == 1 { x.def } else { self.swizzle(x, 1)? };
        let mut lanes = [DefId::NONE; 4];
        for (c, l) in lanes.iter_mut().enumerate().take(usize::from(s.w)) {
            *l = self.swizzle(AluSrc::swz(vec.def, &[vec.swz[c]]), 1)?;
        }
        let def = self.select(&lanes[..usize::from(s.w)], index, 0)?;
        /* lower_precision saw the dereference `v[i]` (lower_vector_derefs
         * makes the vector_extract later): the lane is converted, not the
         * vector */
        let def = self.narrow_deref(s.vec, def)?;
        self.first[root.0 as usize] = self.made_since(mark);
        Ok(Some(Val { def, swz: [0; 4] }))
    }
}
