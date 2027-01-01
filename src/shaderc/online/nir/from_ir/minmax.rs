// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL's `do_minmax_prune` (opt_minmax.cpp) and the saturates of its
//! `do_algebraic` (opt_algebraic.cpp:286-356), which the front end's IR does
//! not have: `do_common_optimization` runs them in this order after the tree
//! grafting (glsl_parser_extras.cpp:2602-2605).
//!
//! A tree of mins and maxes (a `clamp` is two, builtins/clamp.rs) is read
//! as GLSL has it ([`Trees::operand`]), pruned ([`Trees::prune`]), made
//! into saturates ([`Trees::algebraic`]), and what becomes of each of its
//! operations is kept by value ([`Forms`]): the walk (alu.rs, clamp.rs)
//! makes it so. An operand no operation reads any more is not made.
//!
//! - A lowered min or max reads its constants through `f2fmp`
//!   (precision.rs `param_src`), no constant to these passes (Mesa's print
//!   of a mediump `min(max(v, 0.0), 1.0)`: `fmax` and `fmin`): no part of
//!   a tree.
//! - A NaN: `compare_components` takes it for equal, and the passes keep
//!   the operands' order, so nothing here asks for one.
//! - One saturate rule is not Mesa's, on purpose (issue #37091). 26.2.1 makes
//!   `min(max(x, 0.0), b)` a saturate of `min(x, b)` when every lane of `b`
//!   is below 1.0, and a lane of -1.0 then gives 0.0, where GLSL gives -1.0;
//!   and `max(min(x, 1.0), b)` one of `max(x, b)` when every lane is above
//!   0.0, and a lane of 2.0 gives 1.0. Here such a tree keeps its min and its
//!   max. Our words for it are in testdata/v7/saturate_ours.
//! - An assignment to an invariant variable is skipped (opt_algebraic.cpp
//!   :79-90), and `propagate_invariance` makes the variables an invariant
//!   one reads invariant: a stage with an invariant output is outside the
//!   class ([`super::scope::owns`]).
//!
//! - A tree whose vector operation is left with floats alone
//!   (`max(clamp(vec2(0.0), w.x, h.x), vec2(0.5))`): Mesa 26.2.1 has no
//!   words for it, it stops at the operation's type (ir_validate.cpp:781).
//!   The tree is made as the source has it, nothing dropped.
//!
//! Refused: a tree that becomes a constant a sum, a product or a built-in
//! reads ([`CONSTANT`]); a reduction of three or more operations
//! `do_rebalance_tree` turns round ([`REBALANCED`]).

use super::super::builtins::clamp::{Form, Keep};
use super::super::builtins::Body;
use super::{int_bool, shape, width, Call, Chain};
use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::builtin_call::builtin_name;
use crate::shaderc::online::ir::{AluOp, InstrId as IrInstr, Module, Op, Origin, Prec, Splat, Src, ValueId};
use crate::shaderc::online::nir::PassError;

use super::super::super::MaliError;
use super::by_value::ByValue;

const CONSTANT: &str = "a min or max that GLSL's do_minmax_prune leaves a constant (not built)";
const REBALANCED: &str =
    "a tree of three or more mins or maxes of one kind (GLSL's do_rebalance_tree may turn it round; not built)";
const DROPPED: &str = "an operand GLSL's do_minmax_prune drops that holds a statement of its own (not built)";
const SHARED: &str = "a min or max with constants whose operand is read elsewhere too";

/// The most operations and operands of one tree.
const MOST: usize = 96;

/// What becomes of a value of a tree.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Forms {
    /// Not made: no operation reads it any more.
    Gone,
    /// A `min` or `max`.
    One(Form),
    /// A `clamp`: its `max` and its `min`.
    Two(Form, Form),
    /// A `min` or `max` of a vector whose operand left, this one, is a
    /// float: read by an operation of the tree as a float, and by all else,
    /// the tree's `root`, through the swizzle `swizzle_if_required` makes.
    Lane { of: u8, root: bool },
}

