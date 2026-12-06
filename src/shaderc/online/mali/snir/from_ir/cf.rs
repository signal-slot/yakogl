// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Control flow (#11251, item E, "M4"): `if`, `?:` and the `&&` and
//! `||` that need statements, as glsl_to_nir makes them from the GLSL IR
//! Mesa's compile-time passes leave (paths under `src/compiler/glsl/` of
//! Mesa 26.2.1 unless named). Loops are not built yet ([`scope::owns`]).
//!
//! The front end's IR has GLSL's structure: an `if` of a condition
//! computed before it ([`Node::If`]) and its two branches. Where the IR
//! has an expression GLSL makes statements of, the translation makes
//! them: `c ? a : b` is an `if` that assigns `a` or `b` to
//! `conditional_tmp` (ast_to_hir.cpp:1985-2010), each operand evaluated in
//! its branch; `a && b` and `a || b` whose right operand needs statements
//! are an `if` into `and_tmp` or `or_tmp` (:1664-1730) ([`select`]). The
//! `if` comes where ast_to_hir evaluates the expression, ahead of the
//! statement that reads it (and of a constructor's assignments,
//! [`ahead_of_constructors`]).
//!
//! What runs on it before glsl_to_nir, in `do_common_optimization`
//! (glsl_parser_extras.cpp:2597-2606), and is mirrored here
//! ([`structure`]):
//!
//! - `do_if_simplification` (opt_if_simplification.cpp:77-127): an `if`
//!   with two empty branches is removed with its condition (refused here:
//!   the IR computed the condition already), one of a constant condition is
//!   replaced by the branch it takes, and an empty `then` takes the `else`
//!   under the condition's `logic_not` ([`Cond::Not`]).
//! - `opt_flatten_nested_if_blocks` (opt_flatten_nested_if_blocks.cpp:
//!   84-103): `if (a) { if (b) B }`, with nothing else in the outer `then`
//!   and no `else` on either, is `if (a && b) B` ([`Cond::And`]). The
//!   inner condition's instructions join the outer one's.
//! - `do_tree_grafting` grafts only inside a basic block
//!   (ir_basic_block.cpp:47-90: an `if`, a loop, a jump and a call end
//!   one; opt_tree_grafting.cpp:146-151, :262-273 stop at a loop and at an
//!   `if`'s branches, and graft into an `if`'s condition only when it is
//!   the variable's read itself): [`steps`] and [`cond_marks`] give
//!   glsl_ir.rs's `grafts` and `defer_rhs` the walk with the blocks' edges.
//!
//! Then glsl_to_nir (glsl_to_nir.cpp): `nir_push_if` of the condition
//! (:801-808).
//!
//! Refused by name: a `return` before the end of `main`
//! (`nir_lower_returns`' flag), a built-in's call inside a condition's
//! expression (its `_retval` stays), a `?:` of a constant condition.

use super::*;
use crate::shaderc::online::ir::Prec;

/// The depth the shape of the control flow is followed to.
const MAX_DEPTH: u32 = 64;

/// One step of GLSL IR's walk in the order glsl_to_nir visits it, as
/// [`steps`] gives it: an IR instruction, or the edge of a basic block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Instr(u32),
    Edge,
}

/// An `if`'s condition in GLSL IR after the passes ([`structure`]).
#[derive(Clone, Copy, Debug)]
pub(super) enum Cond<'a> {
    /// The IR's condition value.
    Ir(Src),
    /// `logic_not` of the condition (`do_if_simplification`).
    Not(&'a Cond<'a>),
    /// `logic_and` of two conditions (`opt_flatten_nested_if_blocks`).
    And(&'a Cond<'a>, &'a Cond<'a>),
}

/// The control flow as GLSL IR has it before glsl_to_nir.
#[derive(Clone, Copy, Debug)]
pub(super) enum L<'a> {
    Instr(u32),
    If {
        cond: &'a Cond<'a>,
        then_: &'a [L<'a>],
        else_: &'a [L<'a>],
    },
    /// The `if` of a `?:`, `&&` or `||` ([`select`]) of the value `v`:
    /// each branch's statements, then its store of the operand into the
    /// temporary; the value is the temporary's read.
    Select {
        v: u32,
        sel: Sel,
        then_: &'a [L<'a>],
        else_: &'a [L<'a>],
    },
}

/// An operand a select stores in one branch: the IR's value, or GLSL's
/// constant `true` or `false` (`a || b`, `a && b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    Src(Src),
    Bool(bool),
}

