// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lane of a vector at a run-time index (paths under
//! `src/compiler/glsl/` of Mesa 26.2.1 unless named).
//!
//! `lower_vector_derefs` (lower_vector_derefs.cpp, glsl_parser_extras.cpp
//! :2313) makes a read `v[i]` the expression `vector_extract(v, i)` and an
//! assignment `v[i] = x` the assignment `v = vector_insert(v, x, i)`.
//! glsl_to_nir evaluates the operands in order, then builds them with
//! nir_builder.h's helpers (glsl_to_nir.cpp:2561-2565):
//!
//! - `nir_vector_extract(b, vec, c)` (nir_builder.h:968-984): a `mov` of
//!   each lane, then `_nir_select_from_array_helper` (:946-960), a tree of
//!   `bcsel(ilt(c, mid), lower half, upper half)`. Mesa is built with GCC
//!   for x86-64, which evaluates a call's arguments last to first: each
//!   `bcsel`'s upper half is made first, then its lower half, then the
//!   `ilt` and its constant, as the drm-shim's prints show.
//! - `nir_vector_insert(b, vec, scalar, c)` (:1010-1039):
//!   `bcsel(ieq(c, (0, 1, ..)), scalar, vec)`, the lanes' indices one
//!   `load_const`.
//!
//! The front end makes both as selects ([`Origin::LaneExtract`],
//! [`Origin::LaneInsert`]); [`lanes`] marks their compares and inner
//! selects not made, and [`Tx::lane_select`] builds Mesa's instructions at
//! the select. Refused by name: a lane of a swizzled vector (GLSL's
//! `ir_swizzle` of the vector is a `mov` of its own), and a select whose
//! values something else reads too.

use super::*;

/// A [`Origin::LaneExtract`] chain: its vector, the index's read, its
/// width, its inner selects and compares.
struct Extract {
    base: ValueId,
    index: Src,
    w: usize,
    sels: [ValueId; 3],
    eqs: [ValueId; 3],
}

/// The chain whose last select (the value read) is `r`.
fn extract(m: &Module<'_>, r: ValueId) -> Result<Extract, PassError> {
    let bad = || shape("a vector's lane at a run-time index of a shape the front end does not make");
    let mut x = Extract { base: ValueId(0), index: Src::id(ValueId(0)), w: 0, sels: [r; 3], eqs: [r; 3] };
    let mut cur = r;
    let mut n = 0;
    loop {
        let Some(&Op::Alu(AluOp::Bcsel, [c, lane, acc])) = m.def(cur) else { return Err(bad()) };
        if n == 3 {
            return Err(bad());
        }
        let Some(&Op::Alu(AluOp::Ieq, [i, k, _])) = m.def(c.val) else { return Err(bad()) };
        if !matches!(m.def(k.val), Some(&Op::ConstI32(kk)) if kk[usize::from(k.swizzle[0]) & 3] == n as i32) {
            return Err(bad());
        }
        if n == 0 {
            x.base = lane.val;
            x.index = i;
        } else if lane.val != x.base || i.val != x.index.val || i.swizzle[0] != x.index.swizzle[0] {
            return Err(bad());
        }
        /* lane `n` of the vector read in order: no swizzle of its own */
        if usize::from(lane.swizzle[0]) != n {
            return Err(shape(
                "a vector's lane at a run-time index of a swizzled vector (GLSL's ir_swizzle of it; not built)",
            ));
        }
        x.sels[n] = cur;
        x.eqs[n] = c.val;
        n += 1;
        if m.origin_of(acc.val) == Some(Origin::LaneExtract) {
            cur = acc.val;
            continue;
        }
        if acc.val != x.base || usize::from(acc.swizzle[0]) != n {
            return Err(bad());
        }
        x.w = n + 1;
        return Ok(x);
    }
}

/// A [`Origin::LaneInsert`] select `v`: the vector's read, the value, the
/// index's read and the compare, and the width.
struct Insert {
    old: Src,
    value: Src,
    index: Src,
    eq: ValueId,
    w: u8,
}

