// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `s = S(s.b, s.a);`: a structure or an array assigned from a value that
//! reads it.
//!
//! The right side of an assignment is evaluated before the left side is
//! written (GLSL ES 1.00 and 3.00, section 5.8). A constructor is made in
//! the destination's own slots, member by member ([`Lower::struct_fill`],
//! [`Lower::array_fill`]), which is the same thing as long as no argument
//! reads a slot an earlier member has written. When one does, the value is
//! made in slots of its own and copied ([`Lower::struct_assign`],
//! [`Lower::array_assign`]).
//!
//! With the origin table ([`ir::Module::origin`]) the slots stay the
//! destination's: the shader NIR path makes GLSL's temporary, `record_ctor`
//! or `array_ctor`, from the record of the assignment.

use super::*;

/// The slots `from .. to` written so far.
#[derive(Clone, Copy)]
struct Written {
    from: u32,
    to: u32,
}

impl Written {
    fn holds(self, id: u32, slots: u32) -> bool {
        id < self.to && self.from < id.saturating_add(slots)
    }
}

const DEEP: u32 = 64;

impl<'a> Lower<'_, 'a> {
    /// `l = e;` of the structure `sname`.
    #[inline(never)]
    pub(super) fn struct_assign(
        &mut self,
        e: ExprId,
        l: Local<'a>,
        sname: &'a str,
        name: &'a str,
        out: &mut AVec<'a, Node>,
    ) -> R<'a, ()> {
        let base = BaseType::Struct(sname);
        if self.origins || !self.reads_written(e, l.id.0, Written { from: l.id.0, to: l.id.0 }, 0) {
            return self.struct_fill(e, l, base, name, out);
        }
        let tmp = self.alloc_var(name, base, 0, self.line)?;
        self.struct_fill(e, tmp, base, name, out)?;
        self.copy_struct_slots(sname, l.id.0, tmp.id.0, name, 0, out)?;
        Ok(())
    }

    /// `l = e;` of an array.
    #[inline(never)]
    pub(super) fn array_assign(&mut self, e: ExprId, l: Local<'a>, out: &mut AVec<'a, Node>) -> R<'a, ()> {
        if self.origins || !self.reads_written(e, l.id.0, Written { from: l.id.0, to: l.id.0 }, 0) {
            return self.array_fill(e, l, out);
        }
        let t = self.types.of(e);
        let tmp = self.alloc_var(l.name, t.base, t.array_len, self.line)?;
        self.array_fill(e, tmp, out)?;
        self.copy_run(l, tmp, t.base, out)
    }

    /// Whether `e`, made in the slots from `at` on, reads or writes a slot
    /// written before it is evaluated: one of `done`, or one of its own
    /// earlier members.
    fn reads_written(&mut self, e: ExprId, at: u32, done: Written, depth: u32) -> bool {
        if depth > DEEP {
            return true;
        }
        let t = self.types.of(e);
        match *self.ast.expr(e) {
            /* the arms fill the same slots, one of them only */
            Expr::Select(c, a, b) => {
                self.touches(c, done, depth)
                    || self.reads_written(a, at, done, depth + 1)
                    || self.reads_written(b, at, done, depth + 1)
            }
            Expr::Comma(a, b) => self.touches(a, done, depth) || self.reads_written(b, at, done, depth + 1),
            Expr::ArrayCtor { args, .. } => {
                let per = match t.base {
                    BaseType::Struct(s) => self.struct_leaves(s, s, self.line, 0).map_or(1, u32::from),
                    BaseType::Mat(cols, _) => u32::from(cols),
                    _ => 1,
                };
                for (k, i) in args.indices().enumerate() {
                    let to = at + k as u32 * per;
                    if self.reads_written(self.ast.expr_ids[i], to, Written { to, ..done }, depth + 1) {
                        return true;
                    }
                }
                false
            }
            Expr::Call { name, args } if t.base == BaseType::Struct(name) => {
                let ms = self.struct_members(t.base).unwrap_or(&[]);
                let mut to = at;
                for (m, i) in ms.iter().zip(args.indices()) {
                    if self.reads_written(self.ast.expr_ids[i], to, Written { to, ..done }, depth + 1) {
                        return true;
                    }
                    to += self.member_slots(m, m.name, self.line, 0).map_or(1, u32::from);
                }
                false
            }
            /* its own `return` is asked in turn ([`Lower::struct_assign`] of
             * the result) */
            _ => self.touches(e, done, depth),
        }
    }

    /// Whether evaluating `e` reads or writes a slot of `done`.
    fn touches(&mut self, e: ExprId, done: Written, depth: u32) -> bool {
        if done.from >= done.to {
            return false;
        }
        if depth > DEEP {
            return true;
        }
        if let Ok(Some(l)) = self.local_chain(e, &[]) {
            return l.value.is_none() && done.holds(l.id.0, u32::from(l.run.slots()));
        }
        match *self.ast.expr(e) {
            Expr::Call { name, args } => {
                args.indices().any(|i| self.touches(self.ast.expr_ids[i], done, depth + 1))
                    || self.function_names(name, done)
            }
            Expr::ArrayCtor { args, .. } => args.indices().any(|i| self.touches(self.ast.expr_ids[i], done, depth + 1)),
            _ => {
                let mut c = [ExprId(0); 3];
                let n = self.expr_children(e, &mut c);
                c[..n].iter().any(|&x| self.touches(x, done, depth + 1))
            }
        }
    }

    /// Whether the shader's function `name`, or one it calls, names the
    /// global that holds the slots `done`.
    fn function_names(&self, name: &'a str, done: Written) -> bool {
        let global =
            self.globals.as_slice().iter().find(|g| g.value.is_none() && done.holds(g.id.0, u32::from(g.run.slots())));
        let Some(global) = global.map(|g| g.name) else { return false };
        let mut calls: AVec<'a, &'a str> = AVec::new();
        if calls.push(self.a, name).is_err() {
            return true;
        }
        let mut k = 0;
        while k < calls.len() {
            let f = calls.as_slice()[k];
            k += 1;
            for d in self.ast.decls.iter() {
                let Decl::Function { name: n, body: Some(body), .. } = *d else { continue };
                if n != f {
                    continue;
                }
                let found = any_expr(self.ast, body, &mut |e| match *self.ast.expr(e) {
                    Expr::Ident(n) => n == global,
                    Expr::Call { name: n, .. } => !calls.as_slice().contains(&n) && calls.push(self.a, n).is_err(),
                    _ => false,
                });
                if found {
                    return true;
                }
            }
        }
        false
    }
}

