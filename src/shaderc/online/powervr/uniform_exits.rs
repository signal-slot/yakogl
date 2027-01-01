// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which loops every instance leaves at the same pass: the question
//! `unroll.rs` asks before it lets a loop's break flag drive the plain back
//! edge (`Trip::exit` with `divergent` false), under
//! [`Rules::KnownIndex`](super::unroll::Rules).
//!
//! It is not enough that the conditions around a `break` are made of uniform
//! values. After `if (v.x > 0.0) continue;` the rest of the pass runs only
//! where the `continue` was not taken, so a `break` there is missed by some
//! instances and a store there happens in some only: `i++` on one way and
//! `i += 2` on the other make `i` differ, though both values are uniform.
//!
//! The walk follows the program as it will run, every `if` with both arms
//! and a join, every `break` and `continue` a flag the rest of the pass is
//! guarded by:
//!
//! - a store makes its local uniform or not, as its value is (a store of
//!   part of a local, or of an array's element, can only make it not);
//! - past an `if` on a value that is not uniform, every local either arm
//!   stored is not uniform; inside an arm a local is what the arm stored,
//!   since both arms run in every instance (a loop is never in an arm run
//!   under the execution mask, `select::if_convert`);
//! - past an exit only some instances take, the rest of the pass is such an
//!   arm, and a `break` in it is one only some instances take;
//! - a loop's head holds what the way in and every pass agree on, and a loop
//!   left by some instances before others leaves nothing it stored uniform;
//! - a loop reached while some instances have a flag of a loop around it set
//!   is not uniform: its own flag is set under that guard too.

use crate::shaderc::online::arena::{AVec, Arena, ArenaError};
use crate::shaderc::online::ir::{self, AluOp, LocalId, Node, Op, ValueId};

/// Every loop of a module, and whether all its exits are uniform.
pub(super) struct LoopExits<'a>(AVec<'a, (ir::Range, bool)>);

impl LoopExits<'_> {
    pub(super) fn none() -> Self {
        LoopExits(AVec::new())
    }

    /// Does every instance leave the loop of this `body` at the same pass?
    pub(super) fn uniform(&self, body: ir::Range) -> bool {
        self.0.as_slice().iter().any(|(r, u)| *r == body && *u)
    }
}

/// Is what `op` computes the same in every instance, when `value` says so of
/// its sources and `local` of the local it reads? An input of any kind, a
/// look-up, a texture's size, a derivative and anything else not known here
/// are not.
pub(super) fn uniform_op(op: &Op, value: impl Fn(ValueId) -> bool, local: impl Fn(LocalId) -> bool) -> bool {
    match *op {
        Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) | Op::LoadUniform { .. } => true,
        Op::LoadUniformIdx { index, .. } => value(index.val),
        Op::Alu(AluOp::Fddx | AluOp::Fddy, _) => false,
        Op::Alu(o, a) => a[..o.arity()].iter().all(|s| value(s.val)),
        Op::LoadLocal { local: l, index, .. } => local(l) && index.is_none_or(|i| value(i.val)),
        _ => false,
    }
}

/// The exits of every loop of `m`.
pub(super) fn loop_exits<'a>(m: &ir::Module<'_>, a: &'a Arena<'a>) -> Result<LoopExits<'a>, ArenaError> {
    let mut w = Walk { m, a, vals: filled(a, m.instrs.len(), false)?, exits: AVec::new() };
    let mut env = filled(a, m.locals.len(), true)?;
    w.block(m.body, env.as_mut_slice(), false, &mut Pass::default())?;
    env.release(a);
    w.vals.release(a);
    Ok(LoopExits(w.exits))
}

fn filled<'a>(a: &'a Arena<'a>, n: usize, v: bool) -> Result<AVec<'a, bool>, ArenaError> {
    let mut x = AVec::with_capacity(a, n)?;
    for _ in 0..n {
        x.push(a, v)?;
    }
    Ok(x)
}

/// What is known of the innermost loop's pass.
#[derive(Clone, Copy, Default)]
struct Pass {
    /// Some instances have ended this pass, and others go on with it.
    split: bool,
    /// Some instances leave the loop at a pass where others do not, or came
    /// to it with a flag of a loop around it set.
    left: bool,
}

struct Walk<'m, 'a> {
    m: &'m ir::Module<'m>,
    a: &'a Arena<'a>,
    /// By value: is it uniform where it was computed last?
    vals: AVec<'a, bool>,
    exits: AVec<'a, (ir::Range, bool)>,
}

