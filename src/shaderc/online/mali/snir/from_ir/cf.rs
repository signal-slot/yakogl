// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Control flow (#11251, item E, "M4"): `if`, as glsl_to_nir makes it
//! from the GLSL IR Mesa's compile-time passes leave (paths under
//! `src/compiler/glsl/` of Mesa 26.2.1 unless named). Loops are not built
//! yet ([`scope::owns`]).
//!
//! The front end's IR has GLSL's structure: an `if` of a condition
//! computed before it ([`Node::If`]) and its two branches.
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
//! expression (its `_retval` stays).

use super::*;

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
    If { cond: &'a Cond<'a>, then_: &'a [L<'a>], else_: &'a [L<'a>] },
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
pub(super) fn structure<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [L<'a>], PassError> {
    let nodes = m.nodes_of(m.body);
    let body = match nodes.split_last() {
        Some((Node::Return, rest)) => rest,
        _ => nodes,
    };
    shape_list(m, body, arena, 0)
}

fn shape_list<'a>(m: &Module<'_>, nodes: &[Node], arena: &Arena<'a>, depth: u32) -> Result<&'a [L<'a>], PassError> {
    if depth > MAX_DEPTH {
        return Err(shape("control flow nested deeper than 64"));
    }
    let mut out = AVec::new();
    for node in nodes {
        match *node {
            Node::Instr(id) => out.push(arena, L::Instr(id.0)).map_err(oom)?,
            Node::If { cond, then_, else_ } => {
                let t = shape_list(m, m.nodes_of(then_), arena, depth + 1)?;
                let e = shape_list(m, m.nodes_of(else_), arena, depth + 1)?;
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
    Ok(out.into_slice())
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
            }
        }
        Ok(())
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
