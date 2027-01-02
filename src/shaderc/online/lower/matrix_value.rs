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
//!
//! An operand of a matrix operation that writes a variable is evaluated once,
//! the left operand first ([`Lower::evaluated_once`]).

use super::self_read::any_expr;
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

    /// Whether an operand of a matrix operation is evaluated at its place and
    /// once because of what evaluating `e` does: it writes a variable, itself
    /// or in a function it calls, or is a sequence whose value is a matrix. A
    /// product reads the columns of any other left operand once for each
    /// column of the result, and those of a matrix after the vector.
    ///
    /// A called function writes when it assigns a global or a built-in
    /// output, or one it calls does; its own variables are not seen here. A
    /// `discard` is the same made twice.
    pub(super) fn evaluated_once(&self, e: ExprId) -> R<'a, bool> {
        let mut bodies: AVec<'a, StmtId> = AVec::new();
        let mut found = self.operand_writes(e, &mut bodies)?;
        let mut k = 0;
        while let (false, Some(&body)) = (found, bodies.as_slice().get(k)) {
            k += 1;
            let mut r = Ok(());
            found = any_expr(self.ast, body, &mut |x| {
                self.node_writes(x, true, &mut bodies).unwrap_or_else(|e| {
                    r = Err(e);
                    true
                })
            });
            r?;
        }
        bodies.release(self.a);
        Ok(found)
    }

    /// Evaluate the indices of the uniform matrix `m` (`us[i++]`) and keep
    /// their values, if one of them writes a variable: each column is read
    /// through them. The caller truncates [`Lower::kept_indices`].
    #[inline(never)]
    pub(super) fn keep_column_indices(&mut self, m: ExprId, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        let mut dyns: AVec<'a, ExprId> = AVec::new();
        self.run_time_indices(m, &mut dyns)?;
        let mut writes = false;
        for &idx in dyns.as_slice() {
            writes = writes || self.evaluated_once(idx)?;
        }
        if writes {
            for &idx in dyns.as_slice() {
                let v = self.index_value(idx, out)?;
                self.kept_indices.push(self.a, (idx, v))?;
            }
        }
        dyns.release(self.a);
        Ok(())
    }

    /// [`Lower::evaluated_once`] outside the functions `e` calls, whose
    /// bodies are added to `bodies`.
    fn operand_writes(&self, mut e: ExprId, bodies: &mut AVec<'a, StmtId>) -> R<'a, bool> {
        let any = |ids: &[ExprId], bodies: &mut AVec<'a, StmtId>| -> R<'a, bool> {
            for &x in ids {
                if self.operand_writes(x, bodies)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        /* a chain of operators nests to the left without a limit; the
         * parser bounds the rest */
        while let Expr::Binary(_, l, r) = *self.ast.expr(e) {
            if self.operand_writes(r, bodies)? {
                return Ok(true);
            }
            e = l;
        }
        if self.node_writes(e, false, bodies)? {
            return Ok(true);
        }
        match *self.ast.expr(e) {
            Expr::Comma(_, x) if matches!(self.types.of(x).base, BaseType::Mat(..)) => Ok(true),
            Expr::Call { args, .. } | Expr::ArrayCtor { args, .. } => any(&self.ast.expr_ids[args.indices()], bodies),
            _ => {
                let mut c = [ExprId(0); 3];
                let n = self.expr_children(e, &mut c);
                any(&c[..n], bodies)
            }
        }
    }

    /// Whether the node `e` itself writes a variable: any in the statement
    /// being lowered, a global in a function called (`callee`). The body of
    /// the function it calls is added to `bodies`, each once.
    fn node_writes(&self, e: ExprId, callee: bool, bodies: &mut AVec<'a, StmtId>) -> R<'a, bool> {
        /* a local that hides a global counts as the global */
        let seen = |x: ExprId| {
            !callee
                || self.root_name(x).is_none_or(|n| {
                    let global = |d: &DeclId| matches!(*self.ast.decl(*d), Decl::Var { name, .. } if name == n);
                    n.starts_with("gl_") || self.ast.top.iter().any(global)
                })
        };
        let Expr::Call { name, args } = *self.ast.expr(e) else {
            return Ok(match *self.ast.expr(e) {
                Expr::Assign(_, x, _) | Expr::Unary(UnOp::PreInc | UnOp::PreDec | UnOp::PostInc | UnOp::PostDec, x) => {
                    seen(x)
                }
                _ => false,
            });
        };
        let ids: &[ExprId] = &self.ast.expr_ids[args.indices()];
        let Some((params, body, ..)) = self.user_function(name, args) else {
            /* the one built-in that writes an argument */
            return Ok(self.ast.es3 && name == "modf" && ids.get(1).is_some_and(|&x| seen(x)));
        };
        if !bodies.as_slice().contains(&body) {
            bodies.push(self.a, body)?;
        }
        let written = |(p, &x): (usize, &ExprId)| self.ast.params[p].direction != ParamDirection::In && seen(x);
        Ok(params.indices().zip(ids).any(written))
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