impl<'a> Walk<'_, 'a> {
    fn value(&self, v: ValueId) -> bool {
        self.vals.as_slice().get(v.0 as usize).copied().unwrap_or(false)
    }

    /// Walk `r` with the locals at `env`; `split` is set inside an `if` of
    /// this loop on a value that is not uniform.
    fn block(&mut self, r: ir::Range, env: &mut [bool], split: bool, pass: &mut Pass) -> Result<(), ArenaError> {
        for (i, n) in self.m.nodes_of(r).iter().enumerate() {
            match *n {
                Node::Instr(id) => self.instr(id, env),
                Node::If { cond, then_, else_ } => {
                    let same = self.value(cond.val);
                    let mut other = self.copy(env)?;
                    self.block(then_, other.as_mut_slice(), split || !same, pass)?;
                    self.block(else_, env, split || !same, pass)?;
                    both(env, other.as_slice());
                    other.release(self.a);
                    if !same {
                        self.forget(then_, env);
                        self.forget(else_, env);
                    }
                    if self.leaves(then_) || self.leaves(else_) {
                        /* The rest of this block, under the flags. */
                        let split_here = pass.split;
                        let rest = ir::Range { first: r.first + i as u32 + 1, len: r.len - i as u32 - 1 };
                        let before = self.copy(env)?;
                        self.block(rest, env, split, pass)?;
                        both(env, before.as_slice());
                        before.release(self.a);
                        if split_here {
                            self.forget(rest, env);
                        }
                        return Ok(());
                    }
                }
                Node::Loop { body, .. } => self.loop_(body, env, *pass)?,
                Node::Break | Node::Continue | Node::Return => {
                    let some = split || pass.split;
                    pass.split = some;
                    pass.left |= some && !matches!(n, Node::Continue);
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// A loop, to the fixpoint of what its head holds. `env` only loses
    /// uniform locals from one pass to the next, so this ends; the answer
    /// kept is the last, which a loop around it can only make less uniform.
    fn loop_(&mut self, body: ir::Range, env: &mut [bool], outer: Pass) -> Result<(), ArenaError> {
        let mut left = outer.split || outer.left;
        loop {
            let mut end = self.copy(env)?;
            let mut pass = Pass { split: false, left };
            self.block(body, end.as_mut_slice(), false, &mut pass)?;
            if pass.left {
                self.forget(body, end.as_mut_slice());
            }
            let changed = both(env, end.as_slice()) || pass.left != left;
            left = pass.left;
            end.release(self.a);
            if !changed {
                break;
            }
        }
        match self.exits.as_mut_slice().iter_mut().find(|(r, _)| *r == body) {
            Some((_, u)) => *u &= !left,
            None => self.exits.push(self.a, (body, !left))?,
        }
        Ok(())
    }

    fn instr(&mut self, id: ir::InstrId, env: &mut [bool]) {
        let Some(op) = self.m.instr(id) else { return };
        if let Op::StoreLocal { local, index, src, write_mask } = *op {
            let same = self.value(src.val) && index.is_none_or(|i| self.value(i.val));
            let whole = index.is_none()
                && self.m.locals.get(local.0 as usize).is_some_and(|l| {
                    let all = (1u32 << l.ty.comps) - 1;
                    l.array_len <= 1 && u32::from(write_mask) & all == all
                });
            if let Some(e) = env.get_mut(local.0 as usize) {
                *e = same && (whole || *e);
            }
            return;
        }
        let same = uniform_op(op, |v| self.value(v), |l| env.get(l.0 as usize).copied().unwrap_or(false));
        if let Some(v) = self.vals.as_mut_slice().get_mut(id.0 as usize) {
            *v = same;
        }
    }

    /// Every local `r` stores, anywhere inside it, is not uniform.
    fn forget(&self, r: ir::Range, env: &mut [bool]) {
        for n in self.m.nodes_of(r) {
            match *n {
                Node::Instr(id) => {
                    if let Some(Op::StoreLocal { local, .. }) = self.m.instr(id) {
                        if let Some(e) = env.get_mut(local.0 as usize) {
                            *e = false;
                        }
                    }
                }
                Node::If { then_, else_, .. } => {
                    self.forget(then_, env);
                    self.forget(else_, env);
                }
                Node::Loop { body, .. } => self.forget(body, env),
                _ => {}
            }
        }
    }

    /// Does `r` hold a way out of the pass it is in?
    fn leaves(&self, r: ir::Range) -> bool {
        self.m.nodes_of(r).iter().any(|n| match *n {
            Node::Break | Node::Continue | Node::Return => true,
            Node::If { then_, else_, .. } => self.leaves(then_) || self.leaves(else_),
            _ => false,
        })
    }

    fn copy(&self, env: &[bool]) -> Result<AVec<'a, bool>, ArenaError> {
        let mut v = AVec::with_capacity(self.a, env.len())?;
        v.extend_from_slice(self.a, env)?;
        Ok(v)
    }
}

/// Keep in `x` only what `y` holds too; whether that took anything away.
fn both(x: &mut [bool], y: &[bool]) -> bool {
    let mut changed = false;
    for (x, y) in x.iter_mut().zip(y) {
        changed |= *x && !*y;
        *x &= *y;
    }
    changed
}
