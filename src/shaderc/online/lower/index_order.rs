// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! `x[i].a = (i = 1, v.x);`: the index on the left of an assignment is
//! evaluated before the right side.
//!
//! "Expressions on the left of an assignment are evaluated before expressions
//! on the right of the assignment" (GLSL ES 1.00 and 3.00, section 5.8). The
//! arms of [`Lower::expr_statement`] evaluate a run-time index where they
//! write the element, after the right side. That is the same thing unless one
//! side writes what the other reads or writes. Then the values of the
//! indices are made first and kept ([`Lower::keep_indices`]), and every later
//! evaluation of the same index gives the value kept: an assignment has one
//! element, read by a compound form, written, and read again as its value.
//!
//! The arguments of a call have an order too ([`Lower::argument_is_early`]).

use super::self_read::any_expr;
use super::*;

/// A variable read or written.
#[derive(Clone, Copy, PartialEq)]
struct Use<'a> {
    name: &'a str,
    /// It is no local or parameter of the function being lowered. Of two
    /// variables of one name at most one is.
    global: bool,
    written: bool,
}

/// The variables an expression reads and writes.
struct Uses<'a> {
    vars: AVec<'a, Use<'a>>,
    /// The bodies of the functions called, each once.
    bodies: AVec<'a, StmtId>,
    /// A body nests too deeply to tell.
    unknown: bool,
}

