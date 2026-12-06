// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The built-in calls whose `<name>_retval` GLSL keeps (paths under
//! `src/compiler/glsl/` of Mesa 26.2.1).
//!
//! ast_to_hir makes a call's value a new temporary `<name>_retval`, which
//! the call writes (ast_function.cpp:667-693). `lower_builtins` inlines a
//! built-in's body (lower_builtins.cpp:53-65): its `return e` becomes the
//! assignment `<name>_retval = e` (ir_function_inlining's
//! `replace_return_with_assignment`, opt_function_inlining.cpp:66-90).
//! `do_tree_grafting` then moves that assignment's right-hand side into the
//! one read of `<name>_retval` where it can (opt_tree_grafting.cpp); where
//! it cannot, the variable stays, and glsl_to_nir stores it and loads it
//! (glsl_to_nir.cpp:1895-1947, `load_deref` of the read).
//!
//! The places this file builds:
//!
//! - A function's bare `return f(x)`: the grafting visitor has no case for
//!   `ir_return` (opt_tree_grafting.cpp:178-300), so `return f_retval`
//!   stays and glsl_to_nir's `ir_return` reads it (glsl_to_nir.cpp
//!   :870-891). user_calls.rs makes the variable in the expanded module
//!   ([`returned`], [`retval_name`]).
//! - A call inside an `if`'s condition (a `?:`'s too) that is not the
//!   condition itself: ast_to_hir evaluates the condition before the `if`
//!   (ast_to_hir.cpp:7031-7049, :1985-2010), so the call is a statement
//!   ahead of it, and the grafting visitor grafts into a condition only
//!   when the condition is the variable's read (opt_tree_grafting.cpp
//!   :262-273). The statement is `<name>_retval = <body>` (the left-hand
//!   side's `deref_var` first, glsl_to_nir.cpp:1918-1919); the condition
//!   reads the variable where it reads the call's value ([`cond_calls`],
//!   [`Tx::cond_call`], [`Tx::retval_read`]). A call inside that call's
//!   arguments is grafted into its statement as anywhere else.
//!
//! The condition's other values GLSL evaluates after the statements: they
//! are made at the `if` ([`defer_around_calls`]).
//!
//! The inlining copies an argument's expression to each read of its
//! parameter (opt_function_inlining.cpp:229-247) before the grafting, so a
//! local read once in an argument whose parameter the body reads once is
//! read once in all and grafted into the body there (glsl_ir.rs `grafts`,
//! [`Tx::arg_graft`]); a body that reads the parameter more than once reads
//! the variable at each copy.

use super::cf::{Cond, L};
use super::*;

/// [`cond_calls`]' mark of a built-in call GLSL keeps in a statement of
/// its own ahead of an `if` (cf.rs' marks are `IN_COND` and `COND`).
pub(super) const CALL: u8 = 3;

/// The built-in call whose result the value `v` is, when a function
/// returns it bare: its name. `None` for any other value.
pub(super) fn returned(m: &Module<'_>, v: ValueId) -> Option<&'static str> {
    match m.origin_of(v) {
        Some(Origin::Builtin { id, .. }) => builtin_call::builtin_name(id),
        _ => None,
    }
}

/// The refusal of a returned built-in call whose `<name>_retval` this
/// path does not build: a 16-bit one.
///
/// lower_precision makes a built-in's `_retval` mediump when its arguments
/// are (find_lowerable_rvalues_visitor::visit_leave(ir_call),
/// lower_precision.cpp:543-581), inlines the lowered body
/// (find_precision_visitor::visit_enter(ir_call), :860-893) and makes the
/// variable 16-bit; the return then converts it to the function's 32-bit
/// type. Not built.
pub(super) fn check_returned(m: &Module<'_>, v: ValueId, scalar: ScalarType) -> Result<(), PassError> {
    if scalar == ScalarType::F32 && m.prec_of(v) == Prec::Medium {
        return Err(shape("a mediump float built-in's call a function returns bare (its 16-bit _retval; not built)"));
    }
    Ok(())
}

/// `<name>_retval`: ast_to_hir's name of the call's temporary
/// (ast_function.cpp:670-672).
pub(super) fn retval_name<'a>(arena: &Arena<'a>, name: &str) -> Result<&'a str, PassError> {
    let mut buf = [0u8; 40];
    let suffix = b"_retval";
    let n = name.len();
    if n + suffix.len() > buf.len() {
        return Err(shape("a built-in's name longer than 32 bytes"));
    }
    buf[..n].copy_from_slice(name.as_bytes());
    buf[n..n + suffix.len()].copy_from_slice(suffix);
    let s = core::str::from_utf8(&buf[..n + suffix.len()]).map_err(|_| shape("a built-in's name not UTF-8"))?;
    arena.alloc_str(s).map_err(|_| PassError::Mali(MaliError::OutOfScratch))
}

