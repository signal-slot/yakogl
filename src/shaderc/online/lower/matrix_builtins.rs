// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `transpose`, `outerProduct`, `determinant` and `inverse` (ES 3.00 section
//! 8.6) for the reader of the origin table.
//!
//! GLSL has each as a function whose body it inlines at the call (Mesa
//! 26.2.1 builtin_functions.cpp `_outerProduct`, `_transpose`,
//! `_determinant_mat2/3/4`, `_inverse_mat2/3/4`): its variables are locals,
//! each assignment a statement of its own ahead of the one the call is in,
//! and each read of the argument reads the argument again. The same
//! statements are written here, over locals no source variable can have
//! ([`ir::BUILTIN_LOCAL`]), so that the reader finds what it finds in any
//! source.
//!
//! An argument that is no variable's read is assigned to a local once, where
//! GLSL writes the expression at each read and its later passes find them
//! equal: the value is the same.
//!
//! A call of constant expressions is a constant, which GLSL computes by
//! running the body in `float`s ([`Lower::arithmetic`]); where the front
//! end does not know an argument's value, the operations are left to the
//! reader, without a local.

use super::*;

/// An argument of a matrix built-in.
#[derive(Clone, Copy)]
enum Arg<'a> {
    /// A variable's read, made again at each read of the parameter.
    Read(ExprId),
    /// The local an expression was assigned to.
    Held(Local<'a>),
    /// A constant expression's columns, or its vector.
    Constant([Src; 4]),
}

/// A scalar or vector variable of a body.
#[derive(Clone, Copy)]
enum Var<'a> {
    Local(Local<'a>),
    /// Of a constant call: its value.
    Constant(Src),
}

/// The variable `adj` of `inverse`'s body; of a constant call its lanes.
struct Adjugate<'a> {
    local: Option<Local<'a>>,
    lanes: [[(Src, u8); 4]; 4],
}

/// What a body that returns a matrix leaves.
pub(super) enum Returned<'a> {
    /// The body's matrix variable.
    Variable(Local<'a>),
    /// The columns of an expression, or of a constant call.
    Columns([Src; 4]),
}

/// The 2x2 determinants of `_determinant_mat4` and `_inverse_mat4`,
/// `SubFactor00` to `SubFactor18`: of columns `c` and `d`, rows `a` and `b`,
/// `m[c][a] * m[d][b] - m[d][a] * m[c][b]`. `SubFactor11` is `SubFactor07`
/// again, and `determinant` reads the first six.
const FACTORS: [(u8, u8, u8, u8); 19] = [
    (2, 3, 2, 3),
    (2, 3, 1, 3),
    (2, 3, 1, 2),
    (2, 3, 0, 3),
    (2, 3, 0, 2),
    (2, 3, 0, 1),
    (1, 3, 2, 3),
    (1, 3, 1, 3),
    (1, 3, 1, 2),
    (1, 3, 0, 3),
    (1, 3, 0, 2),
    (1, 3, 1, 3),
    (1, 3, 0, 1),
    (1, 2, 2, 3),
    (1, 2, 1, 3),
    (1, 2, 1, 2),
    (1, 2, 0, 3),
    (1, 2, 0, 2),
    (1, 2, 0, 1),
];

/// The elements of the adjugate of a 4x4 matrix in the order of
/// `_inverse_mat4`'s assignments, lane 0 of each column first: the
/// (row, sub-factor) terms of `a - b + c`, the row one of column 1 for lane 0
/// and of column 0 for the others. An element whose column and lane add to
/// an odd number is negated.
const ADJUGATE: [[[(u8, u8); 3]; 4]; 4] = [
    [[(1, 0), (2, 1), (3, 2)], [(0, 0), (2, 3), (3, 4)], [(0, 1), (1, 3), (3, 5)], [(0, 2), (1, 4), (2, 5)]],
    [[(1, 0), (2, 1), (3, 2)], [(0, 0), (2, 3), (3, 4)], [(0, 1), (1, 3), (3, 5)], [(0, 2), (1, 4), (2, 5)]],
    [[(1, 6), (2, 7), (3, 8)], [(0, 6), (2, 9), (3, 10)], [(0, 11), (1, 9), (3, 12)], [(0, 8), (1, 10), (2, 12)]],
    [
        [(1, 13), (2, 14), (3, 15)],
        [(0, 13), (2, 16), (3, 17)],
        [(0, 14), (1, 16), (3, 18)],
        [(0, 15), (1, 17), (2, 18)],
    ],
];