/// A select of GLSL IR ([`select`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sel {
    pub(super) cond: Src,
    pub(super) picks: [Pick; 2],
    pub(super) name: &'static str,
}

/// The value `v` is an `if` of GLSL IR into a temporary: a `?:`
/// (`conditional_tmp`, ast_to_hir.cpp:1985-2010), an `&&` or `||` whose
/// right operand needs statements (`and_tmp`, `or_tmp`, :1664-1730).
pub(super) fn select(m: &Module<'_>, v: ValueId) -> Option<Sel> {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return None };
    match a {
        AluOp::Bcsel if m.origin_of(v) == Some(Origin::Select) => {
            Some(Sel { cond: s[0], picks: [Pick::Src(s[1]), Pick::Src(s[2])], name: "conditional_tmp" })
        }
        AluOp::Iand if super::int_bool::statement_logic(m, v) => {
            Some(Sel { cond: s[0], picks: [Pick::Src(s[1]), Pick::Bool(false)], name: "and_tmp" })
        }
        AluOp::Ior if super::int_bool::statement_logic(m, v) => {
            Some(Sel { cond: s[0], picks: [Pick::Bool(true), Pick::Src(s[1])], name: "or_tmp" })
        }
        _ => None,
    }
}

/// Every select's value ([`select`]), ascending.
pub(super) fn selects<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [u32], PassError> {
    let mut out = AVec::new();
    for i in 0..m.instrs.len() as u32 {
        if select(m, ValueId(i)).is_some() {
            out.push(arena, i).map_err(oom)?;
        }
    }
    Ok(out.into_slice())
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

fn one<'a, T: Copy>(arena: &Arena<'a>, x: T) -> Result<&'a T, PassError> {
    Ok(&arena.alloc_copy(&[x]).map_err(oom)?[0])
}

/// The control flow of `m`'s body after `do_if_simplification` and
/// `opt_flatten_nested_if_blocks` (the module doc), the `return` that
/// ends `main` left out.
pub(super) fn structure<'a>(m: &Module<'_>, uses: &[u16], arena: &Arena<'a>) -> Result<&'a [L<'a>], PassError> {
    let nodes = m.nodes_of(m.body);
    let body = match nodes.split_last() {
        Some((Node::Return, rest)) => rest,
        _ => nodes,
    };
    shape_list(m, uses, body, arena, 0)
}

fn shape_list<'a>(
    m: &Module<'_>,
    uses: &[u16],
    nodes: &[Node],
    arena: &Arena<'a>,
    depth: u32,
) -> Result<&'a [L<'a>], PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    let mut out = AVec::new();
    for node in nodes {
        match *node {
            Node::Instr(id) => out.push(arena, L::Instr(id.0)).map_err(oom)?,
            Node::If { cond, then_, else_ } => {
                let t = shape_list(m, uses, m.nodes_of(then_), arena, depth + 1)?;
                let e = shape_list(m, uses, m.nodes_of(else_), arena, depth + 1)?;
                /* a constant condition: the branch it takes, in place of
                 * the if (opt_if_simplification.cpp:96-113) */
                if let Some((_, _, b)) = super::int_bool::konst(m, cond.val) {
                    let taken = if b[usize::from(cond.swizzle[0] & 3)] != 0 { t } else { e };
                    out.extend_from_slice(arena, taken).map_err(oom)?;
                    continue;
                }
                /* do_if_simplification (opt_if_simplification.cpp:79-127) */
                let (cond, t, e) = match (t.is_empty(), e.is_empty()) {
                    (true, true) => {
                        return Err(shape(
                            "an if with two empty branches (GLSL's do_if_simplification removes it with its \
                             condition)",
                        ))
                    }
                    (true, false) => (Cond::Not(one(arena, Cond::Ir(cond))?), e, t),
                    _ => (Cond::Ir(cond), t, e),
                };
                /* opt_flatten_nested_if_blocks (:84-103): the outer then
                 * holds the inner if alone (its condition's values, no
                 * statement), neither has an else */
                let mut cond = cond;
                let mut t = t;
                if e.is_empty() {
                    if let Some((&L::If { cond: inner, then_, else_: &[] }, before)) = t.split_last() {
                        if before.iter().all(|l| matches!(*l, L::Instr(i) if !statement(m, i))) {
                            for l in before {
                                out.push(arena, *l).map_err(oom)?;
                            }
                            cond = Cond::And(one(arena, cond)?, inner);
                            t = then_;
                        }
                    }
                }
                out.push(arena, L::If { cond: one(arena, cond)?, then_: t, else_: e }).map_err(oom)?;
            }
            /* scope::owns refuses a loop */
            Node::Loop { .. } | Node::Break | Node::Continue => return Err(shape("a loop (not built)")),
            Node::Return => return Err(shape("a return before the end of main (nir_lower_returns; not built)")),
        }
    }
    selects_of(m, uses, out.into_slice(), arena, depth)
}

