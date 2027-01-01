// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which varyings Mesa 26.2.1 still names when its link starts, from the
//! tree: the varyings `remove_dead_varyings_pre_linking`
//! (gl_nir_linker.c:1182-1191, called at :4104; paths under
//! `src/compiler/glsl/`) keeps, because a dereference of them is left.
//!
//! What is left is decided by GLSL IR at compile time, before any NIR:
//! `ast_to_hir` makes the statements, `lower_builtins` inlines the
//! built-ins (glsl_parser_extras.cpp:2493), and `do_common_optimization`
//! runs once (:2291, :2597-2612). Three of its passes drop a dereference:
//!
//! - `do_if_simplification` (opt_if_simplification.cpp:71-99, inner `if`s
//!   first) removes an `if` with no instruction in either branch, and
//!   replaces one whose condition is a constant expression
//!   (`constant_expression_value`) by the branch it takes;
//! - `do_dead_code_unlinked` (opt_dead_code.cpp:45-130, :140-158), once per
//!   function body: a variable declared in the body that is never read
//!   (its references are all assignments, counted before anything is
//!   removed, ir_variable_refcount.cpp:91-143) loses its assignments, and
//!   the reads in them. A global or a parameter is not declared in the
//!   body and keeps them; a call is never removed, and its return
//!   variable is referenced by it (ir_hv_accept.cpp:331-350);
//! - `do_lower_jumps` (lower_jumps.cpp:257-310, :565-575) removes what
//!   follows a `break`, `continue` or `return` in its block, and what
//!   follows an `if` both of whose branches end in one.
//!
//! The link then inlines the calls into `main` and drops every other
//! function (`gl_nir_inline_functions`, gl_nir_linker.c:141-160), so a
//! function no live statement calls takes its reads along. The other
//! passes of the round move reads but do not drop one, with one exception:
//! `do_minmax_prune` (opt_minmax.cpp:330-430) drops an operand of a min or
//! max that constants make redundant; a stage whose constants can make
//! one is refused here ([`Scan::crossing`]).
//!
//! The statements are the ones `ast_to_hir` makes (ast_to_hir.cpp,
//! ast_function.cpp of 26.2.1), as far as a read's fate depends on them:
//!
//! - an expression statement keeps no value: a bare operation makes no
//!   instruction, and a temporary it fills is never read;
//! - an assignment, `++` and `--` are assignments; one whose value is used
//!   goes through an `assignment_tmp` (:1081-1092), and so does a
//!   declaration's initializer (:4895), whose read therefore stays;
//! - a constructor that is not a constant fills a `vec_ctor` (or
//!   `mat_ctor`, `record_ctor`) by assignments, except a scalar's and a
//!   vector's of one scalar, which read their argument in place
//!   (ast_function.cpp:1504-1531, :2442-2475);
//! - a call that is not a constant has a `<name>_retval`: a built-in's
//!   inlined body assigns it, its `in` parameters replaced by the
//!   arguments (opt_function_inlining.cpp:102-125, :167-260); a user
//!   function's call statement holds the arguments (ast_function.cpp:
//!   570-693), an `out` argument that is not a whole variable through an
//!   `inout_tmp` (:466-534);
//! - `&&` and `||` whose right side makes an instruction, and `?:` unless
//!   its condition is a constant and neither side makes one, fill a
//!   temporary in an `if` (ast_to_hir.cpp:1664-1745, :1904-1975);
//! - a loop tests `if (!cond) break;` at its top, a `do` loop in its
//!   continue list, after the `for` step (:7337-7420).
//!
//! The result is recorded by `lower.rs` with the origin table
//! (`ir::Module::varying_use`); `mali::snir::link_varyings` reads it. A
//! shape this module does not follow refuses the stage's varyings by name.

use super::arena::{AVec, Arena, ArenaError};
use super::ast::{Ast, BaseType, BinOp, Cond, Decl, DeclId, Expr, ExprId, ParamDirection, Stmt, StmtId};
use super::ast::{StorageQualifier, UnOp};
use super::fold::fold_float;
use super::ir::{AluOp, Prec, VaryingUse};
use super::precision::Precs;
use super::sema::{self, ExprTypes};

/// The stage's varyings (the vertex shader's outputs, the fragment
/// shader's inputs) and whether Mesa still names each when the link starts.
pub struct Uses<'a> {
    /// The shape that stopped the scan: every varying is refused with it.
    refused: Option<&'static str>,
    /// Each varying by its declared name.
    varyings: &'a [(&'a str, bool)],
}

impl Uses<'_> {
    /// The record of the declaration `name` (the front end's name: an array
    /// element `v[1]` or a member `s.m` is its variable's).
    pub fn of(&self, name: &str) -> VaryingUse {
        if let Some(w) = self.refused {
            return VaryingUse::Refused(w);
        }
        let root = name.split(['[', '.']).next().unwrap_or(name);
        match self.varyings.iter().find(|v| v.0 == root) {
            Some(&(_, true)) => VaryingUse::Used,
            Some(&(_, false)) => VaryingUse::Unused,
            None => VaryingUse::Refused("a varying the scan of GLSL IR's statements did not declare"),
        }
    }
}

/// The scan of `ast`: which varyings GLSL IR still dereferences after the
/// compile-time passes, in a function the link keeps. `precs` is the
/// precision scan of the same tree, whose [`Precs::folds`] says which
/// expressions are constant expressions.
pub fn scan<'a>(
    a: &Arena<'a>,
    ast: &Ast<'a>,
    types: &ExprTypes<'a>,
    precs: &Precs<'a>,
) -> Result<Uses<'a>, ArenaError> {
    let mut s = Scan {
        a,
        ast,
        types,
        precs,
        vars: AVec::new(),
        scope: AVec::new(),
        sts: AVec::new(),
        reads: AVec::new(),
        pending: AVec::new(),
        blocks: 0,
        cur: 0,
        funcs: AVec::new(),
        bounded: AVec::new(),
        flows: AVec::new(),
        start: &[],
        items: &[],
        made: None,
        evals: core::cell::Cell::new(0),
    };
    match s.run() {
        Ok(used) => {
            let mut out = AVec::new();
            for (v, u) in s.vars.as_slice().iter().zip(used) {
                if v.kind == Kind::Varying {
                    out.push(a, (v.name, *u))?;
                }
            }
            Ok(Uses { refused: None, varyings: out.into_slice() })
        }
        Err(Stop::Oom) => Err(ArenaError::OutOfScratch),
        Err(Stop::Refused(w)) => Ok(Uses { refused: Some(w), varyings: &[] }),
    }
}

/// Why the scan stopped.
enum Stop {
    /// A shape it does not follow, by name.
    Refused(&'static str),
    Oom,
}

impl From<ArenaError> for Stop {
    fn from(_: ArenaError) -> Stop {
        Stop::Oom
    }
}

type S<T> = Result<T, Stop>;

fn refuse<T>(what: &'static str) -> S<T> {
    Err(Stop::Refused(what))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Declared outside every function body: a global, a uniform, a
    /// built-in variable. Never dead code.
    Global,
    /// A global varying: a vertex shader's output, a fragment shader's
    /// input.
    Varying,
    /// Declared in a function body: a local, or a temporary of
    /// `ast_to_hir`.
    Local,
    /// A function parameter: not declared in the body.
    Param,
}

#[derive(Clone, Copy)]
struct Var<'a> {
    name: &'a str,
    kind: Kind,
    /// A `const` variable's initializer, for [`Scan::eval`].
    konst: Option<ExprId>,
    /// A mediump or lowp float variable `lower_precision` stores at 16
    /// bits (`lower_variables_visitor::visit(ir_variable *)`,
    /// lower_precision.cpp:1023-1061, with panfrost's `fp16` and
    /// `glsl_16bit_consts`): passed whole to an `out` or `inout` parameter,
    /// it goes through a 32-bit `lowerp` (:1282-1318).
    medium: bool,
}

/// One GLSL IR statement, as far as the passes above look at it.
#[derive(Clone, Copy)]
enum Op {
    /// The declaration of a variable (an instruction of its block).
    Decl(u32),
    /// An assignment to the variable; its reads are the right side's and
    /// the left side's indices.
    Assign(u32),
    /// A call of the user function `DeclId` (its definition); its reads
    /// are the arguments and its return variable.
    Call(DeclId),
    If {
        then_: u32,
        else_: u32,
        /// The condition's value when it is a constant expression.
        konst: Konst,
    },
    Loop {
        body: u32,
        /// The continue list: the `for` step, the `do` loop's test.
        cont: u32,
    },
    /// A jump of [`CONTINUE`], [`BREAK`] or [`RETURN`] strength.
    Jump(u8),
    Discard,
}

/// What `do_if_simplification` sees of an `if`'s condition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Konst {
    /// Not a constant expression.
    No,
    /// A constant expression of this value.
    Is(bool),
    /// A constant expression whose value [`Scan::eval`] does not work out:
    /// the scan is run for both values, and refuses when they differ.
    Unsure,
}