/// How two constants compare over their lanes (`compare_components_result`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Less,
    LessOrEqual,
    Equal,
    GreaterOrEqual,
    Greater,
    Mixed,
}

/// How a tree's constants compare: its operations' type.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Float,
    Int,
    Uint,
}

type Lanes = [u32; 4];

/// A limit: its lanes, or None where `combine_constant` made it of a vector
/// constant and one of equal lanes. That may be a float, whose other lanes
/// the function reads past its value (`b->value.f[i]`, :193), and the IR
/// does not say: no operand is dropped by it.
type Limit = Option<Lanes>;

/// The limits of a value (`minmax_range`).
#[derive(Clone, Copy, Default)]
struct Range {
    low: Option<Limit>,
    high: Option<Limit>,
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Leaf,
    Konst(Lanes),
    /// A `min` (or a `max`) of the nodes `of`.
    Op {
        min: bool,
        of: [u8; 2],
    },
}

#[derive(Clone, Copy)]
struct Node {
    is: Is,
    /// Its lanes, as the operation above it reads them.
    lanes: u8,
    /// The value the operation above reads: its own, or the read of the
    /// local it is grafted into. The `max` of a clamp has none of its own.
    read: Option<ValueId>,
    /// The operation's value, a clamp's for both of its own.
    at: ValueId,
    form: Form,
}

/// The trees of one stage.
struct Trees<'t, 'm> {
    m: &'t Module<'m>,
    uses: &'t [u16],
    chain: &'t [Chain],
    calls: &'t [Call],
    nodes: [Node; MOST],
    n: usize,
    kind: Kind,
    /// Lanes of the root: what the constants are compared over.
    comps: usize,
    shared: bool,
}

/// Plan every tree of the module ([`Forms`]).
pub(super) fn trees<'a>(
    m: &Module<'_>,
    uses: &[u16],
    chain: &[Chain],
    calls: &[Call],
    out: &mut ByValue<'a, Forms>,
    arena: &Arena<'a>,
) -> Result<(), PassError> {
    let leaf = Node { is: Is::Leaf, lanes: 1, read: None, at: ValueId(0), form: Form::MADE };
    let mut t = Trees { m, uses, chain, calls, nodes: [leaf; MOST], n: 0, kind: Kind::Float, comps: 1, shared: false };
    if !(0..m.instrs.len()).any(|i| t.operation(ValueId(i as u32)).is_some()) {
        return Ok(());
    }
    let inner = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    /* a value's reader comes after it: the root of a tree first */
    for i in (0..m.instrs.len()).rev() {
        let v = ValueId(i as u32);
        if inner[i] {
            continue;
        }
        let Some((_, kind)) = t.operation(v) else { continue };
        (t.n, t.kind, t.comps, t.shared) = (0, kind, usize::from(width(m, v).clamp(1, 4)), false);
        let root = t.operation_at(v, Some(v))?;
        for x in &t.nodes[..t.n] {
            if matches!(x.is, Is::Op { .. }) {
                inner[x.at.0 as usize] = true;
            }
        }
        t.tree(root, out, arena)?;
    }
    // SAFETY: made here, and nothing refers to it.
    unsafe { arena.give_back(inner) };
    Ok(())
}

fn oom<E>(_: E) -> PassError {
    PassError::Mali(MaliError::OutOfScratch)
}

/// The local's grafted right-hand side at its read `v`: the store's source
/// ([`Chain::GraftRead`]; inside a built-in's argument the read is a
/// [`Chain::Arg`], and its store says it).
fn grafted(m: &Module<'_>, chain: &[Chain], v: ValueId) -> Option<Src> {
    let Some(&Op::LoadLocal { local, index: None, .. }) = m.def(v) else { return None };
    let store = match chain[v.0 as usize] {
        Chain::GraftRead(s) => m.instr(IrInstr(s)),
        Chain::DeferGraft { graft, .. } => m.instr(IrInstr(graft.get())),
        Chain::Arg { .. } => m.instrs.iter().enumerate().find_map(|(s, op)| {
            let mine = matches!(op, Op::StoreLocal { local: l, .. } if *l == local);
            (mine && chain[s] == Chain::GraftStore).then_some(op)
        }),
        _ => None,
    };
    match store {
        Some(&Op::StoreLocal { src, .. }) if m.local_prec_of(local) != Prec::Medium => Some(src),
        _ => None,
    }
}