/// The selects of `list` ([`select`]) as GLSL IR has them: an `if` at the
/// select's place, each operand's values and statements (a constructor's
/// stores, a built-in's expansion) in its branch, the select's value then
/// the temporary's read. A select inside another's operand is in that
/// one's branch.
fn selects_of<'a>(
    m: &Module<'_>,
    uses: &[u16],
    list: &'a [L<'a>],
    arena: &Arena<'a>,
    depth: u32,
) -> Result<&'a [L<'a>], PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    if !list.iter().any(|l| matches!(*l, L::Instr(i) if select(m, ValueId(i)).is_some())) {
        return Ok(list);
    }
    /* the branch each instruction of the list is claimed by: (the item of
     * the select, the branch), the outer selects first */
    let claim = arena.alloc_filled(list.len(), (u32::MAX, 0u8)).map_err(oom)?;
    let at = |i: u32| list.iter().position(|l| matches!(*l, L::Instr(x) if x == i));
    for k in (0..list.len()).rev() {
        let L::Instr(v) = list[k] else { continue };
        let Some(sel) = select(m, ValueId(v)) else { continue };
        if claim[k].0 != u32::MAX {
            continue;
        }
        if uses.get(v as usize) != Some(&1) {
            return Err(shape("a ?:, && or || whose value is read more than once"));
        }
        if super::int_bool::is_konst(m, sel.cond.val) {
            return Err(shape("a ?: of a constant condition (ast_to_hir picks the operand; not built)"));
        }
        for (b, p) in sel.picks.iter().enumerate() {
            let Pick::Src(x) = *p else { continue };
            let mut stack = [ValueId(0); 64];
            let mut n = 1;
            stack[0] = x.val;
            while n > 0 {
                n -= 1;
                let y = stack[n];
                if super::int_bool::is_konst(m, y) {
                    continue;
                }
                let Some(j) = at(y.0) else {
                    return Err(shape("a ?:, && or || operand made outside its statement"));
                };
                if claim[j] == (k as u32, b as u8) {
                    continue;
                }
                if claim[j].0 != u32::MAX {
                    return Err(shape("a ?:, && or || operand shared with another reader"));
                }
                claim[j] = (k as u32, b as u8);
                let mut push = |z: ValueId| {
                    if n == stack.len() {
                        return Err(shape("a ?:, && or || operand of more than 64 values"));
                    }
                    stack[n] = z;
                    n += 1;
                    Ok(())
                };
                match m.def(y) {
                    Some(&Op::Alu(a, srcs)) => {
                        for z in &srcs[..a.arity()] {
                            push(z.val)?;
                        }
                    }
                    /* a constructor's temporary: its stores are the
                     * operand's statements */
                    Some(&Op::LoadLocal { local, index: None, .. })
                        if m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) =>
                    {
                        for (i, op) in m.instrs.iter().enumerate() {
                            if let Op::StoreLocal { local: l, src, .. } = *op {
                                if l == local {
                                    push(ValueId(i as u32))?;
                                    push(src.val)?;
                                }
                            }
                        }
                    }
                    Some(Op::StoreLocal { .. }) => {}
                    Some(Op::LoadLocal { .. } | Op::LoadInput { .. } | Op::LoadUniform { .. }) => {}
                    _ => return Err(shape("a ?:, && or || operand of a shape not built")),
                }
                /* a built-in's expansion reads its values as it needs
                 * (call.rs builds Mesa's body from the arguments) */
                let expansion = matches!(m.origin_of(y), Some(Origin::Step | Origin::Builtin { .. }));
                if !expansion && !matches!(m.def(y), Some(Op::StoreLocal { .. })) && uses.get(y.0 as usize) != Some(&1)
                {
                    return Err(shape("a ?:, && or || operand shared with another reader"));
                }
            }
        }
    }
    let branch = |k: usize, b: u8| -> Result<&'a [L<'a>], PassError> {
        let mut out = AVec::new();
        for (j, l) in list.iter().enumerate() {
            if claim[j] == (k as u32, b) {
                out.push(arena, *l).map_err(oom)?;
            }
        }
        selects_of(m, uses, out.into_slice(), arena, depth + 1)
    };
    let mut out = AVec::new();
    for (k, l) in list.iter().enumerate() {
        if claim[k].0 != u32::MAX {
            continue;
        }
        if let L::Instr(v) = *l {
            if let Some(sel) = select(m, ValueId(v)) {
                let (then_, else_) = (branch(k, 0)?, branch(k, 1)?);
                out.push(arena, L::Select { v, sel, then_, else_ }).map_err(oom)?;
            }
        }
        out.push(arena, *l).map_err(oom)?;
    }
    ahead_of_constructors(m, uses, out.into_slice(), arena)
}