impl<'a> Lower<'_, 'a> {
    /// `e` is a call of a matrix built-in written here that is a constant.
    pub(super) fn constant_matrix_call(&self, e: ExprId) -> bool {
        self.origins
            && self.precs.folds(e)
            && matches!(*self.ast.expr(e), Expr::Call { name: name @ ("transpose" | "outerProduct" | "inverse"), args }
                if self.user_function(name, args).is_none())
    }

    /// `e` is a call of a matrix built-in written here that is no constant,
    /// made here as its body: the local that holds the matrix.
    pub(super) fn matrix_builtin(&mut self, e: ExprId, out: &mut AVec<'a, Node>) -> R<'a, Option<Local<'a>>> {
        let Expr::Call { name, args } = *self.ast.expr(e) else { return Ok(None) };
        if self.precs.folds(e) {
            return Ok(None);
        }
        match self.at(e, |s| s.matrix_builtin_body(e, name, args, out))? {
            Some(Returned::Variable(l)) => Ok(Some(l)),
            Some(Returned::Columns(cols)) => {
                let (base, line) = (self.types.of(e).base, self.line);
                let l = self.at(e, |s| s.alloc_temp(ir::BUILTIN_LOCAL, base, line))?;
                self.store_columns(l, &cols, out)?;
                self.mark_columns(l.run.slots(), Some(e));
                Ok(Some(l))
            }
            None => Ok(None),
        }
    }

    /// The call `e` of the matrix built-in `name`, as its body; `None` for
    /// another function, or without the origin table.
    pub(super) fn matrix_builtin_body(
        &mut self,
        e: ExprId,
        name: &'a str,
        args: Range,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<Returned<'a>>> {
        let base = self.types.of(e).base;
        if !matches!(base, BaseType::Mat(..))
            || !self.origins
            || !self.ast.es3
            || self.user_function(name, args).is_some()
        {
            return Ok(None);
        }
        let ids: &[ExprId] = &self.ast.expr_ids[args.indices()];
        if !matches!((name, ids.len()), ("transpose" | "inverse", 1) | ("outerProduct", 2)) {
            return Ok(None);
        }
        /* a level of its own: an argument that is a built-in's call is made
         * here without `value` or `matrix_value` in between */
        self.deeper(1)?;
        let r = self.matrix_builtin_args(e, name, ids, base, out)?;
        self.nest -= 1;
        Ok(r)
    }

    /// [`Lower::matrix_builtin_body`] one level down: the arguments of
    /// `name`, then its body. The bodies are frames of their own, which are
    /// not under the arguments' calls.
    fn matrix_builtin_args(
        &mut self,
        e: ExprId,
        name: &'a str,
        ids: &'a [ExprId],
        base: BaseType<'a>,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<Returned<'a>>> {
        let BaseType::Mat(cols, rows) = base else { return Ok(None) };
        let konst = self.precs.folds(e);
        match (name, ids) {
            ("transpose", &[m]) => {
                let m = self.matrix_arg(m, rows, konst, out)?;
                self.transpose_body(m, base, konst, out).map(Some)
            }
            ("outerProduct", &[c, r]) => {
                let c = self.vector_arg(c, rows, konst, out)?;
                let r = self.vector_arg(r, cols, konst, out)?;
                self.outer_product_body(c, r, base, konst, out).map(Some)
            }
            ("inverse", &[m]) => {
                let m = self.matrix_arg(m, base.components(), konst, out)?;
                self.inverse_body(m, base, konst, out).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// `transpose(m)`, of the type `base`.
    #[inline(never)]
    fn transpose_body(
        &mut self,
        m: Arg<'a>,
        base: BaseType<'a>,
        konst: bool,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Returned<'a>> {
        let BaseType::Mat(cols, rows) = base else { return Err(self.err("transpose", "not a matrix")) };
        let line = self.line;
        let t = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, base, line)?) };
        let mut lanes = [[(Src::id(ValueId(0)), 0u8); 4]; 4];
        for i in 0..rows {
            for j in 0..cols {
                let x = self.element(m, i, j, out)?;
                lanes[usize::from(j)][usize::from(i)] = (x, 0);
                if let Some(t) = t {
                    self.store_lane_mask(t.column(j).id, x, 1 << i, x.swizzle, out)?;
                }
            }
        }
        if let Some(t) = t {
            return Ok(Returned::Variable(t));
        }
        let mut c = [Src::id(ValueId(0)); 4];
        for (c, l) in c.iter_mut().zip(&lanes).take(usize::from(cols)) {
            *c = self.known_vector(&l[..usize::from(rows)], out)?;
        }
        Ok(Returned::Columns(c))
    }

    /// `outerProduct(c, r)`, of the type `base`.
    #[inline(never)]
    fn outer_product_body(
        &mut self,
        c: Arg<'a>,
        r: Arg<'a>,
        base: BaseType<'a>,
        konst: bool,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Returned<'a>> {
        let BaseType::Mat(cols, rows) = base else { return Err(self.err("outerProduct", "not a matrix")) };
        let line = self.line;
        let m = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, base, line)?) };
        let mut columns = [Src::id(ValueId(0)); 4];
        for j in 0..cols {
            let x = self.vector(c, rows, out)?;
            let y = lane_of(self.vector(r, cols, out)?, j);
            if konst {
                let mut lanes = [(Src::id(ValueId(0)), 0u8); 4];
                for (k, l) in lanes.iter_mut().enumerate().take(usize::from(rows)) {
                    *l = (self.arithmetic(BinOp::Mul, lane_of(x, k as u8), y, out)?, 0);
                }
                columns[usize::from(j)] = self.known_vector(&lanes[..usize::from(rows)], out)?;
                continue;
            }
            /* a constant's element is a constant of its own */
            let y = match self.known(y, 0).filter(|_| matches!(r, Arg::Constant(_))) {
                Some(y) => self.const_value([y; 4], out)?,
                None => y,
            };
            self.set_splat(y.val, ir::Splat::Scalar);
            let v = self.alu_w(ir::AluOp::Fmul, [x, y, y], rows, out)?;
            columns[usize::from(j)] = v;
            if let Some(m) = m {
                self.store_local(m.column(j), v, out)?;
            }
        }
        Ok(match m {
            Some(m) => Returned::Variable(m),
            None => Returned::Columns(columns),
        })
    }

    /// `inverse(m)`: the adjugate of `m`, a variable of the body, divided by
    /// the determinant. The determinant is a local ahead of the division,
    /// GLSL's `mat_op_to_vec` (lower_mat_op_to_vec.cpp:329-354).
    #[inline(never)]
    fn inverse_body(
        &mut self,
        m: Arg<'a>,
        base: BaseType<'a>,
        konst: bool,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Returned<'a>> {
        let n = base.components();
        let line = self.line;
        let mut adj = Adjugate { local: None, lanes: [[(Src::id(ValueId(0)), 0); 4]; 4] };
        let det = match n {
            2 => {
                adj.local = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, base, line)?) };
                for (c, k, a, b) in [(0, 0, 1, 1), (0, 1, 0, 1), (1, 0, 1, 0), (1, 1, 0, 0)] {
                    let x = self.element(m, a, b, out)?;
                    let x = if c == k { x } else { self.negated(x, out)? };
                    self.adjugate(&mut adj, c, k, x, out)?;
                }
                self.minor(m, [(0, 0), (1, 1), (1, 0), (0, 1)], out)?
            }
            3 => {
                let mut f = [Var::Constant(Src::id(ValueId(0))); 3];
                for (f, at) in f.iter_mut().zip([
                    [(1, 1), (2, 2), (2, 1), (1, 2)],
                    [(1, 0), (2, 2), (2, 0), (1, 2)],
                    [(1, 0), (2, 1), (2, 0), (1, 1)],
                ]) {
                    let v = self.minor(m, at, out)?;
                    *f = self.assigned(v, konst, out)?;
                }
                adj.local = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, base, line)?) };
                for (c, f) in f.into_iter().enumerate() {
                    let x = self.variable(f, out)?;
                    let x = if c == 1 { self.negated(x, out)? } else { x };
                    self.adjugate(&mut adj, c as u8, 0, x, out)?;
                }
                for (c, k, at) in [
                    (0, 1, [(0, 1), (2, 2), (2, 1), (0, 2)]),
                    (1, 1, [(0, 0), (2, 2), (2, 0), (0, 2)]),
                    (2, 1, [(0, 0), (2, 1), (2, 0), (0, 1)]),
                    (0, 2, [(0, 1), (1, 2), (1, 1), (0, 2)]),
                    (1, 2, [(0, 0), (1, 2), (1, 0), (0, 2)]),
                    (2, 2, [(0, 0), (1, 1), (1, 0), (0, 1)]),
                ] {
                    let x = self.minor(m, at, out)?;
                    let x = if (c + k) % 2 == 1 { self.negated(x, out)? } else { x };
                    self.adjugate(&mut adj, c, k, x, out)?;
                }
                self.alternating(m, 0, [0, 1, 2], f, out)?
            }
            _ => {
                let mut f = [Var::Constant(Src::id(ValueId(0))); 19];
                for (f, at) in f.iter_mut().zip(FACTORS) {
                    let v = self.factor(m, at, out)?;
                    *f = self.assigned(v, konst, out)?;
                }
                adj.local = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, base, line)?) };
                for (k, row) in ADJUGATE.into_iter().enumerate() {
                    for (c, [x, y, z]) in row.into_iter().enumerate() {
                        let fs = [x, y, z].map(|t| f[usize::from(t.1)]);
                        let x = self.alternating(m, u8::from(k == 0), [x.0, y.0, z.0], fs, out)?;
                        let x = if (c + k) % 2 == 1 { self.negated(x, out)? } else { x };
                        self.adjugate(&mut adj, c as u8, k as u8, x, out)?;
                    }
                }
                self.first_row(m, &adj, out)?
            }
        };
        let det = if konst {
            Var::Constant(det)
        } else {
            let l = self.alloc_temp(ir::MATRIX_SCALAR, BaseType::Float, line)?;
            self.store_local(l, det, out)?;
            Var::Local(l)
        };
        let mut cols = match adj.local {
            Some(l) => self.columns_of(l, n, out)?,
            None => [Src::id(ValueId(0)); 4],
        };
        let det = self.variable(det, out)?;
        self.set_splat(det.val, ir::Splat::Scalar);
        for (c, col) in cols.iter_mut().enumerate().take(usize::from(n)) {
            if !konst {
                *col = self.columnwise(BinOp::Div, *col, det, n, out)?;
                continue;
            }
            let mut lanes = adj.lanes[c];
            for l in lanes.iter_mut().take(usize::from(n)) {
                l.0 = self.arithmetic(BinOp::Div, l.0, det, out)?;
            }
            *col = self.known_vector(&lanes[..usize::from(n)], out)?;
        }
        Ok(Returned::Columns(cols))
    }

    /// `adj[c][k] = x`.
    fn adjugate(&mut self, adj: &mut Adjugate<'a>, c: u8, k: u8, x: Src, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        adj.lanes[usize::from(c)][usize::from(k)] = (x, 0);
        match adj.local {
            Some(l) => self.store_lane_mask(l.column(c).id, x, 1 << k, x.swizzle, out),
            None => Ok(()),
        }
    }

    /// `m[a] * m[b] - m[c] * m[d]`, each an element: (column, row).
    fn minor(&mut self, m: Arg<'a>, [a, b, c, d]: [(u8, u8); 4], out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let mut product = |a: (u8, u8), b: (u8, u8)| {
            let a = self.element(m, a.0, a.1, out)?;
            let b = self.element(m, b.0, b.1, out)?;
            self.arithmetic(BinOp::Mul, a, b, out)
        };
        let (x, y) = (product(a, b)?, product(c, d)?);
        self.arithmetic(BinOp::Sub, x, y, out)
    }

    /// The sub-factor `at` ([`FACTORS`]).
    fn factor(&mut self, m: Arg<'a>, (c, d, a, b): (u8, u8, u8, u8), out: &mut AVec<'a, Node>) -> R<'a, Src> {
        self.minor(m, [(c, a), (d, b), (d, a), (c, b)], out)
    }

    /// `m[c][r0] * f0 - m[c][r1] * f1 + m[c][r2] * f2`.
    fn alternating(
        &mut self,
        m: Arg<'a>,
        c: u8,
        rows: [u8; 3],
        f: [Var<'a>; 3],
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Src> {
        let mut sum = Src::id(ValueId(0));
        for (i, (row, f)) in rows.into_iter().zip(f).enumerate() {
            let x = self.element(m, c, row, out)?;
            let f = self.variable(f, out)?;
            let t = self.arithmetic(BinOp::Mul, x, f, out)?;
            sum = match i {
                0 => t,
                1 => self.arithmetic(BinOp::Sub, sum, t, out)?,
                _ => self.arithmetic(BinOp::Add, sum, t, out)?,
            };
        }
        Ok(sum)
    }

    /// `m[0][0] * adj[0][0] + (m[0][1] * adj[1][0] + (.. + ..))`.
    fn first_row(&mut self, m: Arg<'a>, adj: &Adjugate<'a>, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let mut terms = [Src::id(ValueId(0)); 4];
        for (k, t) in terms.iter_mut().enumerate() {
            let x = self.element(m, 0, k as u8, out)?;
            let y = match adj.local {
                Some(l) => lane_of(self.variable(Var::Local(l.column(k as u8)), out)?, 0),
                None => adj.lanes[k][0].0,
            };
            *t = self.arithmetic(BinOp::Mul, x, y, out)?;
        }
        let mut sum = terms[3];
        for t in terms[..3].iter().rev() {
            sum = self.arithmetic(BinOp::Add, *t, sum, out)?;
        }
        Ok(sum)
    }

    /// The call `e` of `determinant`, as its body: `None` without the
    /// origin table.
    pub(super) fn determinant_body(
        &mut self,
        e: ExprId,
        m: ExprId,
        n: u8,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Option<Src>> {
        if !self.origins {
            return Ok(None);
        }
        let konst = self.precs.folds(e);
        let m = self.matrix_arg(m, n, konst, out)?;
        if n == 2 {
            return self.minor(m, [(0, 0), (1, 1), (1, 0), (0, 1)], out).map(Some);
        }
        if n == 3 {
            let mut sum = None;
            for (k, at) in
                [[(1, 1), (2, 2), (1, 2), (2, 1)], [(1, 0), (2, 2), (1, 2), (2, 0)], [(1, 0), (2, 1), (1, 1), (2, 0)]]
                    .into_iter()
                    .enumerate()
            {
                let x = self.element(m, 0, k as u8, out)?;
                let f = self.minor(m, at, out)?;
                let t = self.arithmetic(BinOp::Mul, x, f, out)?;
                sum = Some(match (k, sum) {
                    (1, Some(a)) => self.arithmetic(BinOp::Sub, a, t, out)?,
                    (_, Some(a)) => self.arithmetic(BinOp::Add, a, t, out)?,
                    (_, None) => t,
                });
            }
            return Ok(sum);
        }
        /* the body's other sub-factors are read by nobody, and dead code
         * removes them */
        let mut factors = [Var::Constant(Src::id(ValueId(0))); 6];
        for (f, at) in factors.iter_mut().zip(FACTORS) {
            let v = self.factor(m, at, out)?;
            *f = self.assigned(v, konst, out)?;
        }
        let line = self.line;
        let adj = if konst { None } else { Some(self.alloc_temp(ir::BUILTIN_LOCAL, BaseType::Vec(4), line)?) };
        let mut lanes = [(Src::id(ValueId(0)), 0u8); 4];
        for (k, [x, y, z]) in ADJUGATE[0].into_iter().enumerate() {
            let fs = [x, y, z].map(|t| factors[usize::from(t.1)]);
            let mut v = self.alternating(m, 1, [x.0, y.0, z.0], fs, out)?;
            if k % 2 == 1 {
                v = self.negated(v, out)?;
            }
            lanes[k] = (v, 0);
            if let Some(adj) = adj {
                self.store_lane_mask(adj.id, v, 1 << k, v.swizzle, out)?;
            }
        }
        let first = self.column_arg(m, 0, out)?;
        if konst {
            /* `dot` adds from lane 0 up */
            let mut sum = None;
            for (k, &(v, _)) in lanes.iter().enumerate() {
                let t = self.arithmetic(BinOp::Mul, lane_of(first, k as u8), v, out)?;
                sum = Some(match sum {
                    Some(a) => self.arithmetic(BinOp::Add, a, t, out)?,
                    None => t,
                });
            }
            return Ok(sum);
        }
        let adj = match adj {
            Some(adj) => self.variable(Var::Local(adj), out)?,
            None => self.known_vector(&lanes, out)?,
        };
        let start = self.instrs.len() as u32;
        let d = self.alu_w(ir::AluOp::Fdot4, [first, adj, adj], 4, out)?;
        self.builtin_origin("dot", d, &[first, adj], 4, start, 0)?;
        Ok(Some(lane_of(d, 0)))
    }

    /// One lane of `a op b`, its value where both are known.
    fn arithmetic(&mut self, op: BinOp, a: Src, b: Src, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        if let (Some(x), Some(y)) = (self.known(a, 0), self.known(b, 0)) {
            let v = match op {
                BinOp::Add => x + y,
                BinOp::Sub => x - y,
                BinOp::Mul => x * y,
                _ => x / y,
            };
            return self.const_value([v; 4], out);
        }
        Ok(lane_of(self.columnwise(op, a, b, 1, out)?, 0))
    }

    /// One lane of `-a`.
    fn negated(&mut self, a: Src, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        match self.known(a, 0) {
            Some(x) => self.const_value([-x; 4], out),
            None => self.neg1(a, out),
        }
    }

    /// Lane `k` of `v`, a constant's.
    fn known(&self, v: Src, k: usize) -> Option<f32> {
        match *self.instrs.as_slice().get(v.val.0 as usize)? {
            Op::ConstF32(bits) => Some(f32::from_bits(bits[usize::from(v.swizzle[k]) & 3])),
            _ => None,
        }
    }

    /// The constant expression `v`, which may read a `const` variable: its
    /// one store's constant, where that is one.
    fn constant(&mut self, v: Src, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let instrs = self.instrs.as_slice();
        let Some(&Op::LoadLocal { local, index: None, .. }) = instrs.get(v.val.0 as usize) else { return Ok(v) };
        let comps = self.locals.as_slice().get(local.0 as usize).map_or(0, |d| d.ty.comps);
        let mut stores = instrs.iter().filter_map(|op| match *op {
            Op::StoreLocal { local: l, src, write_mask, index: None } if l == local => Some((src, write_mask)),
            _ => None,
        });
        let (Some((src, mask)), None) = (stores.next(), stores.next()) else { return Ok(v) };
        if u16::from(mask) != (1u16 << comps) - 1 {
            return Ok(v);
        }
        let src = Src { val: src.val, swizzle: v.swizzle.map(|c| src.swizzle[usize::from(c) & 3]) };
        let mut x = [0.0; 4];
        for (k, x) in x.iter_mut().enumerate() {
            let Some(lane) = self.known(src, k) else { return Ok(v) };
            *x = lane;
        }
        self.const_value(x, out)
    }

    /// The vector of the lanes `lanes` of a constant call.
    fn known_vector(&mut self, lanes: &[(Src, u8)], out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let mut x = [0.0; 4];
        for (x, &(v, k)) in x.iter_mut().zip(lanes) {
            match self.known(v, usize::from(k)) {
                Some(v) => *x = v,
                None => return self.column_from_components(lanes, lanes.len() as u8, out),
            }
        }
        self.const_value(x, out)
    }

    /// The matrix argument `e` of `n` columns.
    fn matrix_arg(&mut self, e: ExprId, n: u8, konst: bool, out: &mut AVec<'a, Node>) -> R<'a, Arg<'a>> {
        if konst {
            let mut cols = self.matrix_value(e, n, out)?;
            for c in cols.iter_mut().take(usize::from(n)) {
                *c = self.constant(*c, out)?;
            }
            return Ok(Arg::Constant(cols));
        }
        if self.reads_again(e) {
            return Ok(Arg::Read(e));
        }
        if let Some(l) = self.matrix_builtin(e, out)? {
            return Ok(Arg::Held(l));
        }
        let (base, line) = (self.types.of(e).base, self.line);
        let cols = self.matrix_value(e, n, out)?;
        let l = self.at(e, |s| s.alloc_temp(ir::BUILTIN_LOCAL, base, line))?;
        self.store_columns(l, &cols, out)?;
        self.mark_columns(n, Some(e));
        Ok(Arg::Held(l))
    }

    /// The vector argument `e` of `n` components.
    fn vector_arg(&mut self, e: ExprId, n: u8, konst: bool, out: &mut AVec<'a, Node>) -> R<'a, Arg<'a>> {
        /* a constant beside an argument that is none is its value too
         * (constant propagation) */
        if konst || self.precs.folds(e) {
            let v = self.value(e, n, out)?;
            return Ok(Arg::Constant([self.constant(v, out)?; 4]));
        }
        if self.reads_again(e) {
            return Ok(Arg::Read(e));
        }
        let line = self.line;
        let v = self.value(e, n, out)?;
        let l = self.at(e, |s| s.alloc_temp(ir::BUILTIN_LOCAL, BaseType::Vec(n), line))?;
        self.store_local(l, v, out)?;
        Ok(Arg::Held(l))
    }

    /// `e` is a variable's read, or a swizzle, a member or an element of
    /// one, its index a constant or a variable: reading it again gives the
    /// same operations. An element of a local array and a member of a local
    /// structure are held.
    fn reads_again(&self, e: ExprId) -> bool {
        let mut x = e;
        loop {
            match *self.ast.expr(x) {
                Expr::Ident(name) => return x == e || self.lookup(name).is_none_or(|l| l.run == Run::Single),
                Expr::Field(b, _) => x = b,
                Expr::Index(b, i)
                    if reflect::const_int_expr(self.ast, i).is_some() || matches!(self.ast.expr(i), Expr::Ident(_)) =>
                {
                    x = b
                }
                _ => return false,
            }
        }
    }

    /// Column `j` of the matrix argument `m`, read.
    fn column_arg(&mut self, m: Arg<'a>, j: u8, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        let l = match m {
            Arg::Constant(c) => return Ok(c[usize::from(j)]),
            Arg::Held(l) => l,
            Arg::Read(e) => {
                let own = match *self.ast.expr(e) {
                    Expr::Ident(name) => self.lookup(name),
                    _ => None,
                };
                let BaseType::Mat(n, _) = self.types.of(e).base else {
                    return Err(self.err("matrix", "the type of this expression is not known"));
                };
                match own {
                    Some(l) => l,
                    /* read inside the body: at 16 bits in a lowered one,
                     * whatever the variable's own width (a structure's
                     * member is never stored at 16) */
                    None if self.cur == Prec::Medium => return self.matrix_column(e, j, n, out),
                    None => return self.at(e, |s| s.matrix_column(e, j, n, out)),
                }
            }
        };
        self.variable(Var::Local(l.column(j)), out)
    }

    /// `matrix_elt(m, j, k)`: lane `k` of column `j`.
    fn element(&mut self, m: Arg<'a>, j: u8, k: u8, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        Ok(lane_of(self.column_arg(m, j, out)?, k))
    }

    /// The vector argument `v` of `n` components, read.
    fn vector(&mut self, v: Arg<'a>, n: u8, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        match v {
            Arg::Constant(c) => Ok(c[0]),
            Arg::Held(l) => self.variable(Var::Local(l), out),
            Arg::Read(e) => self.value(e, n, out),
        }
    }

    /// A scalar variable of the body assigned `v`.
    fn assigned(&mut self, v: Src, konst: bool, out: &mut AVec<'a, Node>) -> R<'a, Var<'a>> {
        if konst {
            return Ok(Var::Constant(v));
        }
        let line = self.line;
        let l = self.alloc_temp(ir::BUILTIN_LOCAL, BaseType::Float, line)?;
        self.store_local(l, v, out)?;
        Ok(Var::Local(l))
    }

    /// A variable of the body, read.
    fn variable(&mut self, v: Var<'a>, out: &mut AVec<'a, Node>) -> R<'a, Src> {
        match v {
            Var::Constant(v) => Ok(v),
            Var::Local(l) => {
                let v = self.push_instr(Op::LoadLocal { local: l.id, index: None, comps: l.comps })?;
                out.push(self.a, Node::Instr(ir::InstrId(v.0)))?;
                Ok(if l.comps == 1 { lane_of(Src::id(v), 0) } else { Src::id(v) })
            }
        }
    }
}

// compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[cfg(all(test, not(feature = "report-es2")))]
mod tests {
    use super::*;
    use crate::shaderc::online::sema::Stage;
    use std::{format, string::String, string::ToString};

    /// The front end with the origin table, as the Mali shader NIR path runs
    /// it, on a thread of the smallest stack a product compiles on: an
    /// overflow ends the test process.
    fn front(src: String) -> Result<(), String> {
        std::thread::Builder::new()
            .stack_size(256 << 10)
            .spawn(move || {
                let mut buf = std::vec![0u8; 256 << 20];
                let a = Arena::new(&mut buf);
                compile_to_ir_with(&a, Stage::Fragment, &src, ir::MatOrder::MesaGlsl, true)
                    .map(|_| ())
                    .map_err(|e| e.msg.to_string())
            })
            .expect("a thread")
            .join()
            .expect("no panic")
    }

    /// A fragment shader of matrices `ty`: `functions` functions, each
    /// returning `n` times `open`, the call of the one before it (the first:
    /// `inner`), `n` times `close`, and `main` reading the last.
    fn shader(ty: &str, (open, close): (&str, &str), inner: &str, n: usize, functions: usize) -> String {
        let nest = |x: &str| format!("{}{x}{}", open.repeat(n), close.repeat(n));
        let mut src = format!("#version 300 es\nprecision highp float; uniform {ty} m; out vec4 o;\n");
        let mut value = nest(inner);
        for f in 0..functions {
            let x = if f == 0 { "x".to_string() } else { format!("f{}(x)", f - 1) };
            src += &format!("{ty} f{f}({ty} x) {{ return {}; }}\n", nest(&x));
            value = format!("f{f}({inner})");
        }
        src + &format!("void main() {{ o = vec4(({value})[0][0]); }}\n")
    }