/// The lanes `s` reads are the value's first `w`, in order.
fn whole(m: &Module<'_>, s: Src, w: u8) -> bool {
    width(m, s.val).clamp(1, 4) == w
        && s.swizzle[..usize::from(w)].iter().enumerate().all(|(l, &c)| usize::from(c) == l)
}

impl Trees<'_, '_> {
    /// The value `v` is a GLSL `min` or `max`, or a `clamp`, that these
    /// passes read: whether it is a `min`, None for a `clamp`, and its type.
    fn operation(&self, v: ValueId) -> Option<(Option<bool>, Kind)> {
        let i = v.0 as usize;
        let Some(&Op::Alu(a, _)) = self.m.def(v) else { return None };
        let (min, kind) = match a {
            AluOp::Fmin | AluOp::Fmax => (a == AluOp::Fmin, Kind::Float),
            AluOp::Imin | AluOp::Imax => (a == AluOp::Imin, Kind::Int),
            AluOp::Umin | AluOp::Umax => (a == AluOp::Umin, Kind::Uint),
            _ => return None,
        };
        if self.chain[i] == Chain::Step || self.m.prec_of(v) == Prec::Medium {
            return None;
        }
        match self.calls.iter().find(|c| c.r == v.0) {
            Some(c) if matches!(c.body, Body::Clamp(_)) => return Some((None, kind)),
            Some(c) if c.body != Body::Opcode => return None,
            _ => {}
        }
        match self.m.origin_of(v) {
            Some(Origin::Builtin { id, .. }) if !matches!(builtin_name(id), Some("min" | "max")) => None,
            _ => Some((Some(min), kind)),
        }
    }

    fn push(&mut self, node: Node) -> Result<u8, PassError> {
        if self.n == MOST {
            return Err(shape("a tree of mins and maxes of more than 96 operands"));
        }
        self.nodes[self.n] = node;
        self.n += 1;
        Ok(self.n as u8 - 1)
    }

    /// The node of the operation `v`, read by `read`, and those below it.
    fn operation_at(&mut self, v: ValueId, read: Option<ValueId>) -> Result<u8, PassError> {
        let m = self.m;
        let lanes = width(m, v).clamp(1, 4);
        let made = |is, read| Node { is, lanes, read, at: v, form: Form::MADE };
        let op = |min, a, b| Is::Op { min, of: [a, b] };
        match self.operation(v) {
            Some((None, _)) => {
                let c = *self.calls.iter().find(|c| c.r == v.0).ok_or(shape("a clamp"))?;
                let mut of = [0; 3];
                for (k, &s) in m.origin_args_of(c.args).iter().enumerate().take(3) {
                    of[k] = self.operand(s, lanes, c.widths[k] == 1)?;
                }
                let max = self.push(made(op(false, of[0], of[1]), None))?;
                self.push(made(op(true, max, of[2]), read))
            }
            Some((Some(min), _)) => {
                let Some(&Op::Alu(_, s)) = m.def(v) else { return Err(shape("a min or max")) };
                let mut of = [0; 2];
                for (k, s) in s[..2].iter().enumerate() {
                    let one = lanes == 1 || m.splat_of(s.val) == Some(Splat::Scalar);
                    of[k] = self.operand(*s, lanes, one)?;
                }
                self.push(made(op(min, of[0], of[1]), read))
            }
            None => Err(shape("a min or max")),
        }
    }