/// A select that is an argument of a constructor: ast_function evaluates
/// every argument, the select's `if` with it, before the constructor's
/// assignments to its temporary (ast_function.cpp:1528-1597
/// `emit_inline_vector_constructor` after `process_parameters`); the IR
/// stores each argument as it goes. The select's `if`, with its
/// condition's values, moves ahead of the constructor's first store.
fn ahead_of_constructors<'a>(
    m: &Module<'_>,
    uses: &[u16],
    list: &'a [L<'a>],
    arena: &Arena<'a>,
) -> Result<&'a [L<'a>], PassError> {
    let mut list = list;
    let mut p = 0;
    while p < list.len() {
        let L::Select { v, sel, .. } = list[p] else {
            p += 1;
            continue;
        };
        /* the store of the select's value: a constructor's lane */
        let temp = m.instrs.iter().find_map(|op| match *op {
            Op::StoreLocal { local, src, .. }
                if src.val.0 == v && m.locals.get(local.0 as usize).is_some_and(|d| d.name.is_empty()) =>
            {
                Some(local)
            }
            _ => None,
        });
        let stores_to = |l: &L<'_>, t| match *l {
            L::Instr(i) => matches!(m.def(ValueId(i)), Some(&Op::StoreLocal { local, .. }) if local == t),
            _ => false,
        };
        let first = temp.and_then(|t| list[..p].iter().position(|l| stores_to(l, t)));
        let Some(q) = first else {
            p += 1;
            continue;
        };
        /* the condition's values the select alone reads */
        let mut tree = [u32::MAX; 64];
        let mut n = 0;
        let mut stack = [sel.cond.val; 64];
        let mut k = 1;
        while k > 0 {
            k -= 1;
            let y = stack[k];
            if super::int_bool::is_konst(m, y) || uses.get(y.0 as usize) != Some(&1) || n == tree.len() {
                continue;
            }
            tree[n] = y.0;
            n += 1;
            if let Some(&Op::Alu(a, srcs)) = m.def(y) {
                for z in &srcs[..a.arity()] {
                    if k < stack.len() {
                        stack[k] = z.val;
                        k += 1;
                    }
                }
            }
        }
        let moved = |l: &L<'_>| matches!(*l, L::Instr(i) if tree[..n].contains(&i));
        let mut out = AVec::new();
        out.extend_from_slice(arena, &list[..q]).map_err(oom)?;
        for l in &list[q..p] {
            if moved(l) {
                out.push(arena, *l).map_err(oom)?;
            }
        }
        out.push(arena, list[p]).map_err(oom)?;
        for l in &list[q..p] {
            if !moved(l) {
                out.push(arena, *l).map_err(oom)?;
            }
        }
        out.extend_from_slice(arena, &list[p + 1..]).map_err(oom)?;
        list = out.into_slice();
        p += 1;
    }
    Ok(list)
}

/// The IR instruction `i` is a statement of GLSL IR, or makes one before
/// `opt_flatten_nested_if_blocks` runs: an assignment, a `discard`, a `?:`
/// (an `if`, ast_to_hir.cpp:1985-2010), a built-in's call (inlined as
/// statements by `lower_builtins`, glsl_parser_extras.cpp:2493).
fn statement(m: &Module<'_>, i: u32) -> bool {
    let v = ValueId(i);
    matches!(
        m.def(v),
        Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard | Op::Alu(AluOp::Bcsel, _)) | None
    ) || matches!(m.origin_of(v), Some(Origin::Builtin { .. } | Origin::Step))
        || select(m, v).is_some()
}