    /// Nested matrix built-ins are compiled up to a depth and refused from
    /// there on, in one expression and through a chain of functions.
    #[test]
    fn nested_matrix_built_ins_nest_to_a_bound() {
        for ty in ["mat2", "mat3", "mat4"] {
            let forms = [
                ("transpose(".to_string(), ")"),
                ("inverse(".to_string(), ")"),
                ("transpose(inverse(".to_string(), "))"),
                ("outerProduct(m[0], m[0]) + transpose(".to_string(), ")"),
                (format!("{ty}(determinant(inverse("), ")))"),
                (format!("{ty}(determinant("), "))"),
            ];
            for (open, close) in &forms {
                for inner in ["m".to_string(), format!("{ty}(2.0)")] {
                    let form = (open.as_str(), *close);
                    assert_eq!(front(shader(ty, form, &inner, 2, 0)), Ok(()), "{ty} {open} {inner}");
                    for functions in [0, 1, 2, 4, 8, 15] {
                        for n in [4, 12, 30, 45, 90] {
                            let r = front(shader(ty, form, &inner, n, functions));
                            let case = format!("{ty} {open} {inner}: {n} deep, {functions} functions");
                            /* two functions of 90 are past the bound */
                            assert!(functions < 2 || n < 90 || r.is_err(), "{case}: compiled");
                            if let Err(e) = r {
                                assert_eq!(e, "nested too deeply", "{case}");
                            }
                        }
                    }
                }
            }
        }
    }
}
