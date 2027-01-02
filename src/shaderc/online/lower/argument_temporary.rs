// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `f(g(), h())`: an `in` argument of several slots (a matrix, a structure
//! or an array) that GLSL holds in a temporary of its own.
//!
//! ast_to_hir makes the value of a call (`<name>_retval`,
//! ast_function.cpp:672-693), of a constructor (`record_ctor`,
//! `array_ctor`), of `?:` and of an assignment in a temporary where the
//! argument is evaluated, before the arguments after it. An argument that
//! is a variable's dereference (`f(m, h())`, `f(s.a[1], h())`) has none and
//! Mesa reads it when the call is made, after every argument. Where a later
//! argument writes that variable this is the wrong value, as the arguments
//! are evaluated "in order, from left to right" (GLSL ES 1.00 and 3.00,
//! section 6.1.1), so it has a temporary here
//! ([`Lower::argument_is_early`]): the program is the one Mesa has for
//! `T t = m; f(t, h());`.
//!
//! With the origin table the shader NIR path moves the parameter's copy
//! behind the arguments' own statements (nir/from_ir/user_calls.rs
//! `expand`), so where a later argument can write, what the copy reads has
//! to be that temporary: a function's `return G` would otherwise read `G`
//! after `h()` wrote it. Where no later argument writes, the late read has
//! the same value and no temporary is made. Without the table the copy
//! stays in the argument's place.

use super::*;

impl<'a> Lower<'_, 'a> {
    /// Whether the argument `e`, of several slots, has to be made in a
    /// temporary: GLSL holds its value in one (it is no variable's
    /// dereference), and one of the arguments `later` can write.
    pub(super) fn in_temporary(&self, e: ExprId, later: &[ExprId]) -> bool {
        later.iter().any(|&a| self.has_side_effects(a, 0)) && self.is_temporary(e)
    }

    /// Whether GLSL holds the value of `e`, of several slots, in a
    /// temporary: it is no variable's dereference.
    fn is_temporary(&self, e: ExprId) -> bool {
        let mut e = e;
        loop {
            match *self.ast.expr(e) {
                Expr::Comma(_, x) | Expr::Unary(UnOp::Plus, x) | Expr::Field(x, _) | Expr::Index(x, _) => e = x,
                /* a function's value or a structure's constructor; a
                 * matrix constructor and a built-in's call keep their own
                 * rules (nir/from_ir/matrix_params.rs) */
                Expr::Call { name, args } => {
                    return self.user_function(name, args).is_some()
                        || self.struct_members(BaseType::Struct(name)).is_some()
                }
                Expr::ArrayCtor { .. } | Expr::Select(..) | Expr::Assign(..) => return true,
                _ => return false,
            }
        }
    }

    /// The argument `arg` made in a variable of its own, then copied to the
    /// parameter `param` of the type `base` (with the origin table only).
    ///
    /// Out of line: [`Lower::inline`] is on the recursion of nested calls
    /// (tests/stack_survey.rs).
    #[inline(never)]
    pub(super) fn argument_through_temporary(
        &mut self,
        arg: ExprId,
        param: Local<'a>,
        base: BaseType<'a>,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, ()> {
        if param.run == Run::Single {
            let v = self.operand_at(arg, param.comps, out)?;
            let v = self.early_value(arg, base, v, out)?;
            return self.store_local(param, v, out);
        }
        /* a name of its own: two temporaries side by side are two
         * variables */
        let name: &'a str = self.a.alloc_str("retval")?;
        let len = u32::from(param.run.elements().unwrap_or(0));
        let line = self.line;
        let tmp = match self.is_temporary(arg) {
            /* of the call's own precision, as `<name>_retval` */
            true => self.alloc_var(name, base, len, line)?,
            false => self.variable_of(arg, name, base, len)?,
        };
        self.aggregates.push(self.a, ir::Aggregate::Temporary { first: tmp.id })?;
        match (param.run, base) {
            (Run::Matrix(n), _) => {
                let cols = self.matrix_value(arg, n, out)?;
                self.store_columns(tmp, &cols, out)?;
                self.mark_columns(n, Some(arg));
                let mut cols = [Src::id(ValueId(0)); 4];
                for (j, c) in cols.iter_mut().enumerate().take(usize::from(n)) {
                    let col = tmp.column(j as u8);
                    let v = self.push_instr(Op::LoadLocal { local: col.id, index: None, comps: tmp.comps })?;
                    out.push(self.a, Node::Instr(ir::InstrId(v.0)))?;
                    *c = Src::id(v);
                }
                self.store_columns(param, &cols, out)?;
                /* a copy of the whole variable */
                let end = self.instrs.len() as u32;
                for j in 0..n {
                    self.set_origin(
                        ValueId(end - u32::from(n) + u32::from(j)),
                        ir::Origin::Column { col: j, rhs: ir::MatRhs::Variable, konst: false },
                    );
                }
                Ok(())
            }
            (Run::Struct(_), BaseType::Struct(sname)) => {
                self.struct_fill(arg, tmp, base, sname, out)?;
                self.copy_struct_slots(sname, param.id.0, tmp.id.0, param.name, 0, out).map(|_| ())
            }
            _ => {
                self.array_fill(arg, tmp, out)?;
                self.copy_run(param, tmp, base, out)
            }
        }
    }
}