/// The walk of `tree` in glsl_to_nir's order with the edges of GLSL's
/// basic blocks (ir_basic_block.cpp:47-90): before and after each branch
/// of an `if`. An `if`'s condition is in the block before it.
pub(super) fn steps<'a>(tree: &[L<'_>], arena: &Arena<'a>) -> Result<&'a [Step], PassError> {
    let mut out = AVec::new();
    steps_of(tree, &mut out, arena)?;
    Ok(out.into_slice())
}

fn steps_of<'a>(list: &[L<'_>], out: &mut AVec<'a, Step>, arena: &Arena<'a>) -> Result<(), PassError> {
    for l in list {
        match *l {
            L::Instr(i) => out.push(arena, Step::Instr(i)).map_err(oom)?,
            L::If { then_, else_, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(then_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(else_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
            L::Select { then_, else_, .. } => {
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(then_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
                steps_of(else_, out, arena)?;
                out.push(arena, Step::Edge).map_err(oom)?;
            }
        }
    }
    Ok(())
}

/// Where each IR value stands in the conditions of the `if`s of `tree`:
/// [`IN_COND`] for a value of a condition's expression, [`COND`] for a
/// condition that is one value read whole (`if (b)`). GLSL grafts into an
/// `if`'s condition only when the condition is the variable's read itself
/// (opt_tree_grafting.cpp:262-273, `do_graft` of the condition, then no
/// visit of its operands), so a local read inside a condition keeps its
/// variable, and so does a built-in's call, whose `<name>_retval` its
/// inlining made ([`grafts`]'s caller refuses those).
pub(super) fn cond_marks<'a>(m: &Module<'_>, tree: &[L<'_>], arena: &Arena<'a>) -> Result<&'a [u8], PassError> {
    let marks = arena.alloc_filled(m.instrs.len(), 0u8).map_err(oom)?;
    mark_list(m, tree, marks, 0)?;
    Ok(marks)
}

/// [`cond_marks`]: a value of a condition's expression.
pub(super) const IN_COND: u8 = 1;
/// [`cond_marks`]: a condition read whole.
pub(super) const COND: u8 = 2;

fn mark_list(m: &Module<'_>, list: &[L<'_>], marks: &mut [u8], depth: u32) -> Result<(), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    for l in list {
        match *l {
            L::Instr(_) => {}
            L::If { cond, then_, else_ } => {
                match *cond {
                    Cond::Ir(s) if s.swizzle[0] == 0 && width(m, s.val) == 1 => {
                        if let Some(x) = marks.get_mut(s.val.0 as usize) {
                            *x = COND;
                        }
                        mark_operands(m, s.val, marks, 0);
                    }
                    _ => mark_cond(m, cond, marks),
                }
                mark_list(m, then_, marks, depth + 1)?;
                mark_list(m, else_, marks, depth + 1)?;
            }
            L::Select { sel, then_, else_, .. } => {
                let s = sel.cond;
                if s.swizzle[0] == 0 && width(m, s.val) == 1 {
                    if let Some(x) = marks.get_mut(s.val.0 as usize) {
                        *x = COND;
                    }
                    mark_operands(m, s.val, marks, 0);
                } else {
                    mark_cond(m, &Cond::Ir(s), marks);
                }
                mark_list(m, then_, marks, depth + 1)?;
                mark_list(m, else_, marks, depth + 1)?;
            }
        }
    }
    Ok(())
}

fn mark_cond(m: &Module<'_>, c: &Cond<'_>, marks: &mut [u8]) {
    match *c {
        Cond::Ir(s) => {
            if let Some(x) = marks.get_mut(s.val.0 as usize) {
                *x = IN_COND;
            }
            mark_operands(m, s.val, marks, 0);
        }
        Cond::Not(x) => mark_cond(m, x, marks),
        Cond::And(x, y) => {
            mark_cond(m, x, marks);
            mark_cond(m, y, marks);
        }
    }
}

/// The operands of `v` (an operation's, down to the reads) are values of a
/// condition's expression.
fn mark_operands(m: &Module<'_>, v: ValueId, marks: &mut [u8], depth: u32) {
    let Some(&Op::Alu(a, s)) = m.def(v) else { return };
    if depth > 64 {
        return;
    }
    for x in &s[..a.arity()] {
        if let Some(k) = marks.get_mut(x.val.0 as usize) {
            *k = IN_COND;
        }
        mark_operands(m, x.val, marks, depth + 1);
    }
}

/// The built-in calls inside a condition's expression: GLSL's inlining
/// (lower_builtins.cpp) leaves `<name>_retval = <body>` before the `if`,
/// which tree grafting does not move into the condition ([`cond_marks`]).
pub(super) fn calls_in_conds(m: &Module<'_>, marks: &[u8]) -> Result<(), PassError> {
    for (i, &k) in marks.iter().enumerate() {
        if k == IN_COND && matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Builtin { .. })) {
            return Err(shape(
                "a built-in's call inside an if's condition (GLSL keeps its _retval variable: no graft into the \
                 condition's expression; not built)",
            ));
        }
    }
    Ok(())
}

