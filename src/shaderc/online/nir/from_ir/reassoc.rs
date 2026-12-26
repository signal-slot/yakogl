// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL's `reassociate_constant` across a grafted local.
//!
//! `do_common_optimization` grafts first and runs `do_algebraic` after it
//! in the same round (`do_tree_grafting`, then `do_rebalance_tree`, then
//! `do_algebraic`, glsl_parser_extras.cpp:2601-2605), with no constant
//! folding after it. So in `float t = x * 2.0; y = t * 0.5;` the product
//! `do_algebraic` sees is `(x * 2.0) * 0.5`, and `reassociate_constant`
//! (opt_algebraic.cpp:175-216, :266-283) swaps the outer constant with the
//! inner product's other operand (`reassociate_operands`, :148-166):
//! `(0.5 * 2.0) * x`. glsl_to_nir then reads 0.5, 2.0, then `x`.
//!
//! `glsl::passes_nir` swaps inside the IR's trees, where a local's read
//! ends the walk (the IR keeps the local). Here, after [`grafts`] decided
//! which locals GLSL grafts, the walk goes on into a grafted local's
//! right-hand side, and a swap it finds there is made on a copy of the
//! instructions, which the rest of the translation reads.
//!
//! Built: the operand the swap moves up is a variable's read (glsl_to_nir
//! reads it where it visits it: alu.rs `reread` moves it behind the
//! constants). Refused by name: any other operand, a swap across a change
//! of width, and a tree where `glsl::passes_nir` swapped beside a grafted
//! local (GLSL walks the grafted tree first: the order of the two walks
//! is not modelled).
//!
//! [`grafts`]: super::glsl_ir::grafts

use super::super::glsl_const::K;
use super::*;

/// A tree node's operation as GLSL's: an `fadd` or `fmul`, or a sum or
/// product of ints, the front end recorded `Plain` (glsl.rs
/// `Tree::reassoc_op` for the shader NIR's entry).
fn tree_op(instrs: &[Op], m: &Module<'_>, v: ValueId) -> Option<AluOp> {
    match instrs.get(v.0 as usize)? {
        Op::Alu(a @ (AluOp::Fadd | AluOp::Fmul | AluOp::Iadd | AluOp::Imul), _)
            if m.origin_of(v) == Some(Origin::Plain) =>
        {
            Some(*a)
        }
        _ => None,
    }
}

fn literal(instrs: &[Op], v: ValueId) -> bool {
    matches!(instrs.get(v.0 as usize), Some(Op::ConstF32(_)))
}

/// `op` is an operation of ints: its tree has no class and no conversion in
/// it (Panfrost has no `int16`, glsl.rs `Tree::reassoc_op`), and its folds
/// are exact in any order.
fn of_ints(op: AluOp) -> bool {
    matches!(op, AluOp::Iadd | AluOp::Imul)
}

/// The operand `s` of a node of `w` lanes is read whole, lane for lane.
fn direct(m: &Module<'_>, w: u8, s: Src) -> bool {
    width(m, s.val) == w && (0..w as usize).all(|i| s.swizzle[i] as usize == i)
}

/// Where the walk of `reassociate_constant` swaps: the node `ir2` and the
/// index of its operand that is no constant; whether it went through a
/// grafted local's right-hand side.
struct Swap {
    ir2: ValueId,
    k2: usize,
    crossed: bool,
}

struct Walk<'m, 'x> {
    m: &'m Module<'x>,
    instrs: &'m [Op],
    uses: &'m [u16],
    chain: &'m [Chain],
    konst: &'m [super::super::glsl_const::K],
}

impl Walk<'_, '_> {
    /// The constant expression `v` that is no literal: GLSL takes any
    /// (`constant_expression_value`, opt_algebraic.cpp:256-262).
    fn hidden_constant(&self, v: ValueId) -> bool {
        self.konst.get(v.0 as usize).is_some_and(|k| k.is_const()) && !literal(self.instrs, v)
    }

