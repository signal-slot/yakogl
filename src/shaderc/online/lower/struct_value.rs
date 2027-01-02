// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A member of a structure value that is no variable: `S(x, y).b`,
//! `f(x).b`, `(s = t).b`, `(c ? s : t).b`, `(x, s).b`, and a member of such a
//! member (`f(x).t.b`).
//!
//! The value fills a run of slots of its own ([`Lower::struct_fill`]), as
//! GLSL's `<name>_retval` and `assignment_tmp` do, and the member is read
//! from it. `value.b` is the syntax of a swizzle too, so a structure must
//! not reach the swizzle's reading: a member named `x` would be the first
//! member's value.
//!
//! And a whole structure that is an element at a run-time index, `x[i]`:
//! assigned ([`Lower::struct_assign_indexed`]) and read
//! ([`Lower::copy_struct_indexed`]) leaf by leaf through the index.
//!
//! And an `out` or `inout` argument below a run-time index, `g(x[i])`,
//! `g(x[i].t)`, `g(m[i][1])`: "evaluated once" and written when the function
//! returns (GLSL ES 3.00, section 6.1.1). The parameter's slots are the
//! temporary; which slots the argument can be and the values of its indices
//! are taken before the call ([`Element`]), since the function may change
//! what the indices read.

use super::*;

/// The element of a local that a chain denotes through run-time indices.
#[derive(Clone, Copy)]
pub(super) struct Element<'a> {
    /// The element at index 0 of each: all have its shape.
    pub(super) first: Local<'a>,
    /// The first slot of each element, the last index the fastest.
    ids: &'a [ir::LocalId],
    /// Each index's value and the length it selects among.
    dims: &'a [(Src, u8)],
}

impl<'a> Element<'a> {
    /// Element `k`.
    fn at(&self, k: usize) -> Local<'a> {
        Local { id: self.ids[k], ..self.first }
    }
}