/// The IR values a condition reads (its `Cond::Ir` leaves), at most 8.
fn cond_roots(c: &Cond<'_>, out: &mut [u32; 8], n: &mut usize) {
    match *c {
        Cond::Ir(s) => {
            if *n < out.len() {
                out[*n] = s.val.0;
                *n += 1;
            }
        }
        Cond::Not(x) => cond_roots(x, out, n),
        Cond::And(x, y) => {
            cond_roots(x, out, n);
            cond_roots(y, out, n);
        }
    }
}

/// glsl_to_nir evaluates an `if`'s condition at the `if`; the IR can have
/// made a value of it ahead of a statement GLSL makes first (`while (i++ <
/// n)` reads the old value of `i` before the step's store, GLSL its copy
/// after it; a `?:` in the condition). As glsl_ir.rs's
/// `defer_rhs` does for an assignment: when a value of the condition's
/// tree (each read by it alone) is made before the last statement or
/// block edge ahead of the condition, the whole tree is made at the `if`
/// ([`Chain::Defer`] of the condition's first value).
pub(super) fn defer_conds(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    steps: &[Step],
    tree: &[L<'_>],
    selects: &[u32],
) -> Result<(), PassError> {
    defer_conds_of(m, uses, chain, steps, tree, selects, 0)
}

fn defer_conds_of(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    steps: &[Step],
    list: &[L<'_>],
    selects: &[u32],
    depth: u32,
) -> Result<(), PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    for l in list {
        let (cond, lists): (Cond<'_>, [&[L<'_>]; 2]) = match *l {
            L::If { cond, then_, else_ } => (*cond, [then_, else_]),
            L::Select { sel, then_, else_, .. } => (Cond::Ir(sel.cond), [then_, else_]),
            L::Instr(_) => continue,
        };
        for x in lists {
            defer_conds_of(m, uses, chain, steps, x, selects, depth + 1)?;
        }
        let mut roots = [u32::MAX; 8];
        let mut n = 0;
        cond_roots(&cond, &mut roots, &mut n);
        let pos = |v: u32| steps.iter().position(|s| *s == Step::Instr(v));
        let Some(at) = roots[..n].iter().filter_map(|&r| pos(r)).max() else { continue };
        /* the last statement or edge before the condition */
        let prev = (0..at).rev().find(|&p| match steps[p] {
            Step::Edge => true,
            Step::Instr(x) => {
                matches!(m.def(ValueId(x)), Some(Op::StoreLocal { .. } | Op::StoreOutput { .. } | Op::Discard))
            }
        });
        let Some(prev) = prev else { continue };
        let own = |chain: &[Chain], v: ValueId| {
            uses.get(v.0 as usize) == Some(&1)
                && chain.get(v.0 as usize) == Some(&Chain::No)
                && matches!(
                    m.def(v),
                    Some(
                        Op::Alu(..) | Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }
                    )
                )
        };
        let mut tree = [ValueId(0); 64];
        let mut k = 0;
        for &r in &roots[..n] {
            if own(chain, ValueId(r)) && k < tree.len() {
                tree[k] = ValueId(r);
                k += 1;
            }
        }
        let mut j = 0;
        while j < k {
            let v = tree[j];
            j += 1;
            if selects.contains(&v.0) {
                continue;
            }
            if let Some(&Op::Alu(a, srcs)) = m.def(v) {
                for x in &srcs[..a.arity()] {
                    if own(chain, x.val) && !tree[..k].contains(&x.val) {
                        if k == tree.len() {
                            return Err(shape("a condition of more than 64 values"));
                        }
                        tree[k] = x.val;
                        k += 1;
                    }
                }
            }
        }
        if tree[..k].iter().any(|v| pos(v.0).is_some_and(|p| p < prev)) {
            for v in &tree[..k] {
                chain[v.0 as usize] = Chain::Defer(roots[0]);
            }
        }
    }
    Ok(())
}