/// Whether `f` holds of an expression in the statement `s`.
pub(super) fn any_expr<'a>(ast: &Ast<'a>, s: StmtId, f: &mut dyn FnMut(ExprId) -> bool) -> bool {
    fn within<'a>(ast: &Ast<'a>, e: ExprId, f: &mut dyn FnMut(ExprId) -> bool, depth: u32) -> bool {
        if depth > DEEP || f(e) {
            return true;
        }
        let mut in_ = |e: ExprId| within(ast, e, f, depth + 1);
        match *ast.expr(e) {
            Expr::Unary(_, x) | Expr::Field(x, _) => in_(x),
            Expr::Binary(_, a, b) | Expr::Assign(_, a, b) | Expr::Index(a, b) | Expr::Comma(a, b) => in_(a) || in_(b),
            Expr::Select(c, a, b) => in_(c) || in_(a) || in_(b),
            Expr::Call { args, .. } | Expr::ArrayCtor { args, .. } => args.indices().any(|i| in_(ast.expr_ids[i])),
            /* `a.length()` is a constant */
            Expr::Length(_)
            | Expr::Ident(_)
            | Expr::IntLit(_)
            | Expr::UintLit(_)
            | Expr::FloatLit(_)
            | Expr::BoolLit(_) => false,
        }
    }
    let decl = |d: DeclId, f: &mut dyn FnMut(ExprId) -> bool| match *ast.decl(d) {
        Decl::Var { init: Some(e), .. } => within(ast, e, f, 0),
        _ => false,
    };
    let cond = |c: Cond, f: &mut dyn FnMut(ExprId) -> bool| match c {
        Cond::Expr(e) => within(ast, e, f, 0),
        Cond::Decl(d) => decl(d, f),
    };
    match *ast.stmt(s) {
        Stmt::Expr(e) | Stmt::Return(e) => e.is_some_and(|e| within(ast, e, f, 0)),
        Stmt::Break | Stmt::Continue | Stmt::Discard | Stmt::Case(_) => false,
        Stmt::Decl(r) => r.indices().any(|i| decl(ast.decl_ids[i], f)),
        Stmt::Block(r) => r.indices().any(|i| any_expr(ast, ast.stmt_ids[i], f)),
        Stmt::If { cond: c, then_s, else_s } => {
            within(ast, c, f, 0) || any_expr(ast, then_s, f) || else_s.is_some_and(|e| any_expr(ast, e, f))
        }
        Stmt::While { cond: c, body } => cond(c, f) || any_expr(ast, body, f),
        Stmt::DoWhile { body, cond: c } => any_expr(ast, body, f) || within(ast, c, f, 0),
        Stmt::For { init, cond: c, step, body } => {
            init.is_some_and(|s| any_expr(ast, s, f))
                || c.is_some_and(|c| cond(c, f))
                || step.is_some_and(|e| within(ast, e, f, 0))
                || any_expr(ast, body, f)
        }
        Stmt::Switch { sel, body } => within(ast, sel, f, 0) || any_expr(ast, body, f),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The run of a vertex shader's IR on the attributes `v` (1, 2, 3, 4) and
    /// `w` (5, 6, 7, 8), as every back end that reads the IR runs it: its
    /// locals and `gl_Position`.
    struct Run<'m, 'a> {
        m: &'m ir::Module<'a>,
        vals: std::vec::Vec<[f32; 4]>,
        locals: std::vec::Vec<[f32; 4]>,
        out: [f32; 4],
    }

    impl Run<'_, '_> {
        fn src(&self, s: Src) -> [f32; 4] {
            let v = self.vals[s.val.0 as usize];
            s.swizzle.map(|k| v[usize::from(k)])
        }

        fn op(&mut self, i: usize) {
            let v = match self.m.instrs[i] {
                Op::ConstF32(b) => b.map(f32::from_bits),
                Op::ConstBool(b) => b.map(|b| f32::from(u8::from(b))),
                Op::LoadInput { slot: ir::IoSlot::Attrib(k), .. } => {
                    let k = f32::from(k) * 4.0;
                    [k + 1.0, k + 2.0, k + 3.0, k + 4.0]
                }
                Op::LoadLocal { local, index: None, .. } => self.locals[local.0 as usize],
                Op::StoreLocal { local, index: None, src, write_mask } => {
                    let v = self.src(src);
                    for (k, x) in v.iter().enumerate().filter(|(k, _)| write_mask & (1 << k) != 0) {
                        self.locals[local.0 as usize][k] = *x;
                    }
                    v
                }
                Op::StoreOutput { slot: ir::IoSlot::Position, src } => {
                    self.out = self.src(src);
                    self.out
                }
                Op::Alu(op, s) => {
                    let [a, b, c] = s.map(|s| if (s.val.0 as usize) < i { self.src(s) } else { [0.0; 4] });
                    core::array::from_fn(|k| match op {
                        ir::AluOp::Fadd => a[k] + b[k],
                        ir::AluOp::Fmul => a[k] * b[k],
                        ir::AluOp::Fneg => -a[k],
                        ir::AluOp::Flt => f32::from(u8::from(a[k] < b[k])),
                        ir::AluOp::Bcsel => [c[k], b[k]][usize::from(a[k] != 0.0)],
                        _ => panic!("{op:?}"),
                    })
                }
                ref o => panic!("{o:?}"),
            };
            self.vals[i] = v;
        }

        fn list(&mut self, r: ir::Range) {
            for k in r.first..r.first + r.len {
                match self.m.nodes[k as usize] {
                    Node::Instr(i) => self.op(i.0 as usize),
                    Node::If { cond, then_, else_ } => {
                        let taken = if self.src(cond)[0] != 0.0 { then_ } else { else_ };
                        self.list(taken);
                    }
                    /* the end of `main` */
                    Node::Return => return,
                    n => panic!("{n:?}"),
                }
            }
        }
    }

    pub(in super::super) fn position(src: &str) -> [f32; 4] {
        let mut buf = std::vec![0u8; 1 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Vertex, src).unwrap_or_else(|e| panic!("{src}: {} at {:?}", e.msg, e.tok));
        let m = &l.module;
        let mut r = Run {
            m,
            vals: std::vec![[f32::NAN; 4]; m.instrs.len()],
            locals: std::vec![[f32::NAN; 4]; m.locals.len()],
            out: [f32::NAN; 4],
        };
        r.list(m.body);
        r.out
    }

    const S: &str = "attribute vec4 v; attribute vec4 w; struct S { float a; float b; };";
    const T: &str = "attribute vec4 v; attribute vec4 w; struct T { float x; float y; }; struct S { T t; float c; };";
    const PUT_S: &str = "gl_Position = vec4(s.a, s.b, w.x, w.y); }";
    const PUT_T: &str = "gl_Position = vec4(s.t.x, s.t.y, s.c, w.y); }";

    fn check(head: &str, body: &str, put: &str, want: [f32; 4]) {
        assert_eq!(position(&std::format!("{head} {body} {put}")), want, "{body}");
    }

    /// An argument reads the value the structure had before the assignment.
    #[test]
    fn a_structure_is_assigned_after_its_constructor_is_evaluated() {
        check(S, "void main() { S s = S(v.x, v.y); s = S(s.b, s.a);", PUT_S, [2.0, 1.0, 5.0, 6.0]);
        check(S, "void main() { S s = S(v.x, v.y); s = S(s.b, s.a = 9.0);", PUT_S, [2.0, 9.0, 5.0, 6.0]);
        check(
            S,
            "void main() { S s = S(v.x, v.y); s = v.x < v.y ? S(s.b, s.a) : S(s.a, s.a);",
            PUT_S,
            [2.0, 1.0, 5.0, 6.0],
        );
        check(S, "void main() { S s = S(v.x, v.y); s = (s.a += 6.0, S(s.b, s.a));", PUT_S, [2.0, 7.0, 5.0, 6.0]);
        let t = "void main() { S s = S(T(v.x, v.y), v.z);";
        check(T, &std::format!("{t} s.t = T(s.t.y, s.t.x);"), PUT_T, [2.0, 1.0, 3.0, 6.0]);
        check(T, &std::format!("{t} s = S(T(s.t.y, s.t.x), s.t.x);"), PUT_T, [2.0, 1.0, 1.0, 6.0]);
        check(T, &std::format!("{t} s = S(T(s.c, s.t.x), s.t.y);"), PUT_T, [3.0, 1.0, 2.0, 6.0]);
    }

    /// An element of an array of structures, and a parameter.
    #[test]
    fn an_element_and_a_parameter_are_assigned_after_their_constructor() {
        let e = "void main() { S e[2]; e[0] = S(v.x, v.y); e[1] = S(v.z, v.w);";
        let put = "gl_Position = vec4(e[0].a, e[0].b, e[1].a, e[1].b); }";
        check(S, &std::format!("{e} e[1] = S(e[1].b, e[1].a);"), put, [1.0, 2.0, 4.0, 3.0]);
        check(S, &std::format!("{e} e[1] = S(e[0].b, e[0].a);"), put, [1.0, 2.0, 2.0, 1.0]);
        check(
            S,
            "void f(inout S s) { s = S(s.b, s.a); } void main() { S s = S(v.x, v.y); f(s);",
            PUT_S,
            [2.0, 1.0, 5.0, 6.0],
        );
        check(
            S,
            "void f(out S r, in S s) { r = S(s.b, s.a); } void main() { S s = S(v.x, v.y); f(s, s);",
            PUT_S,
            [2.0, 1.0, 5.0, 6.0],
        );
    }

    /// A function that reads the global its value is assigned to, in its
    /// `return` or called by an argument.
    #[test]
    fn a_function_reads_the_global_before_its_value_is_assigned() {
        check(
            S,
            "S s; S f() { return S(s.b, s.a); } void main() { s = S(v.x, v.y); s = f();",
            PUT_S,
            [2.0, 1.0, 5.0, 6.0],
        );
        check(
            S,
            "S s; float f() { return s.a; } float g() { return f(); } void main() { s = S(v.x, v.y); s = S(s.b, g());",
            PUT_S,
            [2.0, 1.0, 5.0, 6.0],
        );
    }

    /// A value that reads nothing written before it is made in place: the
    /// assignment adds no slot. One that reads such a member adds its own.
    #[test]
    fn a_value_that_reads_no_written_member_is_made_in_place() {
        let slots = |body: &str, put: &str| {
            let src = std::format!(
                "{S} float f(float x) {{ return x * w.x; }} S s; void main() {{ s = S(v.x, v.y); {body} {put}"
            );
            let mut buf = std::vec![0u8; 1 << 20];
            let a = Arena::new(&mut buf);
            let l = compile_to_ir(&a, Stage::Vertex, &src).unwrap_or_else(|e| panic!("{src}: {}", e.msg));
            l.module.locals.len()
        };
        let none = slots("", PUT_S);
        for body in ["s = S(s.a * 2.0, s.b);", "s = S(v.y, v.x);", "s = S(s.b, v.x);"] {
            assert_eq!(slots(body, PUT_S), none, "{body}");
        }
        assert_eq!(slots("s = S(s.b, s.a);", PUT_S), none + 2);
        /* a call of a function that does not name the global */
        assert_eq!(
            slots("s = S(f(v.y), f(v.x));", PUT_S),
            slots("float a = f(v.y); float b = f(v.x); s = S(a, b);", PUT_S) - 2
        );
    }

    /// GLSL ES 3.00's arrays.
    #[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
    #[test]
    fn an_array_is_assigned_after_its_constructor_is_evaluated() {
        let h = "#version 300 es\nin vec4 v; in vec4 w; struct S { float a; float b; };";
        let put = "gl_Position = vec4(x[0], x[1], x[2], w.y); }";
        let x = "void main() { float x[3] = float[3](v.x, v.y, v.z);";
        check(h, &std::format!("{x} x = float[3](x[2], x[0], x[1]);"), put, [3.0, 1.0, 2.0, 6.0]);
        check(h, "void f(inout float x[3]) { x = float[3](x[2], x[0], x[1]); } void main() { float x[3] = float[3](v.x, v.y, v.z); f(x);", put, [3.0, 1.0, 2.0, 6.0]);
        check(h, "float x[3]; float[3] f() { return float[3](x[2], x[0], x[1]); } void main() { x = float[3](v.x, v.y, v.z); x = f();", put, [3.0, 1.0, 2.0, 6.0]);
        check(
            h,
            "void main() { S x[2] = S[2](S(v.x, v.y), S(v.z, v.w)); x = S[2](x[1], x[0]);",
            "gl_Position = vec4(x[0].a, x[0].b, x[1].a, x[1].b); }",
            [3.0, 4.0, 1.0, 2.0],
        );
    }
}