/// How many `if`s of a [`Konst::Unsure`] condition the scan runs both ways
/// (2^n runs).
const MAX_UNSURE: usize = 4;

/// How deep [`Scan::eval`] goes: an expression as deep as the parser takes,
/// and some `const` variables, each in the initialiser of the one before.
const MAX_EVAL: u32 = 80;

/// `jump_strength` (lower_jumps.cpp:90-100), in its order.
const CONTINUE: u8 = 2;
const BREAK: u8 = 3;
const RETURN: u8 = 4;

#[derive(Clone, Copy)]
struct St {
    op: Op,
    block: u32,
    /// (first, count) in [`Scan::reads`].
    reads: (u32, u32),
    /// Not removed by a pass.
    live: bool,
    /// An `if` `do_if_simplification` replaced by the branch it takes.
    taken: Option<bool>,
}

/// The variable a name not declared in the shader stands for (a built-in
/// variable): a global.
const BUILTIN: u32 = 0;

struct Scan<'x, 'a> {
    a: &'x Arena<'a>,
    ast: &'x Ast<'a>,
    types: &'x ExprTypes<'a>,
    precs: &'x Precs<'a>,
    vars: AVec<'a, Var<'a>>,
    /// The names in scope, innermost last.
    scope: AVec<'a, (&'a str, u32)>,
    sts: AVec<'a, St>,
    reads: AVec<'a, u32>,
    /// The reads of the expression being made, a stack: an expression's
    /// reads are on top until the statement that holds them takes them.
    pending: AVec<'a, u32>,
    blocks: u32,
    /// The block statements are made in.
    cur: u32,
    /// Each function definition and its body's block.
    funcs: AVec<'a, (DeclId, u32)>,
    /// The constant bounds of the stage's max and min calls.
    bounded: AVec<'a, Bounded>,
    /// The variables whose value is another's or a min's or max's, whole
    /// ([`Scan::whole`]): it, and what it is.
    flows: AVec<'a, (u32, u32)>,
    /// The statements of each block, in order: `items[start[b]..start[b + 1]]`.
    start: &'a [u32],
    items: &'a [u32],
    /// The left operand of the operator [`Scan::expr`] is about to make,
    /// made already, and where its reads begin.
    made: Option<(ExprId, usize)>,
    /// How deep [`Scan::eval`] is.
    evals: core::cell::Cell<u32>,
}