/// The `if` conditions are read by the `if` too (`count_uses` counts the
/// instructions' sources).
pub(super) fn count_cond_uses(m: &Module<'_>, uses: &mut [u16]) {
    for node in m.nodes {
        if let Node::If { cond, .. } = *node {
            if let Some(u) = uses.get_mut(cond.val.0 as usize) {
                *u = u.saturating_add(1);
            }
        }
    }
}

/// The constant `v` is a vector of the source: a reader reads a lane past
/// its first, and it is no literal (a literal is one value, never
/// negative: `-k` is a negation). A constructor of constants is a vector
/// `ir_constant`, which glsl_to_nir reads whole, swizzled to the lane
/// (`vec2(-0.0).x`), where the front end's IR reads the lane alone. The
/// front end makes one constant of equal values, so a constant of one
/// value that is not negative can be a literal too (`vec4(0.0)` and `x !=
/// 0.0`): not known, left as the IR has it.
pub(super) fn vector_constant(m: &Module<'_>, v: ValueId) -> bool {
    match super::int_bool::konst(m, v) {
        Some((BaseType::Float, _, b)) if b.iter().all(|&x| x == b[0]) && b[0] >> 31 & 1 == 0 => return false,
        Some((BaseType::Int | BaseType::Bool, _, b)) if b.iter().all(|&x| x == b[0]) => return false,
        _ => {}
    }
    let far = |s: Src, mask: u8| s.val == v && (0..4).any(|c| mask >> c & 1 != 0 && s.swizzle[c] > 0);
    m.instrs.iter().enumerate().any(|(i, op)| match *op {
        Op::Alu(a, srcs) => {
            let w = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                AluOp::Fdot4 => 4,
                _ => width(m, ValueId(i as u32)).clamp(1, 4),
            };
            srcs[..a.arity()].iter().any(|&s| far(s, (1u8 << w) - 1))
        }
        Op::StoreLocal { src, write_mask, .. } => far(src, write_mask),
        Op::StoreOutput { slot, src } => {
            let w = m.outputs.iter().find(|d| d.slot() == slot).map_or(4, |d| d.components.clamp(1, 4));
            far(src, (1u8 << w) - 1)
        }
        _ => false,
    })
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// glsl_to_nir's walk of the control flow ([`structure`]).
    pub(super) fn walk(&mut self, list: &[L<'a>]) -> Result<(), PassError> {
        /* the list's declarations, at its head (ast_to_hir.cpp:6090-6096) */
        for l in list {
            let &L::Instr(i) = l else { continue };
            let (Some(Origin::Init { .. }), Some(&Op::StoreLocal { local, .. })) =
                (self.m.origin_of(ValueId(i)), self.m.def(ValueId(i)))
            else {
                continue;
            };
            if self.inits.iter().any(|x| x.0 == local.0) {
                self.decls.push(self.arena, (local.0, self.block, self.last_store)).map_err(oom)?;
            }
        }
        for l in list {
            match *l {
                L::Instr(i) => self.instr(ValueId(i))?,
                /* visit(ir_if) (glsl_to_nir.cpp:801-808) */
                L::If { cond, then_, else_ } => {
                    self.conds_deferred(cond)?;
                    let c = self.cond(cond)?;
                    let nif = self.b.push_if(c)?;
                    self.enter();
                    self.walk(then_)?;
                    self.b.push_else(nif);
                    self.enter();
                    self.walk(else_)?;
                    self.b.pop_if(nif);
                    self.enter();
                }
                L::Select { v, sel, then_, else_ } => self.select_if(v, sel, then_, else_)?,
            }
        }
        Ok(())
    }

    /// The values of an `if`'s condition made at the `if` ([`defer_conds`]).
    fn conds_deferred(&mut self, cond: &Cond<'a>) -> Result<(), PassError> {
        let mut roots = [u32::MAX; 8];
        let mut n = 0;
        cond_roots(cond, &mut roots, &mut n);
        for k in 0..self.chain.len() {
            if let Chain::Defer(x) = self.chain[k] {
                if roots[..n].contains(&x) {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                }
            }
        }
        Ok(())
    }

    /// A select's `if` ([`select`]): the temporary (an
    /// `ir_var_temporary`, no precision), the condition, then each branch's
    /// statements and the store of its operand.
    fn select_if(&mut self, v: u32, sel: Sel, then_: &[L<'a>], else_: &[L<'a>]) -> Result<(), PassError> {
        let m = self.m;
        if !matches!(self.chain[v as usize], Chain::No | Chain::Defer(_) | Chain::Graft(_)) {
            return Err(shape(
                "a ?:, && or || inside a built-in's argument, a matrix product or a constructor's constant (not built)",
            ));
        }
        /* `&&` and `||` are one bool; a `?:` has its operands' type,
         * recorded in the lanes table (lower.rs) */
        let comps = match sel.picks {
            [Pick::Src(_), Pick::Src(_)] => m.lanes_of(ValueId(v)).ok_or(shape("a ?: of no recorded width"))?,
            _ => 1,
        };
        let comps = comps.clamp(1, 4);
        /* lower_precision's find_lowerable_rvalues (lower_precision.cpp
         * :585-605) gives a temporary the precision of what is assigned to
         * it: highp for an operand that is not a constant, mediump for a
         * lowerable one when nothing was assigned yet */
        let mut precision = 0;
        for p in sel.picks {
            let Pick::Src(x) = p else { continue };
            if super::int_bool::is_konst(m, x.val) {
                continue;
            }
            precision = match m.prec_of(x.val) {
                Prec::Medium if precision == 0 => 2,
                Prec::Medium => precision,
                _ => 1,
            };
        }
        let var = self.temp(sel.name, comps, precision)?;
        self.b.sh.var_mut(var).ty.base = super::int_bool::base_of(m, ValueId(v));
        self.selected.push(self.arena, (v, var)).map_err(oom)?;
        self.conds_deferred(&Cond::Ir(sel.cond))?;
        let c = self.cond(&Cond::Ir(sel.cond))?;
        let nif = self.b.push_if(c)?;
        self.enter();
        self.walk(then_)?;
        self.pick(var, comps, sel.picks[0])?;
        self.b.push_else(nif);
        self.enter();
        self.walk(else_)?;
        self.pick(var, comps, sel.picks[1])?;
        self.b.pop_if(nif);
        self.enter();
        Ok(())
    }

    /// A select's assignment of one operand to its temporary.
    fn pick(&mut self, var: VarId, comps: u8, p: Pick) -> Result<(), PassError> {
        match p {
            Pick::Src(s) => self.store(var, comps, s, (1 << comps) - 1, false),
            /* `ir_constant(true)` or `(false)` */
            Pick::Bool(b) => {
                let deref = self.lhs(var)?;
                let k = self.const_temp(BaseType::Bool, &[u64::from(b)])?;
                let d = self.b.deref_var(k)?;
                let value = self.load_deref(d, 1)?;
                self.store_deref(deref, value, 1, 1)?;
                self.end_statement()
            }
        }
    }

    /// The value of a select: its temporary's read. None for another
    /// value.
    pub(super) fn select_read(&mut self, v: ValueId) -> Result<Option<DefId>, PassError> {
        let Some(&(_, var)) = self.selected.as_slice().iter().find(|x| x.0 == v.0) else {
            return Ok(None);
        };
        let comps = self.b.sh.var(var).ty.vec;
        let mark = self.mark(self.b.cursor);
        let d = self.b.deref_var(var)?;
        let out = self.load_deref(d, comps)?;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(Some(out))
    }

    /// A new block starts at the builder's place (the start of a branch, a
    /// loop's body, or what follows either): the next assignment starts
    /// there.
    fn enter(&mut self) {
        if let Cursor::BeforeBlock(b) | Cursor::AfterBlock(b) = self.b.cursor {
            self.block = b;
        }
        self.last_store = InstrId::NONE;
    }

    /// The condition's def, evaluated where glsl_to_nir evaluates it, right
    /// before `nir_push_if`: its operations after the IR's own values.
    fn cond(&mut self, c: &Cond<'a>) -> Result<DefId, PassError> {
        match *c {
            Cond::Ir(s) => {
                let a = self.src(s, 1)?;
                if a.swizzle[0] == 0 && self.b.sh.def(a.def).comps == 1 {
                    Ok(a.def)
                } else {
                    self.swizzle(a, 1)
                }
            }
            Cond::Not(x) => {
                let d = self.cond(x)?;
                self.logic(NirOp::Inot, &[AluSrc::from(d)])
            }
            Cond::And(x, y) => {
                let a = self.cond(x)?;
                let b = self.cond(y)?;
                self.logic(NirOp::Iand, &[AluSrc::from(a), AluSrc::from(b)])
            }
        }
    }

    fn logic(&mut self, op: NirOp, srcs: &[AluSrc]) -> Result<DefId, PassError> {
        self.b.fp_math_ctrl = 0;
        let out = self.b.alu_comps(op, 1, srcs);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        Ok(out?)
    }
}