fn insert(m: &Module<'_>, v: ValueId) -> Result<Insert, PassError> {
    let bad = || shape("a write of a vector's lane at a run-time index of a shape the front end does not make");
    let Some(&Op::Alu(AluOp::Bcsel, [c, value, old])) = m.def(v) else { return Err(bad()) };
    let Some(&Op::Alu(AluOp::Ieq, [i, k, _])) = m.def(c.val) else { return Err(bad()) };
    let Some(&Op::LoadLocal { local, index: None, comps: w }) = m.def(old.val) else { return Err(bad()) };
    if !matches!(m.def(k.val), Some(&Op::ConstI32([0, 1, 2, 3]))) || !(2..=4).contains(&w) {
        return Err(bad());
    }
    /* the select is stored whole to the vector it reads */
    let stored = m.instrs.iter().any(|op| {
        matches!(*op, Op::StoreLocal { local: l, index: None, src, write_mask }
            if l == local && src.val == v && write_mask & ((1 << w) - 1) == (1 << w) - 1)
    });
    if !stored || (0..usize::from(w)).any(|j| usize::from(old.swizzle[j]) != j) {
        return Err(bad());
    }
    Ok(Insert { old, value, index: i, eq: c.val, w })
}

/// The lane selects before the walk ([`Tx::lane_select`] builds them): an
/// extract's compares and inner selects are [`Chain::Inner`], its vector
/// and index read once; an insert's compare is [`Chain::Inner`]. The
/// operands' values of both are made at the select, in glsl_to_nir's
/// order ([`Chain::Defer`] of the select).
pub(super) fn lanes(m: &Module<'_>, uses: &mut [u16], chain: &mut [Chain]) -> Result<(), PassError> {
    let shared = || shape("a vector's lane at a run-time index whose values something else reads too");
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        match m.origin_of(v) {
            Some(Origin::LaneExtract) => {
                /* the last select of its chain: no other select's rest */
                let inner = m.instrs.iter().enumerate().any(|(k, op)| {
                    matches!(*op, Op::Alu(AluOp::Bcsel, [_, _, r]) if r.val == v)
                        && m.origin_of(ValueId(k as u32)) == Some(Origin::LaneExtract)
                });
                if inner {
                    continue;
                }
                let x = extract(m, v)?;
                let n = x.w - 1;
                let (b, ix) = (x.base.0 as usize, x.index.val.0 as usize);
                if uses.get(b) != Some(&(x.w as u16))
                    || uses.get(ix) != Some(&(n as u16))
                    || x.eqs[..n].iter().any(|e| uses[e.0 as usize] != 1)
                    || x.sels[1..n].iter().any(|s| uses[s.0 as usize] != 1)
                {
                    return Err(shared());
                }
                for k in 0..n {
                    chain[x.eqs[k].0 as usize] = Chain::Inner;
                    if k > 0 {
                        chain[x.sels[k].0 as usize] = Chain::Inner;
                    }
                }
                uses[b] = 1;
                uses[ix] = 1;
                /* glsl_to_nir evaluates the vector, then the index, at the
                 * expression (after the statements before it) */
                for s in [x.base, x.index.val] {
                    defer_tree(m, uses, chain, s, v)?;
                }
            }
            Some(Origin::LaneInsert) => {
                let x = insert(m, v)?;
                if uses.get(x.eq.0 as usize) != Some(&1) || uses.get(i) != Some(&1) {
                    return Err(shared());
                }
                chain[x.eq.0 as usize] = Chain::Inner;
                for s in [x.old, x.value, x.index] {
                    defer_tree(m, uses, chain, s.val, v)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The values of `root` and what it is made of, each read once and made
/// nowhere else: [`Chain::Defer`] of the select `at`.
fn defer_tree(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], root: ValueId, at: ValueId) -> Result<(), PassError> {
    let mut stack = [root; 64];
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let v = stack[sp];
        let i = v.0 as usize;
        if super::int_bool::is_konst(m, v) {
            continue;
        }
        if uses.get(i) != Some(&1) || chain[i] != Chain::No {
            return Err(shape("a vector's lane at a run-time index whose operand is read elsewhere too"));
        }
        chain[i] = Chain::Defer(at.0);
        if let Some(&Op::Alu(a, s)) = m.def(v) {
            for x in &s[..a.arity()] {
                if sp == stack.len() {
                    return Err(shape("a vector's lane at a run-time index of more than 64 values"));
                }
                stack[sp] = x.val;
                sp += 1;
            }
        }
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The select `v` of a vector's lane ([`lanes`]): Mesa's instructions,
    /// its def. None for any other value.
    pub(super) fn lane_select(&mut self, v: ValueId) -> Result<Option<DefId>, PassError> {
        match self.m.origin_of(v) {
            Some(Origin::LaneExtract) => self.lane_extract(v).map(Some),
            Some(Origin::LaneInsert) => self.lane_insert(v).map(Some),
            _ => Ok(None),
        }
    }

    /// `nir_vector_extract(b, vec, c)` of a run-time `c`.
    fn lane_extract(&mut self, v: ValueId) -> Result<DefId, PassError> {
        let x = extract(self.m, v)?;
        let w = x.w as u8;
        for s in [x.base, x.index.val] {
            self.make_deferred(s, v)?;
        }
        let vec = self.value(x.base, w)?;
        let c = self.src(x.index, 1)?;
        let mark = self.mark(self.b.cursor);
        let mut lanes = [DefId::NONE; 4];
        for (k, l) in lanes.iter_mut().enumerate().take(x.w) {
            *l = self.b.alu_comps(NirOp::Mov, 1, &[AluSrc::swz(vec.def, &[vec.swz[k]])])?;
        }
        let out = self.select_half(&lanes[..x.w], c, 0, x.w)?;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(out)
    }

    /// `_nir_select_from_array_helper(b, lanes, c, start, end)`
    /// (nir_builder.h:946-960), its arguments made last to first.
    fn select_half(&mut self, lanes: &[DefId], c: AluSrc, start: usize, end: usize) -> Result<DefId, PassError> {
        if start == end - 1 {
            return Ok(lanes[start]);
        }
        let mid = start + (end - start) / 2;
        let upper = self.select_half(lanes, c, mid, end)?;
        let lower = self.select_half(lanes, c, start, mid)?;
        /* nir_ilt_imm: the constant at the index's bit size */
        let bits = self.b.sh.def(c.def).bits;
        let k = self.b.load_const(bits, &[mid as u64])?;
        let lt = self.b.alu(NirOp::Ilt, &[c, AluSrc::from(k)])?;
        Ok(self.b.alu(NirOp::Bcsel, &[AluSrc::from(lt), AluSrc::from(lower), AluSrc::from(upper)])?)
    }

    /// `nir_vector_insert(b, vec, scalar, c)` of a run-time `c`, its
    /// operands made first, in glsl_to_nir's order (vector, value, index).
    fn lane_insert(&mut self, v: ValueId) -> Result<DefId, PassError> {
        let x = insert(self.m, v)?;
        let mark = self.mark(self.b.cursor);
        for s in [x.old, x.value, x.index] {
            self.make_deferred(s.val, v)?;
        }
        let vec = self.src(x.old, x.w)?;
        let scalar = self.src(Src { val: x.value.val, swizzle: [x.value.swizzle[0]; 4] }, 1)?;
        let c = self.src(x.index, 1)?;
        if self.b.sh.def(scalar.def).bits != self.b.sh.def(vec.def).bits {
            return Err(shape(
                "a write of a vector's lane at a run-time index of a value of another bit size than the vector \
                 (not built)",
            ));
        }
        let bits = self.b.sh.def(c.def).bits;
        let ks = [0u64, 1, 2, 3];
        let k = self.b.load_const(bits, &ks[..usize::from(x.w)])?;
        let all = |s: AluSrc, w: u8| AluSrc::swz(s.def, &[s.swizzle[0]; 4][..usize::from(w)]);
        let eq = self.b.alu_comps(NirOp::Ieq, x.w, &[all(c, x.w), AluSrc::from(k)])?;
        let out = self.b.alu_comps(NirOp::Bcsel, x.w, &[AluSrc::from(eq), all(scalar, x.w), vec])?;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(out)
    }

    /// The values of `root`'s tree deferred to the select `at`
    /// ([`defer_tree`]), made here in their order.
    fn make_deferred(&mut self, root: ValueId, at: ValueId) -> Result<(), PassError> {
        let mut tree = [0u32; 64];
        let mut n = 0;
        let mut stack = [root; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp];
            if self.chain[v.0 as usize] != Chain::Defer(at.0) || tree[..n].contains(&v.0) {
                continue;
            }
            if n == tree.len() {
                return Err(shape("a vector's lane at a run-time index of more than 64 values"));
            }
            tree[n] = v.0;
            n += 1;
            if let Some(&Op::Alu(a, s)) = self.m.def(v) {
                for x in &s[..a.arity()] {
                    if sp < stack.len() {
                        stack[sp] = x.val;
                        sp += 1;
                    }
                }
            }
        }
        tree[..n].sort_unstable();
        for &k in &tree[..n] {
            self.chain[k as usize] = Chain::No;
            self.instr(ValueId(k))?;
        }
        Ok(())
    }
}
