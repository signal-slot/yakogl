// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The float built-in calls of an `if`'s condition whose `<name>_retval`
//! statements Mesa makes where the translation makes the calls.
//!
//! GLSL's inlining replaces a built-in's call with `<name>_retval =
//! <body>` ahead of the `if` (opt_function_inlining.cpp:102-125, :159), and
//! tree grafting moves it into a condition only when the condition is the
//! variable's read itself (opt_tree_grafting.cpp:243-253), so
//! glsl_to_nir makes the statements first, in the order of the calls, then
//! the condition's other values at the `if` (glsl_to_nir.cpp:801-808).
//! cf.rs `calls_in_conds` refuses every call inside a condition's
//! expression. For a condition whose calls the translation makes before
//! each of its other values, in their order (operands first, as
//! glsl_to_nir visits the expression, and in the IR's order), the values
//! are Mesa's after `nir_lower_vars_to_ssa` when lower_precision lowers
//! the condition and its calls as one tree (each `_retval` statement then
//! lowered as its call is), and [`cleared`] takes those calls out of the
//! refusal. glmark2's cel fs has one: `dot(V, N) <
//! mix(t.x, t.y, maxNdotL)`.
//!
//! Only a float operation's call is taken (cf.rs `Tx::cond_retval` of
//! snir-s1-bcd builds the `_retval` of those; with it, this is a no-op).

/* the scope this code had in the one file: the parent's imports and items */
use super::cf::{select, Cond, L};
use super::*;

/// `marks` (cf.rs `cond_marks`) with the calls [`retval_calls`] takes
/// cleared, for cf.rs `calls_in_conds`.
pub(super) fn cleared<'a>(
    m: &Module<'_>,
    tree: &[L<'_>],
    marks: &[u8],
    arena: &Arena<'a>,
) -> Result<&'a [u8], PassError> {
    let out = arena.alloc_filled(marks.len(), 0u8).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    out.copy_from_slice(marks);
    let mut taken = [u32::MAX; 32];
    let mut nt = 0;
    retval_calls(m, tree, &mut taken, &mut nt, 0);
    for &c in &taken[..nt] {
        if let Some(k) = out.get_mut(c as usize) {
            *k = 0;
        }
    }
    Ok(out)
}

/// The calls of each `if`'s own condition (`Cond::Ir`; no `?:`, `&&` or
/// `||` of statements in it) that [`retval_calls_of`] takes.
fn retval_calls(m: &Module<'_>, list: &[L<'_>], taken: &mut [u32; 32], nt: &mut usize, depth: u32) {
    if depth > 64 {
        return;
    }
    for l in list {
        match *l {
            L::If { cond, then_, else_ } => {
                if let Cond::Ir(s) = *cond {
                    retval_calls_of(m, s.val, taken, nt);
                }
                retval_calls(m, then_, taken, nt, depth + 1);
                retval_calls(m, else_, taken, nt, depth + 1);
            }
            L::Loop { body, cont, .. } => {
                retval_calls(m, body, taken, nt, depth + 1);
                retval_calls(m, cont, taken, nt, depth + 1);
            }
            L::Select { then_, else_, .. } => {
                retval_calls(m, then_, taken, nt, depth + 1);
                retval_calls(m, else_, taken, nt, depth + 1);
            }
            L::Call { list, .. } => retval_calls(m, list, taken, nt, depth + 1),
            L::Instr(_) | L::Break | L::Continue | L::Return | L::SetFlag(_) => {}
        }
    }
}

