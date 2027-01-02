// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! A matrix that is the value of an assignment or of a sequence (`a = b = c`,
//! `(i++, m)`), and a matrix below a run-time index as the destination of an
//! assignment or a step (`ms[i] += n`, `ms[i]++`, `s[i + 1].m *= 2.0`).
//!
//! A matrix value is its columns ([`Lower::matrix_value`]). Those of an
//! assignment are the columns it stored: the destination is not read again,
//! so its indices are evaluated once. A destination below a run-time index is
//! resolved once ([`Lower::indexed_place`]), its indices first (GLSL ES 3.00,
//! section 5.8), then read and written through that.

use super::struct_value::Element;
use super::*;

/// A matrix destination, its indices evaluated.
#[derive(Clone, Copy)]
enum Place<'a> {
    /// A matrix known here.
    Known(Local<'a>),
    /// One of several, at run-time indices.
    Chosen(Element<'a>),
}

impl<'a> Lower<'_, 'a> {
    /// The value of the matrix assignment `e`, which is made here.
    #[inline(never)]
    pub(super) fn matrix_assignment(&mut self, e: ExprId, n: u8, out: &mut AVec<'a, Node>) -> R<'a, [Src; 4]> {
        let Expr::Assign(op, lhs, rhs) = *self.ast.expr(e) else {
            return Err(self.err("=", "this matrix expression is not lowered yet"));
        };
        let kept = self.kept_indices.len();
        self.keep_indices(op, lhs, rhs, false, out)?;
        let cols = match op {
            /* the statement, its right side made already */
            None => {
                let cols = self.matrix_value(rhs, n, out)?;
                let outer = self.held_columns.replace((rhs, cols));
                let made = self.expr_statement(e, out);
                self.held_columns = outer;
                made?;
                cols
            }
            Some(op) => match self.matrix_compound(op, lhs, rhs, n, out)? {
                Some(cols) => cols,
                None => return Err(self.err("=", "this matrix assignment is not lowered yet")),
            },
        };
        self.kept_indices.truncate(kept);
        Ok(cols)
    }

    /// `lhs op= rhs` of a matrix of `n` columns, a local: the columns stored.
    /// The destination is resolved and read before `rhs` is evaluated.
    /// `None`, and nothing emitted, when `lhs` is no such matrix.
    #[inline(never)]
    pub(super) fn matrix_compound(
        &mut self,
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
        n: u8,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<[Src; 4]>> {
        let Some(place) = self.matrix_place(lhs, n, out)? else { return Ok(None) };
        let old = self.load_matrix(place, n, out)?;
        let outer = self.held_columns.replace((lhs, old));
        let cols = self.matrix_binary(op, lhs, rhs, n, out);
        self.held_columns = outer;
        let cols = cols?;
        self.store_matrix(place, &cols, n, out)?;
        if let Place::Known(_) = place {
            self.mark_columns(n, None);
        }
        Ok(Some(cols))
    }

    /// The step `op` of the matrix `target` of `n` columns below a run-time
    /// index: its columns before and after. `None`, and nothing emitted, for
    /// any other matrix ([`Lower::step_by_one`] steps one known here).
    #[inline(never)]
    #[allow(clippy::type_complexity)]
    pub(super) fn step_chosen_matrix(
        &mut self,
        op: UnOp,
        target: ExprId,
        n: u8,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<([Src; 4], [Src; 4])>> {
        if self.local_chain(target, &[])?.is_some() {
            return Ok(None);
        }
        let Some(place) = self.matrix_place(target, n, out)? else { return Ok(None) };
        let rows = self.rows_of(target);
        let old = self.load_matrix(place, n, out)?;
        let one = self.const_value([1.0; 4], out)?;
        let step = match op {
            UnOp::PreInc | UnOp::PostInc => one,
            _ => self.alu_l(ir::AluOp::Fneg, [one, one, one], rows, out)?,
        };
        let mut new = old;
        for c in new.iter_mut().take(usize::from(n)) {
            *c = self.alu_w(ir::AluOp::Fadd, [*c, step, step], rows, out)?;
            self.set_origin(c.val, ir::Origin::IncDec);
        }
        self.store_matrix(place, &new, n, out)?;
        Ok(Some((old, new)))
    }

    fn matrix_place(&mut self, e: ExprId, n: u8, out: &mut AVec<'a, Node>) -> R<'a, Option<Place<'a>>> {
        if let Some(l) = self.local_chain(e, &[])? {
            return Ok((l.run == Run::Matrix(n)).then_some(Place::Known(l)));
        }
        Ok(match self.indexed_place(e, Run::Matrix(n), out)? {
            Some(LRef { slots: SlotSel::Element(x), .. }) => Some(Place::Chosen(x)),
            _ => None,
        })
    }

    fn load_matrix(&mut self, p: Place<'a>, n: u8, out: &mut AVec<'a, Node>) -> R<'a, [Src; 4]> {
        let x = match p {
            Place::Known(l) => return self.columns_of(l, n, out),
            Place::Chosen(x) => x,
        };
        let mut cols = [Src::id(ValueId(0)); 4];
        for (j, c) in cols.iter_mut().enumerate().take(usize::from(n)) {
            *c = self.load_element(x, j as u8, out)?;
        }
        Ok(cols)
    }

    fn store_matrix(&mut self, p: Place<'a>, cols: &[Src; 4], n: u8, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        match p {
            Place::Known(l) => self.store_columns(l, cols, out),
            Place::Chosen(x) => self.store_element(x, LaneSel::All, &cols[..usize::from(n)], out),
        }
    }

    /// Whether evaluating `e` assigns or steps a whole matrix, or evaluates a
    /// sequence whose value is a matrix, outside the functions it calls. A
    /// product evaluates the columns of such an operand first and once: it
    /// reads the columns of any other once for each column of the result, and
    /// those of a matrix after the vector.
    pub(super) fn writes_matrix(&self, mut e: ExprId) -> bool {
        let matrix = |x: ExprId| matches!(self.types.of(x).base, BaseType::Mat(..));
        /* a chain of operators nests to the left without a limit; the
         * parser bounds the rest */
        while let Expr::Binary(_, l, r) = *self.ast.expr(e) {
            if self.writes_matrix(r) {
                return true;
            }
            e = l;
        }
        match *self.ast.expr(e) {
            Expr::Assign(_, x, _)
            | Expr::Comma(_, x)
            | Expr::Unary(UnOp::PreInc | UnOp::PreDec | UnOp::PostInc | UnOp::PostDec, x)
                if matrix(x) =>
            {
                return true
            }
            Expr::Call { args, .. } | Expr::ArrayCtor { args, .. } => {
                return args.indices().any(|i| self.writes_matrix(self.ast.expr_ids[i]));
            }
            _ => {}
        }
        let mut c = [ExprId(0); 3];
        let n = self.expr_children(e, &mut c);
        c[..n].iter().any(|&x| self.writes_matrix(x))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An output that is only written has no local to read: the value of its
    /// assignment is what it stored.
    #[test]
    fn a_matrix_output_is_assigned_in_a_chain() {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let src = "attribute vec4 v; varying mat2 w; void main() { mat2 m; m = w = mat2(v); gl_Position = vec4(m[1], m[0]); }";
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("{} at {:?}", e.msg, e.tok));
        let m = &l.module;
        let (mut output, mut variable) = (std::vec![], std::vec![]);
        for op in m.instrs {
            match *op {
                Op::StoreOutput { slot: ir::IoSlot::Varying(k), src } => output.push((k, src)),
                Op::StoreLocal { local, src, .. } if m.locals[local.0 as usize].name == "m" => {
                    variable.push((variable.len() as u8, src));
                }
                _ => {}
            }
        }
        assert_eq!(output.len(), 2);
        assert_eq!(output, variable);
    }
}