impl<'x, 'a> Scan<'x, 'a> {
    /// The statements, then the passes over them; each variable a
    /// statement the link keeps names.
    fn run(&mut self) -> S<&'a [bool]> {
        self.new_var("", Kind::Global, None, false)?;
        for &d in self.ast.top {
            match *self.ast.decl(d) {
                Decl::Var { storage, name, init, .. } => {
                    let kind = if storage == StorageQualifier::Varying { Kind::Varying } else { Kind::Global };
                    let konst = init.filter(|_| storage == StorageQualifier::Const);
                    /* a global of no storage qualifier is `ir_var_auto`, which
                     * `lower_precision` lowers as a local */
                    let medium = storage == StorageQualifier::None && self.precs.decl(d) == Prec::Medium;
                    let v = self.new_var(name, kind, konst, medium)?;
                    self.scope.push(self.a, (name, v))?;
                }
                Decl::Function { body: Some(_), .. } => self.function(d)?,
                _ => {}
            }
        }
        self.crossing()?;
        self.index()?;
        let mut unsure = AVec::new();
        for (i, s) in self.sts.as_slice().iter().enumerate() {
            if let Op::If { konst: Konst::Unsure, .. } = s.op {
                unsure.push(self.a, i)?;
            }
        }
        if unsure.len() > MAX_UNSURE {
            return refuse("more constant conditions whose value the scan does not work out than it runs both ways");
        }
        let mut first: Option<&'a [bool]> = None;
        for bits in 0..1usize << unsure.len() {
            for s in self.sts.as_mut_slice() {
                s.live = true;
                s.taken = None;
            }
            for (k, &i) in unsure.as_slice().iter().enumerate() {
                if let Op::If { ref mut konst, .. } = self.sts[i].op {
                    *konst = Konst::Is(bits >> k & 1 != 0);
                }
            }
            for f in 0..self.funcs.len() {
                let root = self.funcs[f].1;
                self.simplify(root);
            }
            self.dead_code()?;
            for f in 0..self.funcs.len() {
                let root = self.funcs[f].1;
                self.jumps(root);
            }
            let used = self.used()?;
            match first {
                None => first = Some(used),
                Some(u) if u == used => {}
                Some(_) => {
                    return refuse(
                        "a constant condition whose value the scan does not work out (a built-in it does not \
                         fold) and on which a varying's use depends",
                    )
                }
            }
        }
        Ok(first.unwrap_or(&[]))
    }

    fn new_var(&mut self, name: &'a str, kind: Kind, konst: Option<ExprId>, medium: bool) -> S<u32> {
        self.vars.push(self.a, Var { name, kind, konst, medium })?;
        Ok(self.vars.len() as u32 - 1)
    }

    fn lookup(&self, name: &str) -> u32 {
        self.scope.as_slice().iter().rev().find(|s| s.0 == name).map_or(BUILTIN, |s| s.1)
    }

    fn cut_scope(&mut self, n: usize) {
        while self.scope.len() > n {
            self.scope.pop();
        }
    }

    /* ---- making the statements ----------------------------------------- */

    fn mark(&self) -> usize {
        self.pending.len()
    }

    fn cut(&mut self, m: usize) {
        while self.pending.len() > m {
            self.pending.pop();
        }
    }

    fn push(&mut self, v: u32) -> S<()> {
        self.pending.push(self.a, v)?;
        Ok(())
    }

    fn block(&mut self) -> u32 {
        self.blocks += 1;
        self.blocks - 1
    }

    /// A statement in the current block reading `pending[lo..hi]`.
    fn emit(&mut self, op: Op, lo: usize, hi: usize) -> S<()> {
        let first = self.reads.len() as u32;
        for i in lo..hi {
            let v = self.pending[i];
            self.reads.push(self.a, v)?;
        }
        let st = St { op, block: self.cur, reads: (first, (hi - lo) as u32), live: true, taken: None };
        self.sts.push(self.a, st)?;
        Ok(())
    }

    /// A statement taking the reads above `m`.
    fn stmt(&mut self, op: Op, m: usize) -> S<()> {
        self.emit(op, m, self.pending.len())?;
        self.cut(m);
        Ok(())
    }

    /// The reads above `m`, taken off the stack.
    fn take(&mut self, m: usize) -> S<&'a [u32]> {
        let r = self.a.alloc_copy(&self.pending.as_slice()[m..])?;
        self.cut(m);
        Ok(r)
    }

    /// A temporary of `ast_to_hir`, declared in the current block.
    fn temp(&mut self) -> S<u32> {
        let t = self.new_var("", Kind::Local, None, false)?;
        let m = self.mark();
        self.stmt(Op::Decl(t), m)?;
        Ok(t)
    }

    /// Whether a statement was made in block `b` since statement `n0`.
    fn made_in(&self, n0: usize, b: u32) -> bool {
        self.sts.as_slice()[n0..].iter().any(|s| s.block == b)
    }

    fn function(&mut self, d: DeclId) -> S<()> {
        let Decl::Function { params, body: Some(body), .. } = *self.ast.decl(d) else { return Ok(()) };
        let n = self.scope.len();
        for p in &self.ast.params[params.indices()] {
            if let Some(name) = p.name {
                let v = self.new_var(name, Kind::Param, None, false)?;
                self.scope.push(self.a, (name, v))?;
            }
        }
        let root = self.block();
        self.cur = root;
        self.funcs.push(self.a, (d, root))?;
        let r = self.stmt_node(body);
        self.cut_scope(n);
        r
    }

    fn stmt_node(&mut self, id: StmtId) -> S<()> {
        match *self.ast.stmt(id) {
            Stmt::Expr(None) => Ok(()),
            Stmt::Expr(Some(e)) => self.expr_stmt(e),
            Stmt::Decl(r) => {
                for i in r.indices() {
                    self.local(self.ast.decl_ids[i])?;
                }
                Ok(())
            }
            Stmt::Block(r) => {
                let n = self.scope.len();
                for i in r.indices() {
                    self.stmt_node(self.ast.stmt_ids[i])?;
                }
                self.cut_scope(n);
                Ok(())
            }
            Stmt::If { cond, then_s, else_s } => {
                let mc = self.mark();
                let konst = self.condition(cond)?;
                let save = self.cur;
                let then_ = self.block();
                self.cur = then_;
                self.stmt_node(then_s)?;
                let else_ = self.block();
                self.cur = else_;
                if let Some(s) = else_s {
                    self.stmt_node(s)?;
                }
                self.cur = save;
                self.stmt(Op::If { then_, else_, konst }, mc)
            }
            Stmt::While { cond, body } => {
                let n = self.scope.len();
                let r = self.loop_of(None, Some(cond), None, body, None);
                self.cut_scope(n);
                r
            }
            Stmt::DoWhile { body, cond } => self.loop_of(None, None, None, body, Some(cond)),
            Stmt::For { init, cond, step, body } => {
                let n = self.scope.len();
                let r = self.loop_of(init, cond, step, body, None);
                self.cut_scope(n);
                r
            }
            Stmt::Break => self.stmt(Op::Jump(BREAK), self.mark()),
            Stmt::Continue => self.stmt(Op::Jump(CONTINUE), self.mark()),
            Stmt::Discard => self.stmt(Op::Discard, self.mark()),
            Stmt::Return(e) => {
                let m = self.mark();
                if let Some(e) = e {
                    self.expr(e)?;
                }
                self.stmt(Op::Jump(RETURN), m)
            }
            Stmt::Switch { .. } | Stmt::Case(_) => refuse("a switch statement (its GLSL IR is not followed here)"),
        }
    }

    /// An `if`'s or a loop test's condition: its reads pushed, and its value
    /// when it is a constant expression.
    fn condition(&mut self, c: ExprId) -> S<Konst> {
        if !self.precs.folds(c) {
            self.expr(c)?;
            return Ok(Konst::No);
        }
        /* a sequence's value is its last operand's (ast_to_hir.cpp:2200):
         * the precision scan does not call it a constant expression, and
         * Mesa may */
        if matches!(*self.ast.expr(c), Expr::Comma(..)) {
            return refuse("a comma expression as a condition");
        }
        Ok(self.eval_bool(c)?.map_or(Konst::Unsure, Konst::Is))
    }

    /// `ast_iteration_statement::hir` (ast_to_hir.cpp:7370-7420): the init
    /// statement, then the loop; the step in the continue list, the test at
    /// the top of the body (`while`, `for`) or in the continue list (`do`).
    fn loop_of(
        &mut self,
        init: Option<StmtId>,
        test: Option<Cond>,
        step: Option<ExprId>,
        body: StmtId,
        do_test: Option<ExprId>,
    ) -> S<()> {
        if let Some(i) = init {
            self.stmt_node(i)?;
        }
        let save = self.cur;
        let (lb, cb) = (self.block(), self.block());
        self.cur = cb;
        if let Some(e) = step {
            let m = self.mark();
            self.expr(e)?;
            self.cut(m);
        }
        self.cur = lb;
        if let Some(c) = test {
            self.loop_test(c)?;
        }
        let n = self.scope.len();
        self.stmt_node(body)?;
        self.cut_scope(n);
        if let Some(c) = do_test {
            self.cur = cb;
            self.loop_test(Cond::Expr(c))?;
        }
        self.cur = save;
        self.stmt(Op::Loop { body: lb, cont: cb }, self.mark())
    }

    /// `if (!cond) break;` (`condition_to_hir`, ast_to_hir.cpp:7337-7366).
    fn loop_test(&mut self, c: Cond) -> S<()> {
        let m = self.mark();
        let konst = match c {
            Cond::Expr(e) => match self.condition(e)? {
                Konst::Is(b) => Konst::Is(!b),
                k => k,
            },
            Cond::Decl(d) => {
                self.local(d)?;
                if let Decl::Var { name, .. } = *self.ast.decl(d) {
                    let v = self.lookup(name);
                    self.push(v)?;
                }
                Konst::No
            }
        };
        let save = self.cur;
        let (then_, else_) = (self.block(), self.block());
        self.cur = then_;
        self.stmt(Op::Jump(BREAK), self.mark())?;
        self.cur = save;
        self.stmt(Op::If { then_, else_, konst }, m)
    }

    /// A declaration in a function body (`ast_declarator_list::hir`): the
    /// variable, and an initializer through an `assignment_tmp`
    /// (`process_initializer`, ast_to_hir.cpp:4895).
    fn local(&mut self, d: DeclId) -> S<()> {
        let Decl::Var { storage, name, init, .. } = *self.ast.decl(d) else { return Ok(()) };
        let m = self.mark();
        let mut from = None;
        if let Some(e) = init {
            self.expr(e)?;
            from = self.whole(e);
        }
        let konst = init.filter(|_| storage == StorageQualifier::Const);
        let medium = self.precs.decl(d) == Prec::Medium;
        let v = self.new_var(name, Kind::Local, konst, medium)?;
        let md = self.mark();
        self.stmt(Op::Decl(v), md)?;
        if init.is_some() {
            let t = self.temp()?;
            self.stmt(Op::Assign(t), m)?;
            self.push(t)?;
            self.stmt(Op::Assign(v), m)?;
            self.flow(v, from)?;
        }
        self.scope.push(self.a, (name, v))?;
        Ok(())
    }

    /// An expression statement: no value is kept (`hir_no_rvalue`).
    fn expr_stmt(&mut self, e: ExprId) -> S<()> {
        if self.precs.folds(e) {
            return Ok(());
        }
        match *self.ast.expr(e) {
            Expr::Assign(op, l, r) => self.assign(op, l, r, false),
            Expr::Unary(UnOp::PreInc | UnOp::PreDec, x) => self.incdec(x, true, false),
            Expr::Unary(UnOp::PostInc | UnOp::PostDec, x) => self.incdec(x, false, false),
            _ => {
                let m = self.mark();
                self.expr(e)?;
                self.cut(m);
                Ok(())
            }
        }
    }

    /// The reads of `e`'s value pushed; the statements it makes made.
    ///
    /// A chain of binary operators is made from its lowest up
    /// ([`Ast::spine`]): an operator makes its left operand first, and finds
    /// it `made`.
    fn expr(&mut self, e: ExprId) -> S<()> {
        if self.made.take_if(|m| m.0 == e).is_some() {
            return Ok(());
        }
        let (ast, precs, m) = (self.ast, self.precs, self.mark());
        let mut spine = ast.spine(e, |x| !precs.folds(x));
        while let Some(x) = spine.next(ast) {
            self.expr_node(x)?;
            if x == e {
                return Ok(());
            }
            self.made = Some((x, m));
        }
        self.expr_node(e)
    }

    fn expr_node(&mut self, e: ExprId) -> S<()> {
        if self.precs.folds(e) {
            /* a constant expression: no variable a dead-code decision
             * reads, and no statement where `ast_to_hir` folds it */
            return Ok(());
        }
        match *self.ast.expr(e) {
            Expr::IntLit(_) | Expr::UintLit(_) | Expr::FloatLit(_) | Expr::BoolLit(_) | Expr::Length(_) => Ok(()),
            Expr::Ident(n) => {
                let v = self.lookup(n);
                self.push(v)
            }
            Expr::Unary(UnOp::PreInc | UnOp::PreDec, x) => self.incdec(x, true, true),
            Expr::Unary(UnOp::PostInc | UnOp::PostDec, x) => self.incdec(x, false, true),
            Expr::Unary(_, x) => self.expr(x),
            Expr::Binary(op @ (BinOp::AndAnd | BinOp::OrOr), x, y) => self.logic(x, y, op == BinOp::AndAnd),
            Expr::Binary(_, x, y) | Expr::Index(x, y) => {
                self.expr(x)?;
                self.expr(y)
            }
            Expr::Assign(op, l, r) => self.assign(op, l, r, true),
            Expr::Select(c, t, f) => self.select(c, t, f),
            Expr::Field(b, _) => self.expr(b),
            Expr::Comma(x, y) => {
                let m = self.mark();
                self.expr(x)?;
                self.cut(m);
                self.expr(y)
            }
            Expr::ArrayCtor { args, .. } => self.filled(&self.ast.expr_ids[args.indices()], false),
            Expr::Call { name, args } => self.call(e, name, &self.ast.expr_ids[args.indices()]),
        }
    }

    /// The variable an assignment's left side names; its indices' reads
    /// pushed.
    fn lvalue(&mut self, l: ExprId) -> S<u32> {
        match *self.ast.expr(l) {
            Expr::Ident(n) => Ok(self.lookup(n)),
            Expr::Index(b, i) => {
                let v = self.lvalue(b)?;
                self.expr(i)?;
                Ok(v)
            }
            Expr::Field(b, _) => self.lvalue(b),
            _ => refuse("an assignment to an expression that names no variable"),
        }
    }

    /// `l = r` or `l op= r` (`do_assignment`, ast_to_hir.cpp:954-1100); with
    /// `rvalue` through an `assignment_tmp`, whose read is the value.
    fn assign(&mut self, op: Option<BinOp>, l: ExprId, r: ExprId, rvalue: bool) -> S<()> {
        let m = self.mark();
        let target = self.lvalue(l)?;
        let mr = self.mark();
        self.expr(r)?;
        if op.is_none() && matches!(self.ast.expr(l), Expr::Ident(_)) {
            self.flow(target, self.whole(r))?;
        }
        if op.is_some() {
            /* `l = l op r` */
            self.push(target)?;
        }
        if !rvalue {
            return self.stmt(Op::Assign(target), m);
        }
        let t = self.temp()?;
        self.stmt(Op::Assign(t), mr)?;
        self.push(t)?;
        self.stmt(Op::Assign(target), m)?;
        self.push(t)
    }

    /// `++` and `--` (ast_to_hir.cpp:2012-2066): `x = x ± 1`; the post forms
    /// copy `x` to a `_post_incdec_tmp` first, which is the value.
    fn incdec(&mut self, x: ExprId, pre: bool, rvalue: bool) -> S<()> {
        let m = self.mark();
        let target = self.lvalue(x)?;
        self.push(target)?;
        if pre && !rvalue {
            return self.stmt(Op::Assign(target), m);
        }
        let t = self.temp()?;
        let hi = self.mark();
        self.emit(Op::Assign(t), m, hi)?;
        self.stmt(Op::Assign(target), m)?;
        if rvalue {
            self.push(t)?;
        }
        Ok(())
    }

    /// `x && y`, `x || y`: an expression, or, when `y` makes an
    /// instruction, `if (x) { y's; and_tmp = y; } else and_tmp = false;`.
    fn logic(&mut self, x: ExprId, y: ExprId, and: bool) -> S<()> {
        let mx = match self.made {
            Some((l, m)) if l == x => m,
            _ => self.mark(),
        };
        let konst = self.condition(x)?;
        let save = self.cur;
        let n0 = self.sts.len();
        let yb = self.block();
        self.cur = yb;
        let my = self.mark();
        self.expr(y)?;
        if !self.made_in(n0, yb) {
            self.cur = save;
            return Ok(());
        }
        let t = self.new_var("", Kind::Local, None, false)?;
        self.stmt(Op::Assign(t), my)?;
        let other = self.block();
        self.cur = other;
        self.stmt(Op::Assign(t), self.mark())?;
        self.cur = save;
        self.stmt(Op::Decl(t), self.mark())?;
        let (then_, else_) = if and { (yb, other) } else { (other, yb) };
        self.stmt(Op::If { then_, else_, konst }, mx)?;
        self.push(t)
    }

    /// `c ? t : f`: the side a constant condition takes when neither side
    /// makes an instruction, else a `conditional_tmp` filled in an `if`.
    fn select(&mut self, c: ExprId, t: ExprId, f: ExprId) -> S<()> {
        let mc = self.mark();
        let konst = self.condition(c)?;
        let save = self.cur;
        let n0 = self.sts.len();
        let (tb, fb) = (self.block(), self.block());
        self.cur = tb;
        let mt = self.mark();
        self.expr(t)?;
        self.cur = fb;
        let mf = self.mark();
        self.expr(f)?;
        self.cur = save;
        let made = self.made_in(n0, tb) || self.made_in(n0, fb);
        let fr = self.take(mf)?;
        let tr = self.take(mt)?;
        match (made, konst) {
            (false, Konst::Is(b)) => {
                self.cut(mc);
                for &v in if b { tr } else { fr } {
                    self.push(v)?;
                }
                return Ok(());
            }
            (false, Konst::Unsure) => {
                return refuse("a ?: whose constant condition's value the scan does not work out")
            }
            _ => {}
        }
        let tmp = self.new_var("", Kind::Local, None, false)?;
        for (b, r) in [(tb, tr), (fb, fr)] {
            self.cur = b;
            let m = self.mark();
            for &v in r {
                self.push(v)?;
            }
            self.stmt(Op::Assign(tmp), m)?;
        }
        self.cur = save;
        self.stmt(Op::Decl(tmp), self.mark())?;
        self.stmt(Op::If { then_: tb, else_: fb, konst }, mc)?;
        self.push(tmp)
    }

    fn call(&mut self, e: ExprId, name: &'a str, ids: &'a [ExprId]) -> S<()> {
        let is_struct = self.ast.decls.iter().any(|d| matches!(*d, Decl::Struct { name: n, .. } if n == name));
        if is_struct {
            return self.filled(ids, false);
        }
        if let Some(t) = sema::constructor_type(name, self.ast.es3) {
            return self.constructor(t, ids);
        }
        let defined =
            |d: &DeclId| matches!(*self.ast.decl(*d), Decl::Function { name: n, body: Some(_), .. } if n == name);
        if self.ast.top.iter().any(defined) {
            let mut tys = [sema::Type::UNKNOWN; 16];
            if ids.len() > tys.len() {
                return refuse("a call of a user function with more than 16 arguments");
            }
            for (t, &x) in tys.iter_mut().zip(ids) {
                *t = self.types.of(x);
            }
            let Some(f) = sema::resolve_overload(self.ast, name, &tys[..ids.len()], true) else {
                return refuse("a call of an overloaded user function the scan does not resolve");
            };
            return self.user_call(f, ids);
        }
        self.builtin(e, name, ids)
    }

    /// A constructor that is not a constant (`ast_function_expression::hir`,
    /// ast_function.cpp:2380-2475).
    fn constructor(&mut self, t: BaseType<'a>, ids: &'a [ExprId]) -> S<()> {
        let mat = matches!(t, BaseType::Mat(..));
        if !mat && t.components() == 1 {
            /* `dereference_component` of the first argument */
            return match ids.first() {
                Some(&x) => self.ctor_arg(x, false),
                None => Ok(()),
            };
        }
        let one_scalar = !mat
            && ids.len() == 1
            && match self.types.of(ids[0]) {
                ty if ty.is_unknown() => return refuse("a constructor argument of a type the checker did not record"),
                ty => !ty.is_array() && ty.base.components() == 1 && !matches!(ty.base, BaseType::Struct(_)),
            };
        if one_scalar {
            /* `vec_ctor` is declared, and the value is a swizzle of the
             * argument (:1526-1531) */
            self.ctor_arg(ids[0], false)?;
            self.temp()?;
            return Ok(());
        }
        self.filled(ids, mat)
    }

    /// A constructor's temporary (`vec_ctor`, `mat_ctor`, a struct's or an
    /// array's), filled by an assignment of each argument that is not a
    /// constant; its read is the value.
    fn filled(&mut self, ids: &'a [ExprId], mat: bool) -> S<()> {
        let mut segs = [(0usize, 0usize); 16];
        if ids.len() > segs.len() {
            return refuse("a constructor of more than 16 arguments");
        }
        let m = self.mark();
        for (s, &x) in segs.iter_mut().zip(ids) {
            let lo = self.mark();
            self.ctor_arg(x, mat)?;
            *s = (lo, self.mark());
        }
        let t = self.temp()?;
        for &(lo, hi) in &segs[..ids.len()] {
            if hi > lo {
                self.emit(Op::Assign(t), lo, hi)?;
            }
        }
        self.cut(m);
        self.push(t)
    }

    /// A constructor's argument; a matrix in a constructor of something
    /// else goes through a `matrix_tmp` (ast_function.cpp:2334-2350).
    fn ctor_arg(&mut self, x: ExprId, mat: bool) -> S<()> {
        if !mat && matches!(self.types.of(x).base, BaseType::Mat(..)) && !self.precs.folds(x) {
            let m = self.mark();
            self.expr(x)?;
            let t = self.temp()?;
            self.stmt(Op::Assign(t), m)?;
            return self.push(t);
        }
        self.expr(x)
    }

    /// A user function's call (`generate_call`): the arguments, an `out`
    /// one that is not a whole variable through an `inout_tmp`, the return
    /// variable, the call, the copies back.
    fn user_call(&mut self, f: DeclId, ids: &'a [ExprId]) -> S<()> {
        let Decl::Function { params, ret, .. } = *self.ast.decl(f) else {
            return refuse("a call the checker resolved to no function");
        };
        let ps = &self.ast.params[params.indices()];
        let mut back = [(0u32, &[][..], 0u32); 16];
        let mut nb = 0;
        let m0 = self.mark();
        for (p, &x) in ps.iter().zip(ids) {
            if p.direction == ParamDirection::In {
                self.expr(x)?;
                continue;
            }
            let whole = matches!(*self.ast.expr(x), Expr::Ident(_));
            let m = self.mark();
            let v = self.lvalue(x)?;
            if whole && !self.vars[v as usize].medium {
                self.push(v)?;
                continue;
            }
            /* `fix_parameter`'s `inout_tmp` for a part of a variable, or
             * `lower_precision`'s `lowerp` for a 16-bit one: read before
             * the call for `inout`, assigned back after it */
            let idx = self.take(m)?;
            let t = self.temp()?;
            if p.direction == ParamDirection::InOut {
                let mi = self.mark();
                for &r in idx {
                    self.push(r)?;
                }
                self.push(v)?;
                self.stmt(Op::Assign(t), mi)?;
            }
            self.push(t)?;
            back[nb] = (v, idx, t);
            nb += 1;
        }
        let retval = if matches!(ret.base, BaseType::Void) { None } else { Some(self.temp()?) };
        if let Some(t) = retval {
            self.push(t)?;
        }
        self.stmt(Op::Call(f), m0)?;
        for &(v, idx, t) in &back[..nb] {
            let m = self.mark();
            for &r in idx {
                self.push(r)?;
            }
            self.push(t)?;
            self.stmt(Op::Assign(v), m)?;
        }
        if let Some(t) = retval {
            self.push(t)?;
        }
        Ok(())
    }

    /// A built-in's call that is not a constant: its inlined body assigns
    /// `<name>_retval` from the arguments.
    fn builtin(&mut self, e: ExprId, name: &'a str, ids: &'a [ExprId]) -> S<()> {
        if matches!(name, "modf" | "frexp" | "uaddCarry" | "usubBorrow" | "umulExtended" | "imulExtended") {
            return refuse("a call of a built-in with an out parameter");
        }
        let m = self.mark();
        let t = self.temp()?;
        for &x in ids {
            self.expr(x)?;
            if MINMAX.contains(&name) {
                self.flow(t, self.whole(x))?;
            }
        }
        self.stmt(Op::Assign(t), m)?;
        /* a lowered call reads its constants through a conversion: no
         * constants to `do_minmax_prune` */
        if self.precs.mesa_instr(e) != Prec::Medium {
            self.bounds(name, ids, t)?;
        }
        self.push(t)
    }

    /// The variable `e`'s value is, whole, `e` made just now: a variable's
    /// read, or the result of a min, max or clamp. None for any other
    /// expression, which ends a tree of mins and maxes.
    fn whole(&self, e: ExprId) -> Option<u32> {
        match *self.ast.expr(e) {
            _ if self.precs.folds(e) => None,
            Expr::Ident(_) => self.pending.as_slice().last().copied(),
            Expr::Call { name, .. } if MINMAX.contains(&name) => self.pending.as_slice().last().copied(),
            _ => None,
        }
    }

    fn flow(&mut self, to: u32, from: Option<u32>) -> S<()> {
        if let Some(from) = from {
            self.flows.push(self.a, (to, from))?;
        }
        Ok(())
    }

    /// Records the constant bounds of the min, max or clamp call whose
    /// statement was just made (`clamp`'s body is `min(max(x, lo), hi)`):
    /// a max's constant is a lower one, a min's an upper one
    /// ([`Scan::crossing`]).
    fn bounds(&mut self, name: &str, ids: &[ExprId], ret: u32) -> S<()> {
        let (lower, upper): (&[usize], &[usize]) = match (name, ids.len()) {
            ("max", 2) => (&[0, 1], &[]),
            ("min", 2) => (&[], &[0, 1]),
            ("clamp", 3) => (&[1], &[2]),
            _ => return Ok(()),
        };
        let args = self.sts[self.sts.len() - 1].reads;
        let mut pair = [None, None];
        for (&k, low) in lower.iter().map(|k| (k, true)).chain(upper.iter().map(|k| (k, false))) {
            let x = ids[k];
            if !self.precs.folds(x) {
                continue;
            }
            let bound = self.eval(x)?;
            pair[usize::from(!low)] = Some(bound);
            self.bounded.push(self.a, Bounded { max: low, bound, ret, args })?;
        }
        /* a clamp's own bounds */
        if let [Some(lo), Some(hi)] = pair {
            if !below(lo, hi) && self.reaches(args, |v| self.vars[v as usize].kind == Kind::Varying)? {
                return refuse(CROSSING);
            }
        }
        Ok(())
    }

    /// Whether a variable `pred` holds is among `reads` or what the
    /// assignments of a variable among them read, and so on.
    fn reaches(&self, reads: (u32, u32), pred: impl Fn(u32) -> bool) -> S<bool> {
        let seen = self.a.alloc_filled(self.vars.len(), false)?;
        let mut work = AVec::new();
        for &v in &self.reads.as_slice()[reads.0 as usize..(reads.0 + reads.1) as usize] {
            work.push(self.a, v)?;
        }
        while let Some(v) = work.pop() {
            if core::mem::replace(&mut seen[v as usize], true) {
                continue;
            }
            if pred(v) {
                return Ok(true);
            }
            for s in self.sts.as_slice() {
                if let Op::Assign(t) = s.op {
                    if t == v {
                        for &r in &self.reads.as_slice()[s.reads.0 as usize..(s.reads.0 + s.reads.1) as usize] {
                            work.push(self.a, r)?;
                        }
                    }
                }
            }
        }
        Ok(false)
    }

    /// `do_minmax_prune` (opt_minmax.cpp:356-487) drops an operand of a min
    /// whose lower limit is at or above the other operand's (or an
    /// enclosing min's) upper one, and of a max the other way round; a
    /// lower limit comes from a max's constant and an upper one from a
    /// min's. It sees the trees `do_tree_grafting` made, which join a min
    /// and a max of different statements (`float t = max(v.x, 2.0); ...
    /// min(t, 1.0)` drops `v`, drawn on the drm-shim). Refused: a max and a
    /// min, one in the other's tree, with no component of the lower
    /// constant below the upper one's, and the inner one reading a varying.
    /// Another operation between the two (`min(max(v.x, 2.0) * k, 1.0)`)
    /// ends the tree ([`Scan::whole`]). So do `float(max(v.x, 2.0))`, a unary
    /// `+` and a comma here, though GLSL has no operation for them and
    /// from_ir/minmax.rs reads through them: `v` keeps its place in the link
    /// though nothing reads it, and the values are right. The same
    /// goes for a varying dropped beside the two (`max(max(v, 3.0), min(w,
    /// 2.0))` drops `w`).
    fn crossing(&self) -> S<()> {
        let all = self.bounded.as_slice();
        for m in all.iter().filter(|b| b.max) {
            for n in all.iter().filter(|b| !b.max && b.ret != m.ret) {
                if below(m.bound, n.bound) {
                    continue;
                }
                let varying = |v: u32| self.vars[v as usize].kind == Kind::Varying;
                /* the max inside the min, or the min inside the max */
                let inner = if self.inside(m.ret, n.ret)? {
                    m
                } else if self.inside(n.ret, m.ret)? {
                    n
                } else {
                    continue;
                };
                if self.reaches(inner.args, varying)? {
                    return refuse(CROSSING);
                }
            }
        }
        Ok(())
    }

    /// `x`'s value is in `y`'s, by [`Scan::flows`].
    fn inside(&self, x: u32, y: u32) -> S<bool> {
        let holds = self.a.alloc_filled(self.vars.len(), false)?;
        holds[x as usize] = true;
        loop {
            let mut more = false;
            for &(to, from) in self.flows.as_slice() {
                if holds[from as usize] && !holds[to as usize] {
                    holds[to as usize] = true;
                    more = true;
                }
            }
            if !more {
                return Ok(holds[y as usize]);
            }
        }
    }

    /* ---- the passes ---------------------------------------------------- */

    /// The statements of each block, in order.
    fn index(&mut self) -> S<()> {
        let nb = self.blocks as usize;
        let start = self.a.alloc_filled(nb + 1, 0u32)?;
        for s in self.sts.as_slice() {
            start[s.block as usize + 1] += 1;
        }
        for b in 0..nb {
            start[b + 1] += start[b];
        }
        let items = self.a.alloc_filled(self.sts.len(), 0u32)?;
        let fill = self.a.alloc_copy(&start[..nb])?;
        for (i, s) in self.sts.as_slice().iter().enumerate() {
            let at = &mut fill[s.block as usize];
            items[*at as usize] = i as u32;
            *at += 1;
        }
        self.start = start;
        self.items = items;
        Ok(())
    }

    fn of(&self, b: u32) -> &'a [u32] {
        let (start, items) = (self.start, self.items);
        &items[start[b as usize] as usize..start[b as usize + 1] as usize]
    }

    /// The instructions block `b` holds: a replaced `if` holds its branch's.
    fn count(&self, b: u32) -> usize {
        let mut n = 0;
        for &i in self.of(b) {
            let s = self.sts[i as usize];
            if !s.live {
                continue;
            }
            n += match (s.op, s.taken) {
                (Op::If { then_, .. }, Some(true)) => self.count(then_),
                (Op::If { else_, .. }, Some(false)) => self.count(else_),
                _ => 1,
            };
        }
        n
    }

    fn kill_block(&mut self, b: u32) {
        for &i in self.of(b) {
            self.kill(i);
        }
    }

    fn kill(&mut self, i: u32) {
        self.sts[i as usize].live = false;
        match self.sts[i as usize].op {
            Op::If { then_, else_, .. } => {
                self.kill_block(then_);
                self.kill_block(else_);
            }
            Op::Loop { body, cont } => {
                self.kill_block(body);
                self.kill_block(cont);
            }
            _ => {}
        }
    }

    /// `do_if_simplification`, inner `if`s first.
    fn simplify(&mut self, b: u32) {
        for &i in self.of(b) {
            match self.sts[i as usize].op {
                Op::If { then_, else_, konst } => {
                    self.simplify(then_);
                    self.simplify(else_);
                    if self.count(then_) == 0 && self.count(else_) == 0 {
                        self.kill(i);
                    } else if let Konst::Is(k) = konst {
                        self.sts[i as usize].taken = Some(k);
                        self.kill_block(if k { else_ } else { then_ });
                    }
                }
                Op::Loop { body, cont } => {
                    self.simplify(body);
                    self.simplify(cont);
                }
                _ => {}
            }
        }
    }

    /// The reads of statement `i`.
    fn reads_of(&self, i: u32) -> &[u32] {
        let (first, n) = self.sts[i as usize].reads;
        &self.reads.as_slice()[first as usize..(first + n) as usize]
    }

    /// `do_dead_code_unlinked`: the references are counted over every
    /// statement left (each function's variables are its own), then a
    /// variable declared in a body and never read loses its assignments.
    fn dead_code(&mut self) -> S<()> {
        let n = self.vars.len();
        let read = self.a.alloc_filled(n, false)?;
        let declared = self.a.alloc_filled(n, false)?;
        for i in 0..self.sts.len() as u32 {
            let s = self.sts[i as usize];
            if !s.live {
                continue;
            }
            match s.op {
                Op::Decl(v) => declared[v as usize] = true,
                /* a replaced `if`'s condition is gone (a constant) */
                Op::If { .. } if s.taken.is_some() => {}
                _ => {
                    for &v in self.reads_of(i) {
                        read[v as usize] = true;
                    }
                }
            }
        }
        for i in 0..self.sts.len() {
            let s = self.sts[i];
            if let (true, Op::Assign(v)) = (s.live, s.op) {
                let v = v as usize;
                if declared[v] && !read[v] && self.vars[v].kind == Kind::Local {
                    self.sts[i].live = false;
                }
            }
        }
        Ok(())
    }

    /// `do_lower_jumps`' removal of unreachable statements: what follows a
    /// jump, or an `if` both of whose branches end in one. The strength
    /// block `b` ends with.
    fn jumps(&mut self, b: u32) -> u8 {
        let mut strength = 0;
        for &i in self.of(b) {
            let s = self.sts[i as usize];
            if !s.live {
                continue;
            }
            if strength > 0 {
                self.kill(i);
                continue;
            }
            strength = match (s.op, s.taken) {
                (Op::Jump(k), _) => k,
                (Op::If { then_, .. }, Some(true)) => self.jumps(then_),
                (Op::If { else_, .. }, Some(false)) => self.jumps(else_),
                (Op::If { then_, else_, .. }, None) => self.jumps(then_).min(self.jumps(else_)),
                (Op::Loop { body, cont }, _) => {
                    self.jumps(body);
                    self.jumps(cont);
                    0
                }
                _ => 0,
            };
        }
        strength
    }

    /// The live statements of block `b` and below, onto `out`.
    fn live(&self, b: u32, out: &mut AVec<'a, u32>) -> S<()> {
        for &i in self.of(b) {
            let s = self.sts[i as usize];
            if !s.live {
                continue;
            }
            out.push(self.a, i)?;
            match (s.op, s.taken) {
                (Op::If { then_, .. }, Some(true)) => self.live(then_, out)?,
                (Op::If { else_, .. }, Some(false)) => self.live(else_, out)?,
                (Op::If { then_, else_, .. }, None) => {
                    self.live(then_, out)?;
                    self.live(else_, out)?;
                }
                (Op::Loop { body, cont }, _) => {
                    self.live(body, out)?;
                    self.live(cont, out)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Each variable a statement the link keeps still names: the
    /// statements of `main` and of every function a kept call calls.
    fn used(&self) -> S<&'a [bool]> {
        let used = self.a.alloc_filled(self.vars.len(), false)?;
        let nf = self.funcs.len();
        let kept = self.a.alloc_filled(nf, false)?;
        let is_main = |d: DeclId| matches!(*self.ast.decl(d), Decl::Function { name: "main", .. });
        let mut more = false;
        for (k, f) in kept.iter_mut().zip(self.funcs.as_slice()) {
            *k = is_main(f.0);
            more |= *k;
        }
        let done = self.a.alloc_filled(nf, false)?;
        while more {
            more = false;
            for f in 0..nf {
                if !kept[f] || done[f] {
                    continue;
                }
                done[f] = true;
                let mut list = AVec::new();
                self.live(self.funcs[f].1, &mut list)?;
                for &i in list.as_slice() {
                    let s = self.sts[i as usize];
                    match s.op {
                        Op::Call(d) => {
                            if let Some(g) = self.funcs.as_slice().iter().position(|g| g.0 == d) {
                                more |= !kept[g];
                                kept[g] = true;
                            }
                        }
                        Op::Assign(v) => used[v as usize] = true,
                        _ => {}
                    }
                    if !matches!(s.op, Op::If { .. }) || s.taken.is_none() {
                        for &v in self.reads_of(i) {
                            used[v as usize] = true;
                        }
                    }
                }
            }
        }
        Ok(used)
    }

    /* ---- constant conditions ------------------------------------------- */

    /// A constant condition's value; None when [`Scan::eval`] does not
    /// work it out.
    fn eval_bool(&self, e: ExprId) -> S<Option<bool>> {
        match self.eval(e)? {
            Val { n: 1, l: [L::B(b), ..] } => Ok(Some(b)),
            Val { n: 1, l: [L::X, ..] } => Ok(None),
            _ => refuse("a constant condition that is no bool"),
        }
    }

    /// The value of the constant expression `e` as `constant_expression_value`
    /// folds it (ir_constant_expression.cpp, each operation in its own type),
    /// for the scalars and vectors of floats, ints, uints and bools: literals,
    /// `const` variables, the operators, `?:`, swizzles, a vector's element,
    /// the scalar and vector constructors, the float built-ins
    /// `fold::fold_float` folds exactly, and those Mesa folds with the C
    /// library where [`libm`] has them. A component this does not work out
    /// (another built-in, a non-finite value, an int division by zero) is
    /// [`L::X`]: a value only, unknown here; a matrix, a struct or an array
    /// is refused.
    fn eval(&self, e: ExprId) -> S<Val> {
        let n = self.evals.get();
        if n == MAX_EVAL {
            return refuse("a constant condition nested too deeply");
        }
        self.evals.set(n + 1);
        let v = self.eval_chain(e);
        self.evals.set(n);
        v
    }

    fn eval_chain(&self, e: ExprId) -> S<Val> {
        const NO: &str = "a constant condition of a form the scan does not evaluate (a matrix, a struct, an array)";
        let mut spine = self.ast.spine(e, |_| true);
        let mut left = None;
        while let Some(x) = spine.next(self.ast) {
            let Expr::Binary(op, a, b) = *self.ast.expr(x) else { return refuse(NO) };
            let a = match left {
                Some(v) => v,
                None => self.eval(a)?,
            };
            left = Some(binary(op, a, self.eval(b)?)?);
        }
        if let Some(v) = left {
            return Ok(v);
        }
        Ok(match *self.ast.expr(e) {
            Expr::IntLit(v) => Val::one(L::I(v as i32)),
            Expr::UintLit(v) => Val::one(L::U(v)),
            Expr::FloatLit(x) => Val::one(L::F(x)),
            Expr::BoolLit(b) => Val::one(L::B(b)),
            Expr::Ident(n) => {
                if let Some(k) = super::reflect::builtin_constant(n, self.ast.es3) {
                    return Ok(Val::one(L::I(k as i32)));
                }
                match self.vars[self.lookup(n) as usize].konst {
                    Some(init) => self.eval(init)?,
                    None => return refuse(NO),
                }
            }
            Expr::Unary(op, x) => {
                let mut v = self.eval(x)?;
                for l in &mut v.l[..usize::from(v.n)] {
                    *l = match (op, *l) {
                        (UnOp::Plus, l) => l,
                        (UnOp::Minus, L::F(x)) => L::F(-x),
                        (UnOp::Minus, L::I(x)) => L::I(x.wrapping_neg()),
                        (UnOp::Minus, L::U(x)) => L::U(x.wrapping_neg()),
                        (UnOp::Not, L::B(b)) => L::B(!b),
                        (UnOp::BitNot, L::I(x)) => L::I(!x),
                        (UnOp::BitNot, L::U(x)) => L::U(!x),
                        (UnOp::Minus | UnOp::Not | UnOp::BitNot, L::X) => L::X,
                        _ => return refuse(NO),
                    };
                }
                v
            }
            Expr::Select(c, t, f) => match self.eval_bool(c)? {
                Some(b) => self.eval(if b { t } else { f })?,
                None => {
                    let v = self.eval(t)?;
                    Val { n: v.n, l: [L::X; 4] }
                }
            },
            Expr::Field(b, sw) => {
                let ty = self.types.of(b);
                if ty.is_unknown() || ty.is_array() || !vector(ty.base) || sw.len() > 4 {
                    return refuse(NO);
                }
                let v = self.eval(b)?;
                let mut out = Val { n: sw.len() as u8, l: [L::X; 4] };
                for (o, c) in out.l.iter_mut().zip(sw.bytes()) {
                    let k = match c {
                        b'x' | b'r' | b's' => 0,
                        b'y' | b'g' | b't' => 1,
                        b'z' | b'b' | b'p' => 2,
                        b'w' | b'a' | b'q' => 3,
                        _ => return refuse(NO),
                    };
                    if k >= v.n {
                        return refuse(NO);
                    }
                    *o = v.l[usize::from(k)];
                }
                out
            }
            Expr::Index(b, i) => {
                let ty = self.types.of(b);
                if ty.is_unknown() || ty.is_array() || !vector(ty.base) {
                    return refuse(NO);
                }
                let v = self.eval(b)?;
                match self.eval(i)? {
                    Val { n: 1, l: [L::I(k), ..] } if (0..i32::from(v.n)).contains(&k) => Val::one(v.l[k as usize]),
                    _ => Val::one(L::X),
                }
            }
            Expr::Call { name, args } => {
                let ids = &self.ast.expr_ids[args.indices()];
                let is_struct = self.ast.decls.iter().any(|d| matches!(*d, Decl::Struct { name: n, .. } if n == name));
                let Some(t) = sema::constructor_type(name, self.ast.es3).filter(|_| !is_struct) else {
                    return self.eval_builtin(name, ids, e);
                };
                let to = match t {
                    BaseType::Float | BaseType::Vec(_) => Base::F,
                    BaseType::Int | BaseType::IVec(_) => Base::I,
                    BaseType::Uint | BaseType::UVec(_) => Base::U,
                    BaseType::Bool | BaseType::BVec(_) => Base::B,
                    _ => return refuse(NO),
                };
                let n = t.components();
                let mut lanes = [L::X; 4];
                let mut k = 0usize;
                for &x in ids {
                    let v = self.eval(x)?;
                    for &l in &v.l[..usize::from(v.n)] {
                        if k < usize::from(n) {
                            lanes[k] = l;
                            k += 1;
                        }
                    }
                }
                if ids.len() == 1 && k == 1 {
                    /* one scalar fills every component */
                    lanes = [lanes[0]; 4];
                    k = usize::from(n);
                }
                if k < usize::from(n) {
                    return refuse(NO);
                }
                let mut out = Val { n, l: [L::X; 4] };
                for (o, &l) in out.l.iter_mut().zip(&lanes[..usize::from(n)]) {
                    *o = convert(l, to);
                }
                out
            }
            _ => return refuse(NO),
        })
    }

    /// A built-in of constant arguments: the float built-ins whose GLSL IR
    /// body is one operation `fold_float` folds as Mesa does (`abs`,
    /// `sign`, `floor`, `ceil`, `fract`, `sqrt`, `inversesqrt`, `exp2`,
    /// `log2`, `sin`, `cos` where exact, `min`, `max`, and `clamp` as
    /// `min(max(x, lo), hi)`), and the ones Mesa folds with the C library
    /// ([`libm`]), a scalar argument applied to every component. Any other
    /// built-in's value is unknown ([`L::X`]).
    fn eval_builtin(&self, name: &str, ids: &[ExprId], e: ExprId) -> S<Val> {
        let ty = self.types.of(e);
        if ty.is_unknown() || ty.is_array() || !vector(ty.base) {
            return refuse("a constant condition of a form the scan does not evaluate (a matrix, a struct, an array)");
        }
        let unknown = Val { n: ty.base.components(), l: [L::X; 4] };
        if let Some(c) = libm(name, ids.len()) {
            let (x, y) = match *ids {
                [x] => {
                    let v = self.eval(x)?;
                    (v, v)
                }
                [x, y] => (self.eval(x)?, self.eval(y)?),
                _ => return Ok(unknown),
            };
            let n = x.n.max(y.n);
            let mut out = Val { n, l: [L::X; 4] };
            for (k, o) in out.l[..usize::from(n)].iter_mut().enumerate() {
                if let (L::F(a), L::F(b)) = (x.lane(k), y.lane(k)) {
                    /* a non-finite or denormal value stays unknown, as
                     * fold_float leaves it */
                    let r = c(a, b);
                    if r == 0.0 || r.is_normal() {
                        *o = L::F(r);
                    }
                }
            }
            return Ok(out);
        }
        let one = match name {
            "abs" => Some(AluOp::Fabs),
            "sign" => Some(AluOp::Fsign),
            "floor" => Some(AluOp::Ffloor),
            "ceil" => Some(AluOp::Fceil),
            "fract" => Some(AluOp::Ffract),
            "sqrt" => Some(AluOp::Fsqrt),
            "inversesqrt" => Some(AluOp::Frsq),
            "exp2" => Some(AluOp::Fexp2),
            "log2" => Some(AluOp::Flog2),
            "sin" => Some(AluOp::Fsin),
            "cos" => Some(AluOp::Fcos),
            _ => None,
        };
        let f = |op: AluOp, x: Val, y: Val| -> Val {
            let n = x.n.max(y.n);
            let mut out = Val { n, l: [L::X; 4] };
            for (k, o) in out.l[..usize::from(n)].iter_mut().enumerate() {
                let (a, b) = (x.lane(k), y.lane(k));
                *o = match (a, b) {
                    (L::F(a), L::F(b)) => {
                        fold_float(op, a.to_bits(), b.to_bits(), 0).map_or(L::X, |r| L::F(f32::from_bits(r)))
                    }
                    /* the same of ints and uints (ES 3.00) */
                    (L::I(a), L::I(b)) => match op {
                        AluOp::Fabs => L::I(a.wrapping_abs()),
                        AluOp::Fsign => L::I(a.signum()),
                        AluOp::Fmin => L::I(a.min(b)),
                        AluOp::Fmax => L::I(a.max(b)),
                        _ => L::X,
                    },
                    (L::U(a), L::U(b)) => match op {
                        AluOp::Fmin => L::U(a.min(b)),
                        AluOp::Fmax => L::U(a.max(b)),
                        _ => L::X,
                    },
                    _ => L::X,
                };
            }
            out
        };
        Ok(match (name, one, ids) {
            (_, Some(op), &[x]) => {
                let v = self.eval(x)?;
                f(op, v, v)
            }
            ("min", _, &[x, y]) => f(AluOp::Fmin, self.eval(x)?, self.eval(y)?),
            ("max", _, &[x, y]) => f(AluOp::Fmax, self.eval(x)?, self.eval(y)?),
            ("clamp", _, &[x, lo, hi]) => f(AluOp::Fmin, f(AluOp::Fmax, self.eval(x)?, self.eval(lo)?), self.eval(hi)?),
            _ => unknown,
        })
    }
}

/// A C library function of one or two floats (a one-argument one ignores
/// the second).
type Libm = fn(f32, f32) -> f32;

/// A built-in of `arity` arguments whose GLSL IR body is one operation that
/// Mesa folds on constants with the host's C library
/// (`ir_expression_operation.py`: expf, logf :455-456, exp2f, log2f
/// :457-458, sinf, cosf :568-569, atanf, acosf, asinf :570-572, powf :725,
/// atan2f :752; `tan` is `sin(x) / cos(x)`), as glibc 2.44's function. The
/// Mali back end carries the exact port (`mali::snir::fold_libm`, built
/// where `mali::snir` is, the only reader of this scan: `host-test` and a
/// product with `mali-shader-nir`, alike; reached through the code
/// generator's table); elsewhere, none:
/// [`Scan::eval_builtin`] falls back to `fold_float`'s exact cases.
/// Elsewhere includes this crate's own unit tests, which hold no code
/// generator (`mali_codegen::codegen`): the scan's values with the port are
/// pinned where the port is, by the code generator's tests.
#[cfg(all(feature = "gpu-mali", any(feature = "host-test", mali_snir), not(test)))]
fn libm(name: &str, arity: usize) -> Option<Libm> {
    fn c() -> &'static super::mali_codegen::FoldLibm {
        &super::mali_codegen::codegen().libm
    }
    Some(match (name, arity) {
        ("exp", 1) => |x, _| (c().expf)(x),
        ("log", 1) => |x, _| (c().logf)(x),
        ("exp2", 1) => |x, _| (c().exp2f)(x),
        ("log2", 1) => |x, _| (c().log2f)(x),
        ("sin", 1) => |x, _| (c().sinf)(x),
        ("cos", 1) => |x, _| (c().cosf)(x),
        ("pow", 2) => |x, y| (c().powf)(x, y),
        /* tan's body is sin(x) / cos(x) (builtin_functions.cpp:6512-6519) */
        ("tan", 1) => |x, _| (c().sinf)(x) / (c().cosf)(x),
        ("asin", 1) => |x, _| (c().asinf)(x),
        ("acos", 1) => |x, _| (c().acosf)(x),
        ("atan", 1) => |x, _| (c().atanf)(x),
        /* atan(y, x) is atan2f(y, x) (builtin_functions.cpp:6866-6871,
         * binop's operands in order, :6454-6471) */
        ("atan", 2) => |y, x| (c().atan2f)(y, x),
        _ => return None,
    })
}

#[cfg(not(all(feature = "gpu-mali", any(feature = "host-test", mali_snir), not(test))))]
fn libm(_: &str, _: usize) -> Option<Libm> {
    None
}

/// A scalar or vector type: what [`Scan::eval`] holds.
fn vector(b: BaseType<'_>) -> bool {
    matches!(
        b,
        BaseType::Float
            | BaseType::Int
            | BaseType::Uint
            | BaseType::Bool
            | BaseType::Vec(_)
            | BaseType::IVec(_)
            | BaseType::UVec(_)
            | BaseType::BVec(_)
    )
}

/// A constant bound of a max (lower) or min (upper) call, its result
/// variable and its arguments' reads ([`Scan::crossing`]).
#[derive(Clone, Copy)]
struct Bounded {
    max: bool,
    bound: Val,
    ret: u32,
    args: (u32, u32),
}

/// The built-ins whose result is a tree of mins and maxes.
const MINMAX: &[&str] = &["min", "max", "clamp"];

const CROSSING: &str = "a max's constant at or above a min's it reaches (GLSL's do_minmax_prune may drop an operand)";

/// One component of a constant.
#[derive(Clone, Copy, PartialEq, Debug)]
enum L {
    F(f32),
    I(i32),
    U(u32),
    B(bool),
    /// A value the scan does not work out.
    X,
}

/// A component type to convert to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Base {
    F,
    I,
    U,
    B,
}