/// The calls of the condition `root` (those inside a call's argument too)
/// into `taken` when every one is a float operation's, they come before
/// the condition's other values ([`Walk::post`]) and the condition is one
/// 16-bit tree; none when one does not, or the walk does not fit.
fn retval_calls_of(m: &Module<'_>, root: ValueId, taken: &mut [u32; 32], nt: &mut usize) {
    let mut w = Walk { own: [ValueId(0); 64], no: 0, calls: [ValueId(0); 32], nc: 0 };
    if !w.post(m, root, 0) || w.nc == 0 {
        return;
    }
    /* the condition one tree lower_precision lowers: each `_retval`
     * statement is lowered as its call is, and the condition reads the
     * 16-bit variables (lower_precision.cpp:225-280, :958-1352); a call
     * of another class than its statement's is not modelled */
    let medium = |v: &ValueId| m.prec_of(*v) == Prec::Medium;
    if !w.own[..w.no].iter().all(medium) || !w.calls[..w.nc].iter().all(medium) {
        return;
    }
    /* the calls inside the calls' arguments, built with them */
    let mut seen = [ValueId(0); 64];
    let mut ns = 0;
    let mut stack = [ValueId(0); 64];
    let mut sp = 0;
    for &c in &w.calls[..w.nc] {
        stack[sp] = c;
        sp += 1;
    }
    while sp > 0 {
        sp -= 1;
        let (srcs, n) = operands(m, stack[sp]);
        for x in &srcs[..n] {
            if konst(m, x.val) || seen[..ns].contains(&x.val) {
                continue;
            }
            if ns == seen.len() || sp == stack.len() {
                return;
            }
            seen[ns] = x.val;
            ns += 1;
            if call(m, x.val) && !w.calls[..w.nc].contains(&x.val) {
                if w.nc == w.calls.len() {
                    return;
                }
                w.calls[w.nc] = x.val;
                w.nc += 1;
            }
            stack[sp] = x.val;
            sp += 1;
        }
    }
    let float_op = |v: &ValueId| matches!(m.def(*v), Some(Op::Alu(..))) && !int_bool::int_or_bool(m, *v);
    if !w.calls[..w.nc].iter().all(float_op) || *nt + w.nc > taken.len() {
        return;
    }
    for &c in &w.calls[..w.nc] {
        taken[*nt] = c.0;
        *nt += 1;
    }
}

/// [`retval_calls_of`]'s walk of a condition, operands first and in their
/// order, as glsl_to_nir visits the expression and the translation makes
/// it: the condition's own values, down to its calls.
struct Walk {
    own: [ValueId; 64],
    no: usize,
    calls: [ValueId; 32],
    nc: usize,
}

impl Walk {
    /// False when a call of the condition comes after one of its other
    /// values (in the walk or in the IR), the calls are not in the IR's
    /// order (the `_retval` statements'), the condition holds a `?:`,
    /// `&&` or `||` of statements, or it does not fit.
    fn post(&mut self, m: &Module<'_>, v: ValueId, depth: u32) -> bool {
        if konst(m, v) || self.own[..self.no].contains(&v) || self.calls[..self.nc].contains(&v) {
            return true;
        }
        if depth > 64 || select(m, v).is_some() {
            return false;
        }
        if call(m, v) {
            let after = self.calls[..self.nc].iter().all(|c| c.0 < v.0);
            if self.no > 0 || !after || self.nc == self.calls.len() {
                return false;
            }
            self.calls[self.nc] = v;
            self.nc += 1;
            return true;
        }
        let (srcs, n) = operands(m, v);
        for x in &srcs[..n] {
            if !self.post(m, x.val, depth + 1) {
                return false;
            }
        }
        if self.no == self.own.len() || self.calls[..self.nc].iter().any(|c| c.0 > v.0) {
            return false;
        }
        self.own[self.no] = v;
        self.no += 1;
        true
    }
}

fn call(m: &Module<'_>, v: ValueId) -> bool {
    matches!(m.origin_of(v), Some(Origin::Builtin { .. }))
}

fn konst(m: &Module<'_>, v: ValueId) -> bool {
    matches!(m.def(v), Some(Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_)))
}

fn operands(m: &Module<'_>, v: ValueId) -> ([Src; 3], usize) {
    match m.def(v) {
        Some(&Op::Alu(a, srcs)) => (srcs, a.arity()),
        _ => ([Src::id(ValueId(0)); 3], 0),
    }
}