    /// The operand `s` of an operation of `lanes` lanes, `one` when it is
    /// a float. An operation read through a swizzle or a constructor is an
    /// `ir_swizzle`, not an `ir_expression`: a leaf.
    fn operand(&mut self, s: Src, lanes: u8, one: bool) -> Result<u8, PassError> {
        let m = self.m;
        let w = if one { 1 } else { lanes };
        let mut x = s;
        for _ in 0..=m.instrs.len() {
            let bits = match m.def(x.val) {
                Some(&Op::ConstF32(b)) => Some(b),
                Some(&Op::ConstI32(b)) => Some(b.map(|c| c as u32)),
                _ => None,
            };
            if let Some(b) = bits {
                let mut k = [0; 4];
                for (l, k) in k.iter_mut().enumerate() {
                    *k = b[usize::from(x.swizzle[if l < usize::from(w) { l } else { 0 }] & 3)];
                }
                return self.push(Node { is: Is::Konst(k), lanes: w, read: Some(s.val), at: x.val, form: Form::MADE });
            }
            if !whole(m, x, w) {
                break;
            }
            if self.operation(x.val).is_some_and(|o| o.1 == self.kind) {
                if self.uses[x.val.0 as usize] == 1 {
                    return self.operation_at(x.val, Some(s.val));
                }
                self.shared = true;
                break;
            }
            let plain = m.splat_of(x.val).and_then(Splat::chain_lanes).is_none() && m.prec_of(x.val) != Prec::Medium;
            match grafted(m, self.chain, x.val) {
                Some(g) if plain => x = g,
                _ => break,
            }
        }
        self.push(Node { is: Is::Leaf, lanes: w, read: Some(s.val), at: s.val, form: Form::MADE })
    }

    /// The node `i` is now: the operand left of an operation that lost one.
    fn left(&self, mut i: u8) -> u8 {
        loop {
            match (self.nodes[usize::from(i)].is, self.nodes[usize::from(i)].form) {
                (Is::Op { of, .. }, Form { keep: Keep::Operand(k), sat: false }) => i = of[usize::from(k)],
                _ => return i,
            }
        }
    }

    fn compare(&self, a: Lanes, b: Lanes) -> Order {
        let (mut less, mut greater, mut equal) = (false, false, false);
        for (&a, &b) in a.iter().zip(&b).take(self.comps) {
            let (l, g) = self.lane(a, b);
            less |= l;
            greater |= g;
            equal |= !l && !g;
        }
        match (less, greater, equal) {
            (true, true, _) => Order::Mixed,
            (true, _, true) => Order::LessOrEqual,
            (_, true, true) => Order::GreaterOrEqual,
            (_, _, true) => Order::Equal,
            (true, ..) => Order::Less,
            _ => Order::Greater,
        }
    }

    /// `a` is below `b`, and above it: neither for a NaN.
    fn lane(&self, a: u32, b: u32) -> (bool, bool) {
        match self.kind {
            Kind::Float => {
                let (a, b) = (f32::from_bits(a), f32::from_bits(b));
                (a < b, a > b)
            }
            Kind::Int => ((a as i32) < b as i32, a as i32 > b as i32),
            Kind::Uint => (a < b, a > b),
        }
    }

    /// `smaller_constant` (`min`) and `larger_constant` (:246-277), with
    /// `combine_constant` for two that are above each other in some lanes.
    fn meet(&self, min: bool, a: Limit, b: Limit) -> Limit {
        let (a, b) = (a?, b?);
        match self.compare(a, b) {
            Order::Mixed => {
                let even = |k: Lanes| k[..self.comps].iter().all(|&l| l == k[0]);
                if even(a) || even(b) {
                    return None;
                }
                let mut c = a;
                for (c, &b) in c.iter_mut().zip(&b) {
                    let (less, greater) = self.lane(b, *c);
                    if if min { less } else { greater } {
                        *c = b;
                    }
                }
                Some(c)
            }
            Order::Less | Order::LessOrEqual => Some(if min { a } else { b }),
            _ => Some(if min { b } else { a }),
        }
    }

    /// `get_range` with `combine_range` (:283-346).
    fn range(&self, i: u8) -> Range {
        match self.nodes[usize::from(i)].is {
            Is::Leaf => Range::default(),
            Is::Konst(k) => Range { low: Some(Some(k)), high: Some(Some(k)) },
            Is::Op { min, of } => {
                let (a, b) = (self.range(of[0]), self.range(of[1]));
                /* no limit is below every lower one and above every upper
                 * one */
                let one = |a: Option<Limit>, b: Option<Limit>, open: bool| match (a, b) {
                    (Some(a), Some(b)) => Some(self.meet(min, a, b)),
                    _ if open => None,
                    _ => a.or(b),
                };
                Range { low: one(a.low, b.low, min), high: one(a.high, b.high, !min) }
            }
        }
    }