impl<'a> Lower<'_, 'a> {
    /// The value kept of the index `idx`.
    pub(super) fn kept_index(&self, idx: ExprId) -> Option<Src> {
        self.kept_indices.as_slice().iter().find(|p| p.0 == idx).map(|p| p.1)
    }

    /// Evaluate the run-time indices of the destination `lhs` and keep their
    /// values, if it matters that this comes before the assignment `op` of
    /// `rhs`, or if the lowering would evaluate an index with a side effect
    /// twice: the destination is read again when the assignment is a `value`,
    /// and a member through an index is read by a compound form. The caller
    /// truncates [`Lower::kept_indices`] when the assignment is done.
    #[inline(never)]
    pub(super) fn keep_indices(
        &mut self,
        op: Option<BinOp>,
        lhs: ExprId,
        rhs: ExprId,
        value: bool,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, ()> {
        let mut dyns: AVec<'a, ExprId> = AVec::new();
        self.run_time_indices(lhs, &mut dyns)?;
        if !dyns.is_empty() {
            let steps = dyns.as_slice().iter().any(|&i| self.has_side_effects(i, 0));
            let twice = steps && (value || (op.is_some() && self.chain_has_struct(lhs)));
            if twice || ((steps || self.has_side_effects(rhs, 0)) && self.interfere(dyns.as_slice(), rhs)?) {
                for &idx in dyns.as_slice() {
                    let v = self.index_value(idx, out)?;
                    /* the NIR path reads a variable where the element is
                     * written ([`Lower::argument_is_early`]) */
                    let v = if self.argument_is_early(idx, &[rhs])? {
                        self.early_value(idx, self.types.of(idx).base, v, out)?
                    } else {
                        v
                    };
                    self.kept_indices.push(self.a, (idx, v))?;
                }
            }
        }
        dyns.release(self.a);
        Ok(())
    }

    /// The indices of the destination `e` that are not known here and have no
    /// value kept, in the order they are evaluated.
    pub(super) fn run_time_indices(&self, e: ExprId, acc: &mut AVec<'a, ExprId>) -> R<'a, ()> {
        match *self.ast.expr(e) {
            Expr::Field(b, _) => self.run_time_indices(b, acc),
            Expr::Index(b, idx) => {
                self.run_time_indices(b, acc)?;
                if self.pure_index(idx).is_none() && self.kept_index(idx).is_none() {
                    acc.push(self.a, idx)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Whether one of `indices` and `rhs` writes a variable the other reads
    /// or writes.
    fn interfere(&self, indices: &[ExprId], rhs: ExprId) -> R<'a, bool> {
        let (mut left, mut right) = (Uses::new(), Uses::new());
        for &i in indices {
            self.uses(i, &mut left)?;
        }
        self.uses(rhs, &mut right)?;
        let meet = |l: &Use| {
            let same = |r: &Use| l.name == r.name && l.global == r.global && (l.written || r.written);
            right.vars.as_slice().iter().any(same)
        };
        let found = left.unknown || right.unknown || left.vars.as_slice().iter().any(meet);
        right.release(self.a);
        left.release(self.a);
        Ok(found)
    }

    /// Whether the argument `arg` of a call is made at its own place: one of
    /// the arguments `later` writes a variable it reads. "All arguments are
    /// evaluated at call time, exactly once, in order, from left to right"
    /// (GLSL ES 1.00 and 3.00, section 6.1.1), so in `f(a, g())` a `g` that
    /// writes `a` does not change the first argument.
    ///
    /// Only with the origin table. Without it every argument is made where
    /// it stands. With it the shader NIR path makes an argument where the
    /// call is, as Mesa does, which reads the variable after `g` wrote it:
    /// there this departs from Mesa, and the program is the one Mesa has for
    /// `T t = a; f(t, g());`.
    #[inline(never)]
    pub(super) fn argument_is_early(&self, arg: ExprId, later: &[ExprId]) -> R<'a, bool> {
        if !self.origins || !later.iter().any(|&x| self.has_side_effects(x, 0)) {
            return Ok(false);
        }
        let (mut reads, mut writes) = (Uses::new(), Uses::new());
        self.place_reads(arg, &mut reads)?;
        if !reads.vars.is_empty() {
            for &x in later {
                self.uses(x, &mut writes)?;
            }
        }
        let written = |l: &Use| {
            writes.unknown
                || writes.vars.as_slice().iter().any(|r| r.written && l.name == r.name && l.global == r.global)
        };
        let found = reads.vars.as_slice().iter().any(written);
        writes.release(self.a);
        reads.release(self.a);
        Ok(found)
    }

    /// Add the variables `e` reads where its value is made. The value of a
    /// function's call, of an assignment and of `?:` is in a variable of its
    /// own by then, whatever it was made of.
    fn place_reads(&self, mut e: ExprId, acc: &mut Uses<'a>) -> R<'a, ()> {
        /* a chain of operators nests to the left without a limit */
        while let Expr::Binary(_, l, r) = *self.ast.expr(e) {
            self.place_reads(r, acc)?;
            e = l;
        }
        match *self.ast.expr(e) {
            Expr::Assign(..) | Expr::Select(..) => return Ok(()),
            Expr::Call { name, args } if self.user_function(name, args).is_some() => return Ok(()),
            Expr::Call { args, .. } | Expr::ArrayCtor { args, .. } => {
                return args.indices().try_for_each(|i| self.place_reads(self.ast.expr_ids[i], acc));
            }
            _ => self.node_uses(e, false, acc)?,
        }
        let mut c = [ExprId(0); 3];
        let n = self.expr_children(e, &mut c);
        c[..n].iter().try_for_each(|&x| self.place_reads(x, acc))
    }

    /// `v`, the value of the argument `arg` of the type `base`, kept in a
    /// variable from here on.
    #[inline(never)]
    pub(super) fn early_value(
        &mut self,
        arg: ExprId,
        base: BaseType<'a>,
        v: Src,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, Src> {
        /* a name of its own: two temporaries side by side are two
         * variables */
        let name: &'a str = self.a.alloc_str("arg_tmp")?;
        let tmp = self.variable_of(arg, name, base, 0)?;
        self.store_local(tmp, v, out)?;
        let v = self.push_instr(Op::LoadLocal { local: tmp.id, index: None, comps: tmp.comps })?;
        out.push(self.a, Node::Instr(ir::InstrId(v.0)))?;
        Ok(Src::id(v))
    }

    /// A variable `name` for the value of the argument `arg`, declared as
    /// the program would declare it (`T t = m;`): with `arg`'s precision,
    /// not that of the expression the call stands in.
    pub(super) fn variable_of(&mut self, arg: ExprId, name: &'a str, base: BaseType<'a>, len: u32) -> R<'a, Local<'a>> {
        let medium = self.precs.class(arg) == Prec::Medium;
        let outer = (self.cur, self.cur_class, self.slot_prec, self.slot_word);
        (self.cur, self.cur_class) = (Prec::High, Prec::None);
        self.slot_prec = Some(if medium { Prec::Medium } else { Prec::High });
        self.slot_word = if medium { ir::GlslPrecision::Medium } else { ir::GlslPrecision::None };
        let tmp = self.alloc_var(name, base, len, self.line);
        (self.cur, self.cur_class, self.slot_prec, self.slot_word) = outer;
        tmp
    }

    /// Add what evaluating `e` reads and writes to `acc`.
    fn uses(&self, e: ExprId, acc: &mut Uses<'a>) -> R<'a, ()> {
        self.expr_uses(e, acc)?;
        let mut k = 0;
        while k < acc.bodies.len() {
            let body = acc.bodies.as_slice()[k];
            k += 1;
            let mut r = Ok(());
            acc.unknown |= any_expr(self.ast, body, &mut |x| {
                r = self.node_uses(x, true, acc);
                r.is_err()
            });
            r?;
        }
        Ok(())
    }

    /// [`Lower::uses`] without what the functions called do.
    fn expr_uses(&self, mut e: ExprId, acc: &mut Uses<'a>) -> R<'a, ()> {
        /* a chain of operators nests to the left without a limit; the
         * parser bounds the rest */
        while let Expr::Binary(_, l, r) = *self.ast.expr(e) {
            self.expr_uses(r, acc)?;
            e = l;
        }
        self.node_uses(e, false, acc)?;
        if let Expr::Call { args, .. } | Expr::ArrayCtor { args, .. } = *self.ast.expr(e) {
            return args.indices().try_for_each(|i| self.expr_uses(self.ast.expr_ids[i], acc));
        }
        let mut c = [ExprId(0); 3];
        let n = self.expr_children(e, &mut c);
        c[..n].iter().try_for_each(|&x| self.expr_uses(x, acc))
    }

    /// Add the variables the node `e` itself names and writes, in a function
    /// called (`callee`) or in the statement. A local of the function called
    /// counts as the global of its name, which costs an order, not a value.
    fn node_uses(&self, e: ExprId, callee: bool, acc: &mut Uses<'a>) -> R<'a, ()> {
        let mut add = |name: &'a str, written: bool| -> R<'a, ()> {
            let u = Use { name, global: callee || !self.is_body_local(name), written };
            if !acc.vars.as_slice().contains(&u) {
                acc.vars.push(self.a, u)?;
            }
            Ok(())
        };
        match *self.ast.expr(e) {
            Expr::Ident(n) => add(n, false),
            Expr::Assign(_, x, _) | Expr::Unary(UnOp::PreInc | UnOp::PreDec | UnOp::PostInc | UnOp::PostDec, x) => {
                self.root_name(x).map_or(Ok(()), |n| add(n, true))
            }
            Expr::Call { name, args } => {
                let user = self.user_function(name, args);
                for (k, i) in args.indices().enumerate() {
                    /* an argument of a built-in is not written, but for the
                     * second of `modf` */
                    let written = match user {
                        Some((params, ..)) => {
                            params.indices().nth(k).is_some_and(|p| self.ast.params[p].direction != ParamDirection::In)
                        }
                        None => name == "modf" && k == 1,
                    };
                    if let (true, Some(n)) = (written, self.root_name(self.ast.expr_ids[i])) {
                        add(n, true)?;
                    }
                }
                if let Some((_, body, ..)) = user {
                    if !acc.bodies.as_slice().contains(&body) {
                        acc.bodies.push(self.a, body)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The variable the l-value `e` is, or is a part of.
    pub(super) fn root_name(&self, mut e: ExprId) -> Option<&'a str> {
        loop {
            match *self.ast.expr(e) {
                Expr::Ident(n) => return Some(n),
                Expr::Field(b, _) | Expr::Index(b, _) => e = b,
                _ => return None,
            }
        }
    }

    /// Whether `name` denotes a local or a parameter of the function being
    /// lowered.
    fn is_body_local(&self, name: &str) -> bool {
        self.scope.as_slice().get(self.scope_base..).unwrap_or(&[]).iter().any(|l| l.name == name)
    }
}

impl<'a> Uses<'a> {
    fn new() -> Self {
        Uses { vars: AVec::new(), bodies: AVec::new(), unknown: false }
    }

    fn release(self, a: &Arena<'a>) {
        self.bodies.release(a);
        self.vars.release(a);
    }
}