/// A scalar or vector constant.
#[derive(Clone, Copy, Debug)]
struct Val {
    n: u8,
    l: [L; 4],
}

impl Val {
    fn one(l: L) -> Val {
        Val { n: 1, l: [l; 4] }
    }

    /// Component `k`, a scalar's for every `k`.
    fn lane(&self, k: usize) -> L {
        if self.n == 1 {
            self.l[0]
        } else {
            self.l[k.min(usize::from(self.n) - 1)]
        }
    }
}

/// A constructor's conversion of one component (`convert_component`:
/// `f2i` truncates, `f2b` is `!= 0.0`, `b2f` 1.0 or 0.0); a float out of
/// the int's range is unknown.
fn convert(l: L, to: Base) -> L {
    match (l, to) {
        (L::F(x), Base::F) => L::F(x),
        (L::F(x), Base::I) if x.is_finite() && (-2147483648.0..2147483648.0).contains(&x) => L::I(x as i32),
        (L::F(x), Base::U) if x.is_finite() && (0.0..4294967296.0).contains(&x) => L::U(x as u32),
        (L::F(_), Base::I | Base::U) | (L::X, _) => L::X,
        (L::F(x), Base::B) => L::B(x != 0.0),
        (L::I(x), Base::F) => L::F(x as f32),
        (L::I(x), Base::I) => L::I(x),
        (L::I(x), Base::U) => L::U(x as u32),
        (L::I(x), Base::B) => L::B(x != 0),
        (L::U(x), Base::F) => L::F(x as f32),
        (L::U(x), Base::I) => L::I(x as i32),
        (L::U(x), Base::U) => L::U(x),
        (L::U(x), Base::B) => L::B(x != 0),
        (L::B(b), Base::F) => L::F(if b { 1.0 } else { 0.0 }),
        (L::B(b), Base::I) => L::I(i32::from(b)),
        (L::B(b), Base::U) => L::U(u32::from(b)),
        (L::B(b), Base::B) => L::B(b),
    }
}