    /// `prune_expression` (:356-487) of the operation `i` in `base`: the
    /// operand it loses is its form's.
    fn prune(&mut self, i: u8, base: Range) {
        let Is::Op { min, of } = self.nodes[usize::from(i)].is else { return };
        let limits = [self.range(of[0]), self.range(of[1])];
        for k in 0..2 {
            let (mine, other) = (limits[k], limits[1 - k]);
            use Order::{Equal, Greater, GreaterOrEqual, Less, LessOrEqual};
            let is = |a: Option<Limit>, b: Option<Limit>, of: &[Order]| match (a.flatten(), b.flatten()) {
                (Some(a), Some(b)) => of.contains(&self.compare(a, b)),
                _ => false,
            };
            let redundant = if min {
                is(mine.low, other.high, &[Equal, GreaterOrEqual, Greater])
                    || is(mine.low, base.high, &[GreaterOrEqual, Greater])
            } else {
                is(mine.high, other.low, &[Less, LessOrEqual, Equal]) || is(mine.high, base.low, &[Less, LessOrEqual])
            };
            if redundant {
                self.nodes[usize::from(i)].form.keep = Keep::Operand(1 - k as u8);
                return self.prune(of[1 - k], base);
            }
        }
        for k in 0..2 {
            let mut other = limits[1 - k];
            if min {
                other.low = None;
            } else {
                other.high = None;
            }
            /* `range_intersection` (:348-354) */
            let one = |min, a: Option<Limit>, b: Option<Limit>| match (a, b) {
                (Some(a), Some(b)) => Some(self.meet(min, a, b)),
                _ => a.or(b),
            };
            if matches!(self.nodes[usize::from(of[k])].is, Is::Op { .. }) {
                let base = Range { low: one(false, other.low, base.low), high: one(true, other.high, base.high) };
                self.prune(of[k], base);
            }
        }
    }

    /// The saturate rules (opt_algebraic.cpp:286-356), the operands of an
    /// operation before it (the visitor's `visit_leave`).
    fn algebraic(&mut self, i: u8) -> Result<(), PassError> {
        let i = self.left(i);
        let Is::Op { min, of } = self.nodes[usize::from(i)].is else { return Ok(()) };
        self.algebraic(of[0])?;
        self.algebraic(of[1])?;
        let comps = self.comps;
        let every = |k: Lanes, f: fn(f32) -> bool| k[..comps].iter().all(|&l| f(f32::from_bits(l)));
        for op in 0..2u8 {
            let inner = self.left(of[usize::from(op)]);
            let Is::Konst(outer) = self.nodes[usize::from(self.left(of[usize::from(1 - op)]))].is else { continue };
            let Node { is: Is::Op { min: other, of: x }, form: Form { sat: false, .. }, .. } =
                self.nodes[usize::from(inner)]
            else {
                continue;
            };
            if other == min {
                continue;
            }
            let konst = |t: &Self, k: u8| match t.nodes[usize::from(t.left(x[usize::from(k)]))].is {
                Is::Konst(k) => Some(k),
                _ => None,
            };
            for k in 0..2u8 {
                let Some(y) = konst(self, 1 - k) else { continue };
                let (zero, one) = (|l: f32| l == 0.0, |l: f32| l == 1.0);
                let (low, high) = if min { (y, outer) } else { (outer, y) };
                /* the bound that stays beside `x`: the outer operation's,
                 * the inner one's, or neither */
                let stays = if every(low, zero) && every(high, one) {
                    None
                } else if every(low, zero) && every(high, |l| l < 1.0) {
                    Some(min)
                } else if every(low, |l| l > 0.0) && every(high, one) {
                    Some(!min)
                } else {
                    continue;
                };
                /* not Mesa's (the file's comment): an outer bound that is
                 * out of the saturate's reach in a lane */
                let reached = if min { every(high, |l| l >= 0.0) } else { every(low, |l| l <= 1.0) };
                if stays == Some(true) && !reached {
                    return Ok(());
                }
                let order = |k| if k == 0 { Keep::Both } else { Keep::Swapped };
                let (mine, inside) = match stays {
                    None => (Keep::Operand(op), Keep::Operand(k)),
                    Some(true) => (order(op), Keep::Operand(k)),
                    Some(false) => (Keep::Operand(op), order(k)),
                };
                self.nodes[usize::from(inner)].form.keep = inside;
                self.nodes[usize::from(i)].form = Form { keep: mine, sat: true };
                return Ok(());
            }
        }
        Ok(())
    }