    /// What the walk of `op` takes for a constant: a literal; of ints any
    /// constant expression, as GLSL does (NIR's fold of it is GLSL's value
    /// bit for bit), the operation of two constants a swap made among them.
    /// A float constant that is no literal is [`Walk::hidden_constant`]'s.
    fn constant(&self, op: AluOp, v: ValueId) -> bool {
        self.constant_at(op, v, 0)
    }

    fn constant_at(&self, op: AluOp, v: ValueId, depth: usize) -> bool {
        if !of_ints(op) {
            return literal(self.instrs, v);
        }
        self.konst.get(v.0 as usize).is_some_and(|k| k.is_const())
            || matches!(self.instrs.get(v.0 as usize), Some(Op::Alu(AluOp::Iadd | AluOp::Imul, s))
                if depth < 64 && s[..2].iter().all(|x| self.constant_at(op, x.val, depth + 1)))
    }

    /// The node GLSL's tree has at the operand `s` of a node of `w` lanes
    /// and of class `class` (none in a tree of ints): an operand
    /// expression, or a grafted local's right-hand side (with `true`).
    /// None where GLSL's tree has no expression there (a swizzle, a
    /// variable, a conversion between classes).
    fn node(&self, op: AluOp, s: Src, w: u8, class: Prec) -> Result<Option<(ValueId, bool)>, PassError> {
        let m = self.m;
        let i = s.val.0 as usize;
        let (v, crossed) = match self.chain[i] {
            Chain::GraftRead(st) => {
                let Some(&Op::StoreLocal { local, src, .. }) = m.instr(IrInstr(st)) else { return Ok(None) };
                /* a swizzle of the read or of the stored value is no
                 * expression (`as_expression`, :179-180); a conversion of
                 * the store or of the read (lower_precision.cpp:1160-1191,
                 * :1226-1260) is another operation */
                if !direct(m, w, s) || !direct(m, w, src) {
                    return Ok(None);
                }
                let storage = m.local_prec_of(local);
                if !of_ints(op) && (storage != class || m.prec_of(src.val) != class) {
                    return Ok(None);
                }
                (src.val, true)
            }
            _ => {
                if self.uses[i] != 1 || !matches!(self.instrs[i], Op::Alu(..)) {
                    return Ok(None);
                }
                if !direct(m, w, s) {
                    /* a swizzle in GLSL's tree (a lane or lanes of a wider
                     * or as wide a value: `(a + b).z`), which is no
                     * expression (`as_expression`, :179-180): the walk ends
                     * there. A scalar GLSL reads whole into a vector
                     * operation is GLSL's own operand, whose width
                     * `update_type` (:140-147) changes */
                    if width(m, s.val) != 1 {
                        return Ok(None);
                    }
                    return Err(shape(
                        "a constant GLSL's reassociate_constant moves across a change of width beside a grafted \
                         local (not built)",
                    ));
                }
                (s.val, false)
            }
        };
        Ok(Some((v, crossed)))
    }

    /// `reassociate_constant(ir1, const_index, constant, ir2)` (:175-216)
    /// of the node of operation `op` and class `class` at `s`.
    fn walk(
        &self,
        op: AluOp,
        class: Prec,
        w: u8,
        s: Src,
        crossed: bool,
        depth: usize,
    ) -> Result<Option<Swap>, PassError> {
        if depth > 64 {
            return Ok(None);
        }
        let Some((ir2, through)) = self.node(op, s, w, class)? else { return Ok(None) };
        let crossed = crossed || through;
        if tree_op(self.instrs, self.m, ir2) != Some(op) {
            return Ok(None);
        }
        match self.m.prec_of(ir2) {
            _ if of_ints(op) => {}
            p if p == class => {}
            Prec::High | Prec::Medium => return Ok(None),
            _ => return Err(shape("a constant's walk across a grafted local into a value of no known class")),
        }
        let Op::Alu(_, s2) = self.instrs[ir2.0 as usize] else { return Ok(None) };
        if crossed && !of_ints(op) && (self.hidden_constant(s2[0].val) || self.hidden_constant(s2[1].val)) {
            return Err(shape(
                "a constant expression that is no literal in a grafted local's sum or product (GLSL's \
                 reassociate_constant moves it; not built)",
            ));
        }
        match [self.constant(op, s2[0].val), self.constant(op, s2[1].val)] {
            [true, true] => Ok(None),
            [true, false] => Ok(Some(Swap { ir2, k2: 1, crossed })),
            [false, true] => Ok(Some(Swap { ir2, k2: 0, crossed })),
            [false, false] => {
                if let Some(x) = self.walk(op, class, w, s2[0], crossed, depth + 1)? {
                    return Ok(Some(x));
                }
                self.walk(op, class, w, s2[1], crossed, depth + 1)
            }
        }
    }