impl<'a> Lower<'_, 'a> {
    /// The slots of the member `field` of the structure value `base`, filled
    /// here; `None` when `base` is no such value.
    pub(super) fn struct_value_member(
        &mut self,
        base: ExprId,
        field: &'a str,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<Local<'a>>> {
        let ty = self.types.of(base);
        let (BaseType::Struct(sname), false) = (ty.base, ty.is_array()) else { return Ok(None) };
        let run = match *self.ast.expr(base) {
            Expr::Call { .. } | Expr::Assign(..) | Expr::Select(..) | Expr::Comma(..) => {
                let line = self.line;
                let run = self.struct_run(sname, sname, line)?;
                let id = ir::LocalId(self.locals.len() as u32);
                self.push_struct_slots(sname, sname, line, 0)?;
                let tmp = Local { name: "", id, comps: 1, run, value: None };
                self.struct_fill(base, tmp, ty.base, sname, out)?;
                tmp
            }
            Expr::Field(b, f) => match self.struct_value_member(b, f, out)? {
                Some(m) => m,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        match self.struct_member(run, ty.base, field) {
            Some(m) => Ok(Some(m)),
            None => Err(self.err(field, "this struct has no such member")),
        }
    }

    /// The assignment `e` of a structure whose value is read: made, and its
    /// left-hand side `lhs` left to be read as the value. That is the value
    /// assigned as long as `lhs` names the same slots after the assignment as
    /// before it. Through a run-time index it may not, so the slots the value
    /// was assigned from are given back to be read instead.
    pub(super) fn assign_whole(
        &mut self,
        e: ExprId,
        lhs: ExprId,
        sname: &'a str,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<ir::LocalId>> {
        if self.local_chain(lhs, &[])?.is_some() {
            self.expr_statement(e, out)?;
            return Ok(None);
        }
        if let Expr::Assign(None, _, rhs) = *self.ast.expr(e) {
            if let Some(from) = self.struct_assign_indexed(lhs, rhs, sname, out)? {
                return Ok(Some(from));
            }
        }
        Err(self.err("=", "an assignment to this used as a value is not lowered yet"))
    }

    /// The run-time indices of `e`, a structure `sname` that a chain over a
    /// local denotes through at least one of them (`x[i]`, `s.a[i].b`), and
    /// the structure's leaves. `None`, and nothing emitted, for anything else.
    #[allow(clippy::type_complexity)]
    fn indexed_struct(
        &mut self,
        e: ExprId,
        sname: &'a str,
    ) -> R<'a, Option<(AVec<'a, (ExprId, u8)>, AVec<'a, Leaf<'a>>)>> {
        let mut dyns: AVec<(ExprId, u8)> = AVec::new();
        if !self.chain_dyn_indices(e, &mut dyns)? || dyns.is_empty() {
            return Ok(None);
        }
        let mut first: AVec<(ExprId, u8)> = AVec::new();
        for &(idx, _) in dyns.as_slice() {
            first.push(self.a, (idx, 0))?;
        }
        let mut leaves: AVec<Leaf<'a>> = AVec::new();
        self.struct_leaf_list(sname, "", 0, &mut leaves)?;
        let of_leaves = |l: Local| matches!(l.run, Run::Struct(n) if usize::from(n) == leaves.len());
        Ok(self.local_chain(e, first.as_slice())?.is_some_and(of_leaves).then_some((dyns, leaves)))
    }

    /// `x[i] = e;` of the structure `sname` through a run-time index: each
    /// leaf assigned through the same index, as `x[i].a = ..` is. The index
    /// is evaluated first (GLSL ES 3.00, section 5.8) and once, then `e` as a
    /// whole, in slots of its own unless it is a variable. A variable may be
    /// an element of `x`: writing one leaf changes no other, so each is read
    /// before it can change. The slots `e` was read from, or `None` when `lhs`
    /// is no such element.
    #[inline(never)]
    pub(super) fn struct_assign_indexed(
        &mut self,
        lhs: ExprId,
        e: ExprId,
        sname: &'a str,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<ir::LocalId>> {
        let Some((dyns, leaves)) = self.indexed_struct(lhs, sname)? else { return Ok(None) };
        let idx = self.chain_index_values(dyns.as_slice(), out)?;
        let from = self.struct_temp(e, sname, out)?;
        let mut forced: AVec<(ExprId, u8)> = AVec::new();
        for (k, lf) in leaves.as_slice().iter().enumerate() {
            let local = ir::LocalId(from.0 + k as u32);
            let v = self.push_instr(Op::LoadLocal { local, index: None, comps: lf.comps })?;
            out.push(self.a, Node::Instr(ir::InstrId(v.0)))?;
            let part = Part::Leaf { k: k as u8, comps: lf.comps };
            if !self.chain_write_at(lhs, Src::id(v), part, dyns.as_slice(), idx.as_slice(), &mut forced, None, out)? {
                return Err(self.err("[]", "assignment to this is not lowered yet"));
            }
        }
        Ok(Some(from))
    }

    /// Copy the structure `sname` that `src` names through a run-time index
    /// into the slots from `dst`, leaf by leaf, the index evaluated once.
    /// `false` when `src` is no such element.
    #[inline(never)]
    pub(super) fn copy_struct_indexed(
        &mut self,
        sname: &'a str,
        dst: ir::LocalId,
        src: ExprId,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, bool> {
        let Some((dyns, leaves)) = self.indexed_struct(src, sname)? else { return Ok(false) };
        let idx = self.chain_index_values(dyns.as_slice(), out)?;
        let mut forced: AVec<(ExprId, u8)> = AVec::new();
        for (k, lf) in leaves.as_slice().iter().enumerate() {
            let part = Part::Leaf { k: k as u8, comps: lf.comps };
            let v = self.chain_read_at(src, lf.comps, part, dyns.as_slice(), idx.as_slice(), &mut forced, out)?;
            let Some(v) = v else { return Err(self.err("[]", "reading this is not lowered yet")) };
            let d =
                Local { name: "", id: ir::LocalId(dst.0 + k as u32), comps: lf.comps, run: Run::Single, value: None };
            self.store_local(d, v, out)?;
        }
        Ok(true)
    }

    /// Whether the chain `e` over a local, with the run-time indices `dyns`,
    /// denotes one whole slot, which [`Lower::chain_write`] takes, and not a
    /// lane of one. Nothing is emitted.
    #[inline(never)]
    pub(super) fn chain_names_slot(&mut self, e: ExprId, dyns: &[(ExprId, u8)]) -> R<'a, bool> {
        let mut first: AVec<(ExprId, u8)> = AVec::new();
        for &(idx, _) in dyns {
            first.push(self.a, (idx, 0))?;
        }
        let l = self.local_chain(e, first.as_slice())?;
        first.release(self.a);
        Ok(l.is_some_and(|l| l.run == Run::Single && l.value.is_none()))
    }

    /// Whether the chain `e` goes through a structure, or on from an element
    /// of an array of matrices to its columns (`ms[i][1]`, `ms[i][1].x`): what
    /// it denotes is no element or column of the variable itself.
    pub(super) fn chain_nests(&self, mut e: ExprId) -> bool {
        if self.chain_has_struct(e) {
            return true;
        }
        while let Expr::Field(b, _) | Expr::Index(b, _) = *self.ast.expr(e) {
            let ty = self.types.of(b);
            if matches!(ty.base, BaseType::Mat(..)) && !ty.is_array() && matches!(*self.ast.expr(b), Expr::Index(..)) {
                return true;
            }
            e = b;
        }
        false
    }

    /// The destination `lhs` of an assignment that is lanes of a vector
    /// (`.yx`, `.x`, `[k]`) below a run-time index that [`Lower::resolve_lref`]
    /// does not take: of a structure (`x[i].w[j].yx`, `x[i].v[k]`), of an
    /// element of a matrix array (`ms[i][1].x`) or of a swizzle (`a[i].yx[0]`).
    /// `None`, and nothing emitted, for anything else.
    #[inline(never)]
    pub(super) fn indexed_lanes(&mut self, lhs: ExprId, out: &mut AVec<'a, Node>) -> R<'a, Option<LRef<'a>>> {
        let (Expr::Field(b, _) | Expr::Index(b, _)) = *self.ast.expr(lhs) else { return Ok(None) };
        let ty = self.types.of(b);
        let vector = matches!(ty.base, BaseType::Vec(_) | BaseType::IVec(_) | BaseType::UVec(_) | BaseType::BVec(_));
        if ty.is_array() || !vector || !(self.chain_nests(b) || self.chosen_swizzle(b)?) {
            return Ok(None);
        }
        if self.slot_of_known_array(b)? {
            return Ok(None);
        }
        self.resolve_lref_through(lhs, true, out)
    }

    /// Whether the vector `b` is a swizzle below a run-time index (`a[i].yx`).
    fn chosen_swizzle(&self, b: ExprId) -> R<'a, bool> {
        let swizzle =
            matches!(*self.ast.expr(b), Expr::Field(v, _) if !matches!(self.types.of(v).base, BaseType::Struct(_)));
        let mut dyns: AVec<(ExprId, u8)> = AVec::new();
        let chosen = swizzle && self.chain_dyn_indices(b, &mut dyns)? && !dyns.is_empty();
        dyns.release(self.a);
        Ok(chosen)
    }

    /// The lane `[idx]` of a swizzle of `n` lanes, which writes the lanes
    /// `lanes` of a slot ([`LaneSel::Swz`]).
    #[inline(never)]
    pub(super) fn lane_of_swizzle(
        &mut self,
        lanes: [Option<u8>; 4],
        idx: ExprId,
        n: u8,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, LaneSel> {
        /* the slot's lane that is the swizzle's lane j */
        let at = |j: u8| lanes.iter().position(|&l| l == Some(j)).unwrap_or(0) as u8;
        match self.pure_index(idx) {
            Some(k) if (0..i64::from(n)).contains(&k) => return Ok(LaneSel::At(at(k as u8))),
            Some(_) => return Err(self.err("[]", "index out of range")),
            None => {}
        }
        let i = self.index_value(idx, out)?;
        let of = self.int_const(core::array::from_fn(|j| i32::from(at(j as u8))), out)?;
        let els: [Src; 4] = core::array::from_fn(|j| lane_of(of, j as u8));
        let lane = self.select_among(&els[..usize::from(n)], i, 1, out)?;
        Ok(LaneSel::Dyn(Src { val: lane.val, swizzle: [lane.swizzle[0]; 4] }))
    }

    /// Whether the vector `b` is a slot known here, or an element of an array
    /// or a column of a matrix that is: [`Lower::resolve_lref`] takes lanes of
    /// these, at any index.
    fn slot_of_known_array(&mut self, b: ExprId) -> R<'a, bool> {
        let of = match *self.ast.expr(b) {
            Expr::Index(array, _) => array,
            _ => b,
        };
        Ok(self.local_chain(of, &[])?.is_some())
    }

    /// The [`LRef`] of the destination of a step or a compound assignment: a
    /// slot, or lanes of one, of a local, also below a run-time index that is
    /// not the last one when the chain goes through a structure (`s[i].n`,
    /// `s[i].p.yx`) or an element of a matrix array (`ms[i][1]`).
    pub(super) fn resolve_place(&mut self, e: ExprId, out: &mut AVec<'a, Node>) -> R<'a, Option<LRef<'a>>> {
        self.resolve_lref_through(e, self.chain_nests(e), out)
    }

    /// The compound assignment `e`, `lhs op= rhs`, with `lhs` resolved once,
    /// read and written, and the value written. Only for a destination the
    /// arms of [`Lower::expr_statement`] do not take, since they evaluate its
    /// index again or name one slot: lanes of a vector at a run-time index
    /// (`a[i].yx`, `s[i].p[k]`), and an element whose index is no plain
    /// variable (`a[i + 1]`). If the `value` is read, also a lane at such an
    /// index (`v[i + 1]`). `None`, and nothing emitted, for anything else:
    /// the `value` of `a[i++].yx += v` is [`Lower::assignment_value`]'s, which
    /// resolves the destination once too and reads it again.
    #[inline(never)]
    pub(super) fn compound_in_place(
        &mut self,
        e: ExprId,
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
        value: bool,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<Src>> {
        let (Expr::Field(b, _) | Expr::Index(b, _)) = *self.ast.expr(lhs) else { return Ok(None) };
        let ty = self.types.of(b);
        let vector = matches!(ty.base, BaseType::Vec(_) | BaseType::IVec(_) | BaseType::UVec(_) | BaseType::BVec(_));
        let lanes = vector && !ty.is_array();
        let mut dyns: AVec<(ExprId, u8)> = AVec::new();
        let chosen = self.chain_dyn_indices(if lanes { b } else { lhs }, &mut dyns)? && !dyns.is_empty();
        dyns.release(self.a);
        let rereads = self.lvalue_rereads_cleanly(lhs);
        if rereads && !(chosen && lanes) || !(chosen || value) {
            return Ok(None);
        }
        if value && rereads && self.has_side_effects(lhs, 0) && self.slot_of_known_array(b)? {
            return Ok(None);
        }
        let Some(r) = self.resolve_place(lhs, out)? else { return Ok(None) };
        let old = self.load_lref(r, out)?;
        let outer = self.held.replace((lhs, old));
        let v = self.binary(e, op, lhs, rhs, out);
        self.held = outer;
        let v = v?;
        self.store_lref(r, v, out)?;
        Ok(Some(v))
    }

    /// Where the `out` or `inout` argument `arg` of a call to `name` is
    /// written back to, for a parameter of the shape `run`: an element or a
    /// lane of a variable, its indices evaluated here.
    #[inline(never)]
    pub(super) fn out_place(
        &mut self,
        name: &'a str,
        arg: ExprId,
        run: Run,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, &'a LRef<'a>> {
        let r = match run {
            Run::Single => self.resolve_lref_through(arg, true, out)?,
            _ => self.indexed_place(arg, run, out)?,
        };
        match r {
            Some(r) => Ok(&self.a.alloc_copy(&[r])?[0]),
            None => Err(self.err(name, "an out argument that is not a variable is not lowered yet")),
        }
    }

    /// The element of the shape `run` that `e`, a chain over a local, denotes
    /// through at least one run-time index, the indices evaluated here.
    /// `None`, and nothing emitted, for anything else.
    #[inline(never)]
    pub(super) fn indexed_place(&mut self, e: ExprId, run: Run, out: &mut AVec<'a, Node>) -> R<'a, Option<LRef<'a>>> {
        let mut dyns: AVec<(ExprId, u8)> = AVec::new();
        if !self.chain_dyn_indices(e, &mut dyns)? || dyns.is_empty() {
            return Ok(None);
        }
        let mut forced: AVec<(ExprId, u8)> = AVec::new();
        for &(idx, _) in dyns.as_slice() {
            forced.push(self.a, (idx, 0))?;
        }
        let first = self.local_chain(e, forced.as_slice())?;
        let Some(first) = first.filter(|l| l.run == run && l.value.is_none()) else { return Ok(None) };
        let idx = self.chain_index_values(dyns.as_slice(), out)?;
        let mut dims: AVec<(Src, u8)> = AVec::new();
        for (&v, &(_, n)) in idx.as_slice().iter().zip(dyns.as_slice()) {
            dims.push(self.a, (v, n))?;
        }
        let count: usize = dyns.as_slice().iter().map(|d| usize::from(d.1)).product();
        let ids = self.a.alloc_filled(count, first.id)?;
        for (k, id) in ids.iter_mut().enumerate() {
            let mut rest = k;
            for (f, &(_, n)) in forced.as_mut_slice().iter_mut().zip(dyns.as_slice()).rev() {
                f.1 = (rest % usize::from(n)) as u8;
                rest /= usize::from(n);
            }
            if let Some(l) = self.local_chain(e, forced.as_slice())? {
                *id = l.id;
            }
        }
        let dims = self.a.alloc_copy(dims.as_slice())?;
        Ok(Some(LRef { slots: SlotSel::Element(Element { first, ids, dims }), lane: LaneSel::All }))
    }

    /// Slot `j` of a run, at its own width: a structure's leaves differ.
    fn slot_at(&self, l: Local<'a>, j: u8) -> Local<'a> {
        let s = l.column(j);
        Local { comps: self.locals.as_slice()[s.id.0 as usize].ty.comps, ..s }
    }

    fn load_slot(&mut self, l: Local<'a>, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let v = self.push_instr(Op::LoadLocal { local: l.id, index: None, comps: l.comps })?;
        out.push(self.a, Node::Instr(ir::InstrId(v.0)))?;
        Ok(Src::id(v))
    }

    /// Slot `j` of the element: of every one it can be, and a select per
    /// index.
    #[inline(never)]
    pub(super) fn load_element(&mut self, e: Element<'a>, j: u8, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let comps = self.slot_at(e.first, j).comps;
        let mut vals: AVec<Src> = AVec::new();
        for k in 0..e.ids.len() {
            let slot = self.slot_at(e.at(k), j);
            let v = self.load_slot(slot, out)?;
            vals.push(self.a, v)?;
        }
        for &(idx, n) in e.dims.iter().rev() {
            let mut chosen: AVec<Src> = AVec::new();
            for els in vals.as_slice().chunks(usize::from(n)) {
                let v = self.select_among(els, idx, comps, out)?;
                chosen.push(self.a, v)?;
            }
            vals = chosen;
        }
        match vals.as_slice() {
            [v] => Ok(*v),
            _ => Err(self.err("[]", "indexing nothing")),
        }
    }

    /// Write `vals` to the slots of the element, or to the lanes `lane` of its
    /// one: every element it can be takes them where each index is its own
    /// and keeps its value elsewhere.
    #[inline(never)]
    pub(super) fn store_element(
        &mut self,
        e: Element<'a>,
        lane: LaneSel,
        vals: &[Src],
        out: &mut AVec<'a, Node>,
    ) -> R<'a, ()> {
        for k in 0..e.ids.len() {
            let mut cond = None;
            let mut stride = e.ids.len();
            for &(idx, n) in e.dims {
                stride /= usize::from(n);
                let kc = self.int_const([(k / stride % usize::from(n)) as i32; 4], out)?;
                let eq = self.alu_w(ir::AluOp::Ieq, [idx, kc, kc], 1, out)?;
                let eq = Src { val: eq.val, swizzle: [eq.swizzle[0]; 4] };
                /* one lane, for every lane of a slot */
                let c = self.and_bools(cond, eq, out)?;
                cond = Some(Src { val: c.val, swizzle: [c.swizzle[0]; 4] });
            }
            for (j, &v) in vals.iter().enumerate() {
                let slot = self.slot_at(e.at(k), j as u8);
                self.store_into_slot(slot, lane, v, cond, out)?;
            }
        }
        Ok(())
    }

    /// The copy in of an `inout` argument: `r` into the slots of `param`.
    #[inline(never)]
    pub(super) fn copy_in_place(&mut self, param: Local<'a>, r: &LRef<'a>, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        let (SlotSel::Element(e), false) = (r.slots, param.run == Run::Single) else {
            let v = self.load_lref(*r, out)?;
            return self.store_local(param, v, out);
        };
        for j in 0..param.run.slots() {
            let v = self.load_element(e, j, out)?;
            self.store_local(self.slot_at(param, j), v, out)?;
        }
        Ok(())
    }

    /// The copy back of an `out` or `inout` argument: the slots of `param`
    /// into `r`.
    #[inline(never)]
    pub(super) fn copy_back_place(&mut self, param: Local<'a>, r: &LRef<'a>, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        let (SlotSel::Element(e), false) = (r.slots, param.run == Run::Single) else {
            let v = self.load_slot(param, out)?;
            return self.store_lref(*r, v, out);
        };
        let mut vals: AVec<Src> = AVec::new();
        for j in 0..param.run.slots() {
            let v = self.load_slot(self.slot_at(param, j), out)?;
            vals.push(self.a, v)?;
        }
        self.store_element(e, LaneSel::All, vals.as_slice(), out)
    }
}

/// Each value is worked out from the source by hand: a test that compares
/// the IR with what is made of it does not see a wrong IR.
#[cfg(test)]
mod tests {
    use super::super::self_read::tests::position;

    const HEAD: &str = "attribute vec4 v; attribute vec4 w;";

    /// `v` is (1, 2, 3, 4) and `w` (5, 6, 7, 8).
    fn check(decls: &str, body: &str, want: [f32; 4]) {
        assert_eq!(position(&std::format!("{HEAD} {decls} void main() {{ {body} }}")), want, "{decls} {body}");
    }

    /// The members' names: letters of a swizzle in and out of its order, and
    /// none.
    const NAMES: [[&str; 2]; 5] = [["x", "y"], ["y", "x"], ["a", "b"], ["b", "r"], ["num", "val"]];

    /// Both members of a structure value, whatever they are called.
    #[test]
    fn a_member_of_a_structure_value_is_read_by_its_name() {
        for [p, q] in NAMES {
            let decls = std::format!(
                "struct S {{ float {p}; float {q}; }}; S f(float k) {{ return S(k, k + 1.0); }} \
                 S g(S s) {{ s.{p} = 9.0; return s; }}"
            );
            let s = "S s = S(v.x, v.y); S t = S(v.z, v.w);";
            for (value, want) in [
                ("S(v.w, w.x)", [4.0, 5.0]),
                ("f(w.y)", [6.0, 7.0]),
                ("g(t)", [9.0, 4.0]),
                ("(s = S(v.w, w.x))", [4.0, 5.0]),
                ("(s = t)", [3.0, 4.0]),
                ("(s = f(w.y))", [6.0, 7.0]),
                ("(s = t = S(w.z, w.w))", [7.0, 8.0]),
                ("(v.x < v.y ? s : t)", [1.0, 2.0]),
                ("(v.y < v.x ? s : S(w.x, v.x))", [5.0, 1.0]),
                ("(s = v.y < v.x ? s : t)", [3.0, 4.0]),
                ("(v.x, t)", [3.0, 4.0]),
                ("(s.{p} = 8.0, s)", [8.0, 2.0]),
            ] {
                let value = value.replace("{p}", p);
                check(
                    &decls,
                    &std::format!(
                        "{s} float i = {value}.{p}; float j = {value}.{q}; gl_Position = vec4(i, j, w.x, w.y);"
                    ),
                    [want[0], want[1], 5.0, 6.0],
                );
            }
        }
    }

    /// The variable assigned has the whole value afterwards, and a later
    /// assignment does not change the value read.
    #[test]
    fn an_assignment_read_as_a_value_is_made_whole() {
        for [p, q] in NAMES {
            let decls = std::format!("struct S {{ float {p}; float {q}; }};");
            for (body, want) in [
                ("float r = (s = S(v.z, v.x)).{q}; gl_Position = vec4(r, s.{p}, s.{q}, w.x);", [1.0, 3.0, 1.0, 5.0]),
                ("float r = (s = S(s.{q}, s.{p})).{p}; gl_Position = vec4(r, s.{p}, s.{q}, w.x);", [2.0, 2.0, 1.0, 5.0]),
                (
                    "float r = (s = S(v.z, v.w)).{p} + (s = S(w.x, w.y)).{q}; gl_Position = vec4(r, s.{p}, s.{q}, w.x);",
                    [9.0, 5.0, 6.0, 5.0],
                ),
                ("S t = s = S(v.z, v.w); s.{p} = 0.0; gl_Position = vec4(t.{p}, t.{q}, s.{p}, s.{q});", [3.0, 4.0, 0.0, 4.0]),
                ("S e[2]; float r = (e[1] = S(v.z, v.w)).{q}; gl_Position = vec4(r, e[1].{p}, e[1].{q}, w.x);", [4.0, 3.0, 4.0, 5.0]),
            ] {
                let body = body.replace("{p}", p).replace("{q}", q);
                check(&decls, &std::format!("S s = S(v.x, v.y); {body}"), want);
            }
        }
    }

    /// A member of a member, a vector member and a swizzle of it, and an
    /// element of an array of structures.
    #[test]
    fn a_member_of_a_member_of_a_structure_value() {
        let d = "struct T { float y; vec2 x; }; struct S { float x; T y; }; \
                 S f(vec4 k) { return S(k.x, T(k.y, k.zw)); }";
        let put = "gl_Position = vec4(r, w.x, w.y);";
        check(d, &std::format!("vec2 r = f(v).y.x; {put}"), [3.0, 4.0, 5.0, 6.0]);
        check(d, &std::format!("vec2 r = f(v).y.x.yx; {put}"), [4.0, 3.0, 5.0, 6.0]);
        check(d, &std::format!("vec2 r = vec2(f(v).y.y, f(v).x); {put}"), [2.0, 1.0, 5.0, 6.0]);
        check(d, "S s; vec2 r = (s = f(w)).y.x; gl_Position = vec4(r, s.x, s.y.y);", [7.0, 8.0, 5.0, 6.0]);
        check(
            d,
            "S s = f(v); vec2 r = (s.y = T(w.x, w.zw)).x; gl_Position = vec4(r, s.x, s.y.y);",
            [7.0, 8.0, 1.0, 5.0],
        );
        check(
            "struct S { float y; float x; };",
            "S e[2]; e[0] = S(v.x, v.y); e[1] = S(v.z, v.w); \
             gl_Position = vec4(e[1].x, e[1].y, e[0].x, (v.x, e[1]).x);",
            [4.0, 3.0, 2.0, 4.0],
        );
    }
}