    /// The operations and the constants of the reduction at node `i`
    /// (opt_rebalance_tree.cpp `is_reduction`, :137-219): None for a tree of
    /// two kinds, of more than one constant, or with another expression in
    /// it. A leaf that may be one or not is taken for none.
    fn reduction(&self, i: u8, min: bool) -> Option<(usize, usize)> {
        let x = self.nodes[usize::from(self.left(i))];
        match x.is {
            Is::Op { min: other, of } if other == min => {
                let (a, b) = (self.reduction(of[0], min)?, self.reduction(of[1], min)?);
                (a.1 + b.1 <= 1).then_some((1 + a.0 + b.0, a.1 + b.1))
            }
            Is::Op { .. } => None,
            Is::Konst(_) => Some((0, 1)),
            Is::Leaf => match self.m.def(x.at) {
                Some(Op::Alu(..)) if self.operation(x.at).is_none() => None,
                _ => Some((0, 0)),
            },
        }
    }

    /// The tree at `root` through the passes, and its forms; none when a
    /// vector's operation is left with floats alone, or a saturate or a
    /// clamp with one.
    fn tree<'a>(&mut self, root: u8, out: &mut ByValue<'a, Forms>, arena: &Arena<'a>) -> Result<(), PassError> {
        let konsts = self.nodes[..self.n].iter().filter(|x| matches!(x.is, Is::Konst(_))).count();
        if konsts >= 2 {
            if self.shared {
                return Err(shape(SHARED));
            }
            self.prune(root, Range::default());
        }
        let mut read = [false; MOST];
        self.reach(root, &mut read);
        let clamps = (0..self.n).any(|i| read[i] && self.nodes[i].read.is_none());
        for i in (0..self.n).filter(|&i| read[i]) {
            let x = self.nodes[i];
            let Is::Op { min, of } = x.is else { continue };
            let konst = |k: u8| matches!(self.nodes[usize::from(self.left(of[usize::from(k)]))].is, Is::Konst(_));
            match self.nodes[i].form.keep {
                Keep::Both if konst(0) && konst(1) => return Err(shape(CONSTANT)),
                Keep::Operand(k) if i == usize::from(root) && konst(k) => self.constant_read(x.at)?,
                _ => {}
            }
            if (self.kind != Kind::Float || clamps) && self.reduction(i as u8, min).is_some_and(|n| n.0 >= 3) {
                return Err(shape(REBALANCED));
            }
        }
        if konsts < 2 {
            return Ok(());
        }
        if self.kind == Kind::Float {
            self.algebraic(root)?;
        }
        let mut read = [false; MOST];
        self.reach(root, &mut read);
        let mut lane = [false; MOST];
        for i in 0..self.n {
            let x = self.nodes[i];
            let (true, Is::Op { of, .. }) = (read[i], x.is) else { continue };
            let lanes = of.map(|k| self.nodes[usize::from(self.left(k))].lanes);
            lane[i] = match x.form.keep {
                Keep::Operand(k) => lanes[usize::from(k)] != x.lanes,
                _ if x.lanes > 1 && lanes == [1, 1] => return Ok(()),
                _ => false,
            };
            let clamp = matches!(self.operation(x.at), Some((None, _)));
            if lane[i] && (clamp || x.form.sat) {
                return Ok(());
            }
        }
        for i in (0..self.n).filter(|&i| !read[i]) {
            if let Some(v) = self.nodes[i].read {
                self.gone(v, out, arena, 0)?;
            }
        }
        for i in 0..self.n {
            let x = self.nodes[i];
            if !matches!(x.is, Is::Op { .. }) || out.get(x.at.0 as usize) == Some(Forms::Gone) {
                continue;
            }
            let forms = match (self.operation(x.at), x.read) {
                (Some((None, _)), None) => {
                    /* its `min` is the next node */
                    Forms::Two(x.form, self.nodes[i + 1].form)
                }
                (Some((None, _)), Some(_)) => continue,
                _ if x.form == Form::MADE => continue,
                _ if lane[i] => match x.form.keep {
                    Keep::Operand(of) => Forms::Lane { of, root: i == usize::from(root) },
                    _ => continue,
                },
                _ => Forms::One(x.form),
            };
            out.set(arena, x.at.0 as usize, forms).map_err(oom)?;
        }
        Ok(())
    }

    /// The tree at `v` is a constant now. A sum or a product that reads it
    /// is another tree to `do_rebalance_tree` and `do_algebraic`, which run
    /// after this, and so is a built-in's body: refused.
    fn constant_read(&self, v: ValueId) -> Result<(), PassError> {
        let reads = |op: &Op| {
            let mut r = false;
            op.for_each_src(|s| r |= s.val == v);
            r
        };
        let sum =
            |op: &Op| matches!(op, Op::Alu(AluOp::Fadd | AluOp::Fmul | AluOp::Ffma | AluOp::Iadd | AluOp::Imul, _));
        if matches!(self.chain[v.0 as usize], Chain::Arg { .. }) || self.m.instrs.iter().any(|op| sum(op) && reads(op))
        {
            return Err(shape(CONSTANT));
        }
        Ok(())
    }

    /// The nodes the tree at `i` still reads.
    fn reach(&self, i: u8, read: &mut [bool; MOST]) {
        read[usize::from(i)] = true;
        if let Node { is: Is::Op { of, .. }, form, .. } = self.nodes[usize::from(i)] {
            for k in 0..2 {
                if !matches!(form.keep, Keep::Operand(x) if x != k) {
                    self.reach(of[usize::from(k)], read);
                }
            }
        }
    }

    /// The value `v`, which no operation reads any more, and what it is
    /// made of are not made.
    fn gone<'a>(
        &self,
        v: ValueId,
        out: &mut ByValue<'a, Forms>,
        arena: &Arena<'a>,
        depth: u32,
    ) -> Result<(), PassError> {
        let m = self.m;
        let i = v.0 as usize;
        if int_bool::is_konst(m, v) {
            return Ok(());
        }
        let place = matches!(
            self.chain[i],
            Chain::No
                | Chain::Arg { .. }
                | Chain::Defer(_)
                | Chain::Graft(_)
                | Chain::GraftRead(_)
                | Chain::DeferGraft { .. }
        );
        if depth > 64 || !place || self.uses[i] > 1 || super::cf::select(m, v).is_some() {
            return Err(shape(DROPPED));
        }
        out.set(arena, i, Forms::Gone).map_err(oom)?;
        let call = self.calls.iter().find(|c| c.r == v.0);
        let srcs = match (m.def(v), call) {
            (_, Some(c)) if matches!(c.body, Body::Clamp(_) | Body::Opcode) => m.origin_args_of(c.args),
            (_, Some(_)) => return Err(shape(DROPPED)),
            (Some(Op::Alu(a, s)), _) => &s[..a.arity()],
            (Some(Op::LoadUniform { .. } | Op::LoadInput { .. }), _) => &[],
            (Some(Op::LoadLocal { index: None, .. }), _) => match grafted(m, self.chain, v) {
                Some(g) => return self.gone(g.val, out, arena, depth + 1),
                None => &[],
            },
            _ => return Err(shape(DROPPED)),
        };
        for s in srcs {
            self.gone(s.val, out, arena, depth + 1)?;
        }
        Ok(())
    }
}