/// cf.rs' condition marks (`cond_marks`) with the built-in calls GLSL
/// keeps in a statement ahead of their `if`: each call inside a
/// condition's expression that is not inside another call's arguments is
/// [`CALL`], and the values of its arguments are no condition's (the
/// statement is an assignment: a local read there is grafted, glsl_ir.rs
/// `grafts`). A call that is the condition itself is grafted into it
/// (cf.rs `COND`); the values of its arguments are no condition's either.
pub(super) fn cond_calls<'a>(
    m: &Module<'_>,
    conds: &[u8],
    uses: &[u16],
    chain: &[Chain],
    arena: &Arena<'a>,
) -> Result<&'a [u8], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let n = m.instrs.len();
    let out = arena.alloc_copy(conds).map_err(oom)?;
    let builtin = |i: usize| matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Builtin { .. }));
    let marked = |i: usize| matches!(conds.get(i), Some(&cf::IN_COND | &cf::COND));
    /* the values inside a call of a condition: its arguments and its
     * expansion's steps, down to the reads */
    let inner = arena.alloc_filled(n, false).map_err(oom)?;
    for b in (0..n).filter(|&b| marked(b) && builtin(b)) {
        below(m, ValueId(b as u32), &mut |x| {
            inner[x] = true;
            true
        })?;
    }
    for i in 0..n {
        /* a call that is the condition itself: its statement is grafted
         * into the condition whole, its arguments are its statement's */
        if conds.get(i) == Some(&cf::COND) && builtin(i) && !inner[i] {
            below(m, ValueId(i as u32), &mut |x| {
                if matches!(out[x], cf::IN_COND | cf::COND) {
                    out[x] = 0;
                }
                true
            })?;
            continue;
        }
        if conds.get(i) != Some(&cf::IN_COND) || !builtin(i) || inner[i] {
            continue;
        }
        if uses.get(i) != Some(&1) {
            return Err(shape("a built-in's call in a condition read more than once (not built)"));
        }
        if !matches!(chain[i], Chain::No | Chain::Defer(_)) {
            return Err(shape(
                "a built-in's call in a condition inside another construct (a matrix product, a graft or a \
                 constructor; not built)",
            ));
        }
        out[i] = CALL;
        below(m, ValueId(i as u32), &mut |x| {
            if matches!(out[x], cf::IN_COND | cf::COND) {
                out[x] = 0;
            }
            true
        })?;
    }
    Ok(out)
}

/// Call `f` on each value `v` is made of (its operands, theirs, ...), not
/// `v` itself; `f` says whether to go below the value.
fn below(m: &Module<'_>, v: ValueId, f: &mut dyn FnMut(usize) -> bool) -> Result<(), PassError> {
    let mut stack = [ValueId(0); 64];
    let mut sp = 0;
    let push = |stack: &mut [ValueId; 64], sp: &mut usize, x: ValueId| -> Result<(), PassError> {
        if *sp == stack.len() {
            return Err(shape("a built-in's call in a condition of more than 64 values"));
        }
        stack[*sp] = x;
        *sp += 1;
        Ok(())
    };
    let mut err = Ok(());
    m.instrs[v.0 as usize].for_each_src(|s| {
        if err.is_ok() {
            err = push(&mut stack, &mut sp, s.val);
        }
    });
    err?;
    let mut seen = 0usize;
    while sp > 0 {
        sp -= 1;
        let x = stack[sp];
        seen += 1;
        if seen > 4096 {
            return Err(shape("a built-in's call in a condition of more than 4096 values"));
        }
        if !f(x.0 as usize) {
            continue;
        }
        let Some(op) = m.def(x) else { continue };
        let mut err = Ok(());
        op.for_each_src(|s| {
            if err.is_ok() {
                err = push(&mut stack, &mut sp, s.val);
            }
        });
        err?;
    }
    Ok(())
}