/// A binary operator on constants, component by component, a scalar
/// operand applied to every component of a vector one. A result that
/// depends on an unknown component is unknown.
fn binary(op: BinOp, x: Val, y: Val) -> S<Val> {
    const NO: &str = "a constant condition with an operator the scan does not evaluate";
    let scalar = |v: L| Val::one(v);
    match op {
        BinOp::Eq | BinOp::Ne => {
            if x.n != y.n {
                return refuse(NO);
            }
            /* `all_equal`: every component; floats by the C compare
             * (-0.0 == 0.0, a NaN equal to nothing) */
            let mut eq = Some(true);
            for k in 0..usize::from(x.n) {
                let same = match (x.l[k], y.l[k]) {
                    (L::F(a), L::F(b)) => Some(a == b),
                    (L::I(a), L::I(b)) => Some(a == b),
                    (L::U(a), L::U(b)) => Some(a == b),
                    (L::B(a), L::B(b)) => Some(a == b),
                    (L::X, _) | (_, L::X) => None,
                    _ => return refuse(NO),
                };
                eq = match (eq, same) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                };
            }
            return Ok(scalar(eq.map_or(L::X, |eq| L::B(eq == (op == BinOp::Eq)))));
        }
        BinOp::AndAnd | BinOp::OrOr | BinOp::XorXor => {
            if x.n != 1 || y.n != 1 {
                return refuse(NO);
            }
            return Ok(scalar(match (op, x.l[0], y.l[0]) {
                (BinOp::AndAnd, L::B(false), _) | (BinOp::AndAnd, _, L::B(false)) => L::B(false),
                (BinOp::OrOr, L::B(true), _) | (BinOp::OrOr, _, L::B(true)) => L::B(true),
                (BinOp::AndAnd, L::B(a), L::B(b)) => L::B(a && b),
                (BinOp::OrOr, L::B(a), L::B(b)) => L::B(a || b),
                (_, L::B(a), L::B(b)) => L::B(a != b),
                (_, L::X | L::B(_), L::X | L::B(_)) => L::X,
                _ => return refuse(NO),
            }));
        }
        BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
            if x.n != 1 || y.n != 1 {
                return refuse(NO);
            }
            let ord = match (x.l[0], y.l[0]) {
                (L::F(a), L::F(b)) => a.partial_cmp(&b),
                (L::I(a), L::I(b)) => Some(a.cmp(&b)),
                (L::U(a), L::U(b)) => Some(a.cmp(&b)),
                (L::X, _) | (_, L::X) => return Ok(scalar(L::X)),
                _ => return refuse(NO),
            };
            use core::cmp::Ordering::{Greater, Less};
            let r = match (op, ord) {
                /* a NaN compares false */
                (_, None) => false,
                (BinOp::Lt, Some(o)) => o == Less,
                (BinOp::Gt, Some(o)) => o == Greater,
                (BinOp::Le, Some(o)) => o != Greater,
                (_, Some(o)) => o != Less,
            };
            return Ok(scalar(L::B(r)));
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {}
        BinOp::Mod | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {}
    }
    if x.n != y.n && x.n != 1 && y.n != 1 {
        return refuse(NO);
    }
    let n = x.n.max(y.n);
    let mut out = Val { n, l: [L::X; 4] };
    for (k, o) in out.l[..usize::from(n)].iter_mut().enumerate() {
        /* a shift's count is an int or a uint whatever its operand; one of
         * 32 or more is undefined in C, unknown here */
        if let BinOp::Shl | BinOp::Shr = op {
            let count = match y.lane(k) {
                L::I(c) => u32::try_from(c).unwrap_or(32),
                L::U(c) => c,
                L::X => 32,
                _ => return refuse(NO),
            };
            *o = match x.lane(k) {
                L::X => L::X,
                L::I(a) if op == BinOp::Shl => a.checked_shl(count).map_or(L::X, L::I),
                L::I(a) => a.checked_shr(count).map_or(L::X, L::I),
                L::U(a) if op == BinOp::Shl => a.checked_shl(count).map_or(L::X, L::U),
                L::U(a) => a.checked_shr(count).map_or(L::X, L::U),
                _ => return refuse(NO),
            };
            continue;
        }
        *o = match (x.lane(k), y.lane(k)) {
            (L::F(_), L::F(_)) if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) => {
                return refuse(NO)
            }
            (L::F(a), L::F(b)) => L::F(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                _ => a / b,
            }),
            (L::I(a), L::I(b)) => match op {
                BinOp::Add => L::I(a.wrapping_add(b)),
                BinOp::Sub => L::I(a.wrapping_sub(b)),
                BinOp::Mul => L::I(a.wrapping_mul(b)),
                BinOp::BitAnd => L::I(a & b),
                BinOp::BitOr => L::I(a | b),
                BinOp::BitXor => L::I(a ^ b),
                BinOp::Mod => a.checked_rem(b).map_or(L::X, L::I),
                _ => a.checked_div(b).map_or(L::X, L::I),
            },
            (L::U(a), L::U(b)) => match op {
                BinOp::Add => L::U(a.wrapping_add(b)),
                BinOp::Sub => L::U(a.wrapping_sub(b)),
                BinOp::Mul => L::U(a.wrapping_mul(b)),
                BinOp::BitAnd => L::U(a & b),
                BinOp::BitOr => L::U(a | b),
                BinOp::BitXor => L::U(a ^ b),
                BinOp::Mod => a.checked_rem(b).map_or(L::X, L::U),
                _ => a.checked_div(b).map_or(L::X, L::U),
            },
            (L::X, _) | (_, L::X) => L::X,
            _ => return refuse(NO),
        };
    }
    Ok(out)
}

/// A component of `lo` is below `hi`'s (a scalar against each): then
/// neither makes the other's operand redundant.
fn below(lo: Val, hi: Val) -> bool {
    (0..usize::from(lo.n.max(hi.n))).any(|k| match (lo.lane(k), hi.lane(k)) {
        (L::F(a), L::F(b)) => a < b,
        (L::I(a), L::I(b)) => a < b,
        (L::U(a), L::U(b)) => a < b,
        _ => false,
    })
}