    /// Whether, in the tree of operation `op` at `v` (operand expressions
    /// down from it), a grafted local's right-hand side holds a node the
    /// walk would swap at.
    fn swap_in_graft_below(&self, op: AluOp, v: ValueId, depth: usize) -> Result<bool, PassError> {
        let Some(&Op::Alu(_, s)) = self.instrs.get(v.0 as usize) else { return Ok(false) };
        if depth > 64 || tree_op(self.instrs, self.m, v) != Some(op) {
            return Ok(false);
        }
        let (class, w) = (self.m.prec_of(v), width(self.m, v));
        for x in &s[..2] {
            let found = match self.chain[x.val.0 as usize] {
                Chain::GraftRead(_) => {
                    matches!(self.walk(op, class, w, *x, false, depth + 1)?, Some(Swap { crossed: true, .. }))
                }
                _ => self.uses[x.val.0 as usize] == 1 && self.swap_in_graft_below(op, x.val, depth + 1)?,
            };
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The instructions with GLSL's swaps across grafted locals made, or None
/// when there is none; `chain` gives the operand each swap moves up its
/// own place ([`Chain::No`]).
/// An integer sum or product GLSL's `reassociate_constant` changes
/// (opt_algebraic.cpp:175-216, :265-284 take any type): a constant
/// operand and the other operand a tree of the same operation, read once
/// or a grafted local's right-hand side, with a constant in it
/// (`(int(l) * 1) * k` is `(k * 1) * int(l)`). `glsl::passes_nir` makes
/// that swap inside the IR's trees (`Tree::reassoc_op`) and
/// [`across_grafts`] the one into a grafted local's (a variable's read
/// moved up), before this runs (`k` is of the instructions they left): what
/// is left is a tree neither moves, an expression moved up across a
/// grafted local or a constant past a swizzle, refused by
/// name, but for a tree of identities round one leaf, which comes out alike
/// ([`identities_of_one_leaf`]).
pub(super) fn integer_trees(m: &Module<'_>, uses: &[u16], chain: &[Chain], k: &[K]) -> Result<(), PassError> {
    let konst = |v: ValueId| k.get(v.0 as usize).is_some_and(|x| x.is_const());
    /* the node of the same operation `a` at the operand `x` */
    let node = |x: ValueId, a: AluOp| -> Option<ValueId> {
        let v = match chain.get(x.0 as usize) {
            Some(&Chain::GraftRead(st)) => match m.instr(IrInstr(st)) {
                Some(&Op::StoreLocal { src, .. }) => src.val,
                _ => return None,
            },
            _ if uses.get(x.0 as usize) == Some(&1) => x,
            _ => return None,
        };
        match m.def(v) {
            Some(&Op::Alu(b, _)) if b == a && m.origin_of(v) == Some(Origin::Plain) => Some(v),
            _ => None,
        }
    };
    'root: for (i, op) in m.instrs.iter().enumerate() {
        let Op::Alu(a @ (AluOp::Iadd | AluOp::Imul), s) = *op else { continue };
        if m.origin_of(ValueId(i as u32)) != Some(Origin::Plain) {
            continue;
        }
        for at in 0..2 {
            if !konst(s[at].val) || konst(s[1 - at].val) {
                continue;
            }
            /* a constant down the other operand's tree of `a` */
            let mut stack = [ValueId(0); 16];
            let mut sp = 0;
            if let Some(n) = node(s[1 - at].val, a) {
                stack[0] = n;
                sp = 1;
            }
            while sp > 0 {
                sp -= 1;
                let Some(&Op::Alu(_, t)) = m.def(stack[sp]) else { continue };
                for x in &t[..2] {
                    if konst(x.val) {
                        if identities_of_one_leaf(m, a, ValueId(i as u32), &node, k) {
                            continue 'root;
                        }
                        return Err(shape(
                            "an integer sum or product GLSL's reassociate_constant reorders (across a grafted local \
                             or a swizzle; not built)",
                        ));
                    }
                    if let Some(n) = node(x.val, a) {
                        if sp < stack.len() {
                            stack[sp] = n;
                            sp += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether the tree of operation `a` (`iadd` or `imul`) at `root`, over
/// `node` (an operand of the same operation read once or a grafted
/// local's right-hand side), has one operand that is no constant and
/// every other one the operation's identity (0, 1) in each lane it is read
/// in, each node and the leaf of the root's width. Then GLSL's swaps (`reassociate_constant`) and the
/// IR's tree give glsl_to_nir the same leaf among identities, and
/// nir_opt_constant_folding and nir_opt_algebraic (`iadd a 0`, `imul a 1`)
/// leave that leaf alone in both: the swap moves nothing Mesa keeps
/// (`int q = int(n) * i * r; int p = q * 1;` with `i`, `r` 1,
/// deqp_snso_cond_v88). A width that changes is GLSL's `update_type`,
/// not built here.
fn identities_of_one_leaf(
    m: &Module<'_>,
    a: AluOp,
    root: ValueId,
    node: &dyn Fn(ValueId, AluOp) -> Option<ValueId>,
    k: &[K],
) -> bool {
    let unit: u32 = if a == AluOp::Imul { 1 } else { 0 };
    let w = width(m, root);
    let mut stack = [ValueId(0); 16];
    stack[0] = root;
    let mut sp = 1;
    let mut leaves = 0;
    while sp > 0 {
        sp -= 1;
        let v = stack[sp];
        let Some(&Op::Alu(_, t)) = m.def(v) else { return false };
        if width(m, v) != w {
            return false;
        }
        for x in &t[..2] {
            match k.get(x.val.0 as usize) {
                /* a constant is read through its swizzle in the root's
                 * lanes: a literal the module shares between values of
                 * other widths (`ConstI32([1, 1, 1, 1])` read in one lane)
                 * is GLSL's scalar there */
                Some(&K::Yes(b)) => {
                    if (0..w as usize).any(|j| b[x.swizzle[j] as usize & 3] != unit) {
                        return false;
                    }
                }
                Some(&K::Refused(_)) => return false,
                _ if width(m, x.val) != w => return false,
                _ => match node(x.val, a) {
                    Some(n) if sp < stack.len() => {
                        stack[sp] = n;
                        sp += 1;
                    }
                    Some(_) => return false,
                    None => leaves += 1,
                },
            }
        }
    }
    leaves == 1
}

pub(super) fn across_grafts<'a>(
    m: &Module<'a>,
    uses: &[u16],
    chain: &mut [Chain],
    arena: &Arena<'a>,
) -> Result<Option<&'a [Op]>, PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let any_graft = chain.iter().any(|c| matches!(c, Chain::GraftRead(_)));
    if !any_graft {
        return Ok(None);
    }
    let konst = super::super::glsl_const::evaluate(m, arena)?;
    /* `glsl::passes_nir` swapped inside a tree where GLSL may have walked a
     * grafted right-hand side first: its swap leaves an operation of two
     * literals */
    {
        let w = Walk { m, instrs: m.instrs, uses, chain, konst };
        for i in 0..m.instrs.len() {
            let v = ValueId(i as u32);
            let Some(op) = tree_op(m.instrs, m, v) else { continue };
            let Op::Alu(_, s) = m.instrs[i] else { continue };
            if !(w.constant(op, s[0].val) && w.constant(op, s[1].val)) {
                continue;
            }
            /* the top of the operation's tree */
            let mut top = v;
            for _ in 0..m.instrs.len() {
                let up = (0..m.instrs.len()).find(|&k| {
                    matches!(m.instrs[k], Op::Alu(_, t) if t[..2].iter().any(|x| x.val == top))
                        && uses[top.0 as usize] == 1
                        && tree_op(m.instrs, m, ValueId(k as u32)) == Some(op)
                });
                match up {
                    Some(k) => top = ValueId(k as u32),
                    None => break,
                }
            }
            if w.swap_in_graft_below(op, top, 0)? {
                return Err(shape(
                    "a constant GLSL's reassociate_constant moves inside a tree with a grafted local's sum or \
                     product (GLSL walks the grafted tree first; not built)",
                ));
            }
        }
    }
    let instrs = arena.alloc_copy(m.instrs).map_err(oom)?;
    let mut changed = false;
    for i in 0..instrs.len() {
        let ir1 = ValueId(i as u32);
        let Some(op) = tree_op(instrs, m, ir1) else { continue };
        let Op::Alu(a1, mut s1) = instrs[i] else { continue };
        let walk = Walk { m, instrs, uses, chain, konst };
        let at = match [walk.constant(op, s1[0].val), walk.constant(op, s1[1].val)] {
            [true, false] => 0,
            [false, true] => 1,
            _ => continue,
        };
        let class = m.prec_of(ir1);
        if !of_ints(op) && !matches!(class, Prec::High | Prec::Medium) {
            continue;
        }
        let w = width(m, ir1);
        let found = walk.walk(op, class, w, s1[1 - at], false, 0)?;
        let Some(Swap { ir2, k2, crossed: true }) = found else { continue };
        let Op::Alu(a2, mut s2) = instrs[ir2.0 as usize] else { continue };
        /* reassociate_operands(ir1, const_index, ir2, op2) */
        core::mem::swap(&mut s1[at], &mut s2[k2]);
        /* `update_type(ir2)` (:140-147): a vector `ir2` of two constants
         * each read in one lane is a scalar in GLSL (glsl.rs refuses the
         * same) */
        let w2 = width(m, ir2);
        let scalar = |s: Src| (0..w2 as usize).all(|i| s.swizzle[i] == s.swizzle[0]);
        if w2 > 1 && scalar(s2[0]) && scalar(s2[1]) {
            return Err(shape(
                "a constant GLSL's reassociate_constant moves across a grafted local into a vector operation \
                 that becomes a scalar (update_type; not built)",
            ));
        }
        let x = s1[at].val;
        /* the operand moved up: a variable's read, made at its own place
         * and read where glsl_to_nir visits it (alu.rs `reread`) */
        let read =
            matches!(m.def(x), Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. }));
        if !read || uses[x.0 as usize] != 1 || !matches!(chain[x.0 as usize], Chain::Graft(_)) {
            /* [`integer_trees`] takes or refuses it */
            if of_ints(op) {
                continue;
            }
            return Err(shape(
                "a constant GLSL's reassociate_constant moves across a grafted local past an operand that is no \
                 variable's read (not built)",
            ));
        }
        chain[x.0 as usize] = Chain::No;
        s1[2] = s1[1];
        s2[2] = s2[1];
        instrs[i] = Op::Alu(a1, s1);
        instrs[ir2.0 as usize] = Op::Alu(a2, s2);
        changed = true;
    }
    Ok(changed.then_some(&*instrs))
}