/// The other values of a condition that has [`CALL`]s, made at the `if`
/// after the calls' statements ([`Chain::Defer`] of the condition's first
/// value, as cf.rs `defer_conds` defers a condition): GLSL evaluates the
/// condition after the statements its calls are.
pub(super) fn defer_around_calls(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    conds: &[u8],
    list: &[L<'_>],
    depth: u32,
) -> Result<(), PassError> {
    if depth > 64 {
        return Err(shape("control flow nested deeper than 64"));
    }
    for l in list {
        let (roots, lists): ([Option<Src>; 8], [&[L<'_>]; 2]) = match *l {
            L::If { cond, then_, else_ } => {
                let mut r = [None; 8];
                let mut n = 0;
                leaves(cond, &mut r, &mut n);
                (r, [then_, else_])
            }
            L::Select { sel, then_, else_, .. } => {
                let mut r = [None; 8];
                r[0] = Some(sel.cond);
                (r, [then_, else_])
            }
            L::Loop { body, cont, .. } => ([None; 8], [body, cont]),
            L::Call { list, .. } => ([None; 8], [list, &[]]),
            L::Instr(_) | L::Break | L::Continue | L::SetFlag(_) => continue,
        };
        for x in lists {
            defer_around_calls(m, uses, chain, conds, x, depth + 1)?;
        }
        let Some(first) = roots[0] else { continue };
        /* the condition's values outside its calls' statements */
        let mut tree = [0u32; 64];
        let mut k = 0;
        let mut calls = false;
        for r in roots.iter().flatten() {
            let i = r.val.0 as usize;
            if conds.get(i) == Some(&CALL) {
                calls = true;
                continue;
            }
            if k == tree.len() {
                return Err(shape("a condition of more than 64 values"));
            }
            tree[k] = r.val.0;
            k += 1;
        }
        let mut j = 0;
        while j < k {
            let v = tree[j] as usize;
            j += 1;
            let Some(&Op::Alu(a, s)) = m.def(ValueId(v as u32)) else { continue };
            for x in &s[..a.arity()] {
                let i = x.val.0 as usize;
                if conds.get(i) == Some(&CALL) {
                    calls = true;
                    continue;
                }
                if tree[..k].contains(&x.val.0) {
                    continue;
                }
                if k == tree.len() {
                    return Err(shape("a condition of more than 64 values"));
                }
                tree[k] = x.val.0;
                k += 1;
            }
        }
        if !calls {
            continue;
        }
        for &v in &tree[..k] {
            let i = v as usize;
            if super::int_bool::is_konst(m, ValueId(v)) {
                continue;
            }
            match chain[i] {
                Chain::No if uses.get(i) == Some(&1) => chain[i] = Chain::Defer(first.val.0),
                Chain::Defer(_) => chain[i] = Chain::Defer(first.val.0),
                _ => {
                    return Err(shape(
                        "a condition with a built-in's call and a value the IR shares or makes elsewhere (not built)",
                    ))
                }
            }
        }
    }
    Ok(())
}

/// The IR values a condition reads (its `Cond::Ir` leaves), at most 8.
fn leaves(c: &Cond<'_>, out: &mut [Option<Src>; 8], n: &mut usize) {
    match *c {
        Cond::Ir(s) => {
            if *n < out.len() {
                out[*n] = Some(s);
                *n += 1;
            }
        }
        Cond::Not(x) => leaves(x, out, n),
        Cond::And(x, y) => {
            leaves(x, out, n);
            leaves(y, out, n);
        }
        Cond::Flag => {}
    }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The store of the local that the value `v`, a read inside a
    /// built-in's argument, is grafted from (glsl_ir.rs `grafts` leaves
    /// the read [`Chain::Arg`] and makes the store [`Chain::GraftStore`]).
    pub(super) fn arg_graft(&self, v: ValueId) -> Option<u32> {
        let i = v.0 as usize;
        if !matches!(self.chain.get(i), Some(Chain::Arg { .. })) {
            return None;
        }
        let Some(&Op::LoadLocal { local, index: None, .. }) = self.m.def(v) else { return None };
        (0..i).rev().find_map(|k| match self.m.instrs[k] {
            Op::StoreLocal { local: l, index: None, .. } if l == local && self.chain[k] == Chain::GraftStore => {
                Some(k as u32)
            }
            _ => None,
        })
    }

    /// The call `v` of a condition, a statement of its own ([`CALL`]):
    /// `<name>_retval`'s `deref_var`, the call's expression, the store.
    /// Its value is read where the condition reads it
    /// ([`Tx::retval_read`]).
    pub(super) fn cond_call(&mut self, v: ValueId) -> Result<(), PassError> {
        let i = v.0 as usize;
        let name = match self.m.origin_of(v) {
            Some(Origin::Builtin { id, .. }) => builtin_call::builtin_name(id).unwrap_or(""),
            _ => return Err(shape("a condition's call of no built-in")),
        };
        /* made as alu.rs `Tx::instr` makes a call, then stored */
        let made = match self.m.def(v) {
            Some(&Op::Alu(a, s)) => match self.calls.iter().find(|c| c.r == v.0) {
                Some(&c) => self.call(c)?,
                None => self.alu(v, a, s)?,
            },
            Some(Op::Tex { .. }) => self.look_up(v)?,
            _ => return Err(shape("a condition's built-in call of no operation")),
        };
        let val = Val { def: made, swz: [0, 1, 2, 3] };
        let comps = width(self.m, v).clamp(1, 4);
        let bits = self.b.sh.def(val.def).bits;
        let base = match (bits, super::int_bool::base_of(self.m, v)) {
            (1, _) => BaseType::Bool,
            (16, BaseType::Float) => BaseType::Float16,
            (32, b) => b,
            _ => return Err(shape("a condition's built-in call of a 16-bit int (not built)")),
        };
        let var = self.temp(retval_name(self.arena, name)?, comps, 0)?;
        self.b.sh.var_mut(var).ty.base = base;
        /* the left-hand side first, before the call's expression */
        let start = self.first[i];
        let at = if start.is_none() { self.statement_start() } else { Cursor::BeforeInstr(start) };
        let (deref, _) = self.at(at, |t| Ok(t.b.deref_var(var)?))?;
        let identity = (0..usize::from(comps)).all(|k| usize::from(val.swz[k]) == k);
        let value = if identity && self.b.sh.def(val.def).comps == comps {
            val.def
        } else {
            self.swizzle(AluSrc::swz(val.def, &val.swz[..usize::from(comps)]), comps)?
        };
        self.store_deref(deref, value, comps, (1 << comps) - 1)?;
        self.end_statement()?;
        self.vals[i] = Val::NONE;
        self.first[i] = InstrId::NONE;
        self.retvals.push(self.arena, (v.0, var)).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        Ok(())
    }

    /// The read of a condition's call ([`Tx::cond_call`]): its
    /// `<name>_retval`'s `load_deref`, here. None for any other value.
    pub(super) fn retval_read(&mut self, v: ValueId) -> Result<Option<Val>, PassError> {
        let Some(&(_, var)) = self.retvals.as_slice().iter().find(|x| x.0 == v.0) else {
            return Ok(None);
        };
        let comps = self.b.sh.var(var).ty.vec;
        let mark = self.mark(self.b.cursor);
        let d = self.b.deref_var(var)?;
        let def = self.load_deref(d, comps)?;
        let val = Val { def, swz: [0, 1, 2, 3] };
        self.vals[v.0 as usize] = val;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(Some(val))
    }
}
