// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `iand` tree Mesa's `nir_opt_algebraic` leaves of a product of
//! compare results (dEQP's `v *= compare_mat4(..)` chains), as a model of
//! the pass's worklist (nir_search.c `nir_algebraic_impl`, Mesa 26.2.1):
//! every ALU instruction is visited last first; a replacement goes before
//! the instruction it replaces; the users of its root are visited again, at
//! the end of the list, when their automaton state changed
//! ([`Model::state_of`]); the new instructions themselves wait for the
//! next run. Between two runs stand `nir_opt_constant_folding`,
//! `nir_opt_dce` and `nir_opt_cse` ([`Model::fold`], [`Model::dce`]). The
//! rules are the few nir_opt_algebraic.py has for these products:
//!
//! * `fmul(a, 1.0)` is `fcanonicalize(a)` (:292), and an `fcanonicalize` of
//!   a 16-bit value goes (:161);
//! * `fmul(b2f(a), b2f(b))` is `b2f(iand(a, b))` (:1679), and `fmul(b2f(a),
//!   b)` is `bcsel(a, fcanonicalize(b), 0.0)` (:1695);
//! * `bcsel(a, b2f(b), 0.0)` is `b2f(bcsel(a, b, false))` (:926),
//!   `bcsel(a, b, false)` is `iand(a, b)` (:980), `bcsel(a, 1.0, 0.0)` is
//!   `b2f(a)` (:2067), and `bcsel(a, bcsel(b, c, d), d)` of a select used
//!   once is `bcsel(iand(a, b), c, d)` (:2486), `d` one value: not a 0.0
//!   made in the same run, which is its own constant until the CSE;
//! * `iand(flt(a, c), flt(b, c))`, the first used once, is `flt(fmax(a, b),
//!   c)` (:1163).
//!
//! With boolean leaves ([`Model::bool_leaf`], [`Model::zero_leaf`]; the
//! chains of docs/notes/mali-intvalvs-lowering.md, IVS2 and IVS3) the
//! selects of booleans (:927-:929, :971, :978-:983, :2068, :2487-:2489),
//! De Morgan (:1783, :1784) and `iand(ieq(a, 0), ieq(b, 0))` =
//! `ieq(umax(a, b), 0)` (:1383) apply too; the rules stand at their
//! `rewrite` arms.
//!
//! A statement chain starts at `fmul(f2fmp(1.0), ..)`, whose 1.0 is a
//! constant only after the first run's folding. Measured run by run with
//! `NIR_DEBUG=print_vs` on Mesa 26.2.1's drm-shim (deqp_intvalvs_fv_sia6,
//! six runs; docs/notes/mali-intvalvs-lowering.md section 5.1). A chain with a
//! boolean word's factor ([`Model::bool_neg`], deqp_vsuniarr3_r99) runs
//! through the same worklist ([`Model::solve_mask`]).
//!
//! The program is the GLSL front end's: a function's calls all stand before
//! the product of their results (`compare_vec4`'s four compares, then
//! `fmul(fmul(fmul(x, y), z), w)`), and a statement `v *= f` is `fmul(v,
//! f)` after `f`. The result is the `fmax` tree of the leaves and the order
//! its nodes stand in among the leaves, which the back end keeps
//! (deqp_vsuniarr_unused_mat2: `FMAX(c0, c1)` and `FMAX(c2, ..)` of
//! `compare_mat4`'s columns after column 3, then the mat2's columns, then
//! `FMAX(FMAX(m, c3), ..)`; checked against deqp_vsuarr_init_mat4,
//! deqp_vsuarr_init_struct_mat and deqp_vsuniarr_nested_mat too).

use super::MaliError;
use crate::shaderc::online::arena::Arena;

/// The instructions the model holds, the new ones included.
pub const MAX_INS: usize = 4096;
/// The worklist's entries (a ring).
const MAX_WORK: usize = 8192;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// A compare's leaf value (`src[0]` the leaf's index).
    Leaf,
    Flt,
    B2f,
    Fmul,
    Fcanon,
    Bcsel,
    Iand,
    Fmax,
    /// A boolean value the pass does not look into (`src[0]` the leaf's
    /// index): a bool uniform's word ([`Model::bool_neg`],
    /// [`Model::bool_leaf`]), a vector's `==` (`ball_iequal`, lowered
    /// after the optimisation loop).
    BoolLeaf,
    Inot,
    Ior,
    /// `f2fmp` of a 32-bit select of two constants (lower_precision's of
    /// `b ? 1.0 : 0.0`): the 16-bit select of the constants' halves.
    F2fmp,
    /// `ieq(x, 0)` of a 32-bit word (`src[0]` a [`Op::BoolLeaf`] leaf that
    /// stands for the word, or an [`Op::Umax`]).
    Ieq0,
    Umax,
    Out,
}

const NONE: u16 = u16::MAX;
const ONE: u16 = u16::MAX - 1;
const ZERO: u16 = u16::MAX - 2;
const FALSE: u16 = u16::MAX - 3;
/// The compares' constant (one for all of them).
const C: u16 = u16::MAX - 4;
/// The `f2fmp(1.0)` a statement chain starts from: no constant to the
/// first run, 1.0 once `nir_opt_constant_folding` ran after it.
const ONE_RAW: u16 = u16::MAX - 5;
const TRUE: u16 = u16::MAX - 6;
/// The first of the 0.0 constants a replacement made in the current run:
/// each is its own `load_const` until `nir_opt_cse` runs after the pass,
/// so a rule that wants one value twice (`bcsel(a, bcsel(b, c, d), d)`)
/// does not take two of them, or one and an older 0.0, for the same.
const ZERO_NEW: u16 = 0xf000;
const ZERO_NEW_END: u16 = 0xff00;

/// An operand that is no instruction.
fn konst(v: u16) -> bool {
    v >= ZERO_NEW
}

/// A 0.0, of this run or older.
fn zero(v: u16) -> bool {
    v == ZERO || (ZERO_NEW..ZERO_NEW_END).contains(&v)
}

#[derive(Clone, Copy, Debug)]
pub struct Ins {
    pub op: Op,
    pub src: [u16; 3],
}

/// The model's program: instructions by id, `order` their program order.
pub struct Model<'s> {
    ins: &'s mut [Ins],
    n: usize,
    order: &'s mut [u16],
    len: usize,
    work: &'s mut [u16],
    /// Per instruction, what nir_search's automaton knows of it
    /// ([`Model::state_of`]).
    state: &'s mut [u32],
    /// The 0.0 constants made in the current run.
    zeros: u16,
    /// A per-instruction word the caller keeps (the back end's node of a
    /// result).
    pub tag: &'s mut [u32],
}

/// An operand of a final `fmax`: a leaf or another `fmax`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ref {
    Leaf(u16),
    Max(u16),
}

impl<'s> Model<'s> {
    pub fn new(scratch: &Arena<'s>) -> Result<Model<'s>, MaliError> {
        let oom = |_| MaliError::OutOfScratch;
        Ok(Model {
            ins: scratch.alloc_filled(MAX_INS, Ins { op: Op::Out, src: [NONE; 3] }).map_err(oom)?,
            n: 0,
            order: scratch.alloc_filled(MAX_INS, 0u16).map_err(oom)?,
            len: 0,
            work: scratch.alloc_filled(MAX_WORK, 0u16).map_err(oom)?,
            state: scratch.alloc_filled(MAX_INS, 0u32).map_err(oom)?,
            zeros: 0,
            tag: scratch.alloc_filled(MAX_INS, 0u32).map_err(oom)?,
        })
    }

    /// Start a new program.
    pub fn clear(&mut self) {
        self.n = 0;
        self.len = 0;
    }

    fn push(&mut self, op: Op, src: [u16; 3]) -> Result<u16, MaliError> {
        if self.n >= MAX_INS {
            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
        }
        let id = self.n as u16;
        self.ins[self.n] = Ins { op, src };
        self.n += 1;
        self.order[self.len] = id;
        self.len += 1;
        self.state[id as usize] = self.state_of(id);
        Ok(id)
    }

    /// What the automaton of nir_search.c knows of instruction `id`: its
    /// operation and the class of each source. A user of a replaced
    /// instruction is visited again only when this changes
    /// (`nir_algebraic_update_automaton`). The classes are those of the
    /// automaton nir_algebraic.py builds from nir_opt_algebraic.py's
    /// patterns (Mesa 26.2.1, its `filter` tables for these operations):
    /// under `fcanonicalize` only a select of two constants stands apart;
    /// under `b2f` only a compare with a constant and an `inot`; under
    /// `fmul` a constant, a `b2f` (of an `inot` or not), a product and a
    /// select by which of its arms are constants; under `bcsel`, `iand`
    /// and `ior` each operation is its own class (an `iand` child by
    /// whether it has a constant source); under `inot` an `inot`, a
    /// compare and a select of two constants.
    fn state_of(&self, id: u16) -> u32 {
        let i = self.ins[id as usize];
        if matches!(i.op, Op::Leaf | Op::BoolLeaf) {
            return 0;
        }
        let k = |v: u16| u32::from(konst(v) && v != ONE_RAW && v != NONE);
        let class = |v: u16| -> u32 {
            match v {
                NONE => 0,
                ONE_RAW => 2,
                v if konst(v) => 1,
                v => {
                    let c = self.ins[v as usize];
                    match (i.op, c.op) {
                        (Op::Fcanon | Op::Inot, Op::Bcsel) if k(c.src[1]) + k(c.src[2]) == 2 => 3,
                        (Op::B2f, Op::Flt) => 3,
                        (Op::B2f, Op::Inot) => 4,
                        (Op::Fmul, Op::Bcsel) => 4 + k(c.src[1]) + 2 * k(c.src[2]),
                        (Op::Fmul, Op::Fmul) => 8 + (k(c.src[0]) | k(c.src[1])),
                        (Op::Fmul, Op::B2f) if self.is(c.src[0], Op::Inot) => 11,
                        (Op::Fmul, Op::B2f) => 10,
                        (Op::Iand | Op::Ior, Op::Iand) => 12 + (k(c.src[0]) | k(c.src[1])),
                        (Op::Iand | Op::Ior, Op::Flt) => 14,
                        (Op::Iand | Op::Ior, Op::Ior) => 15,
                        (Op::Iand | Op::Ior, Op::Ieq0) => 17,
                        (Op::Iand | Op::Ior | Op::Inot, Op::Inot) => 16,
                        (Op::Inot, Op::Flt) => 5,
                        (Op::Bcsel, Op::Leaf | Op::BoolLeaf) => 2,
                        (Op::Bcsel, op) => 20 + op as u32,
                        _ => 2,
                    }
                }
            }
        };
        i.op as u32 | class(i.src[0]) << 8 | class(i.src[1]) << 16 | class(i.src[2]) << 24
    }

    /// A new instruction right before the one at order position `at`.
    fn insert(&mut self, at: usize, op: Op, src: [u16; 3]) -> Result<u16, MaliError> {
        if self.n >= MAX_INS {
            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
        }
        let id = self.n as u16;
        self.ins[self.n] = Ins { op, src };
        self.n += 1;
        self.order.copy_within(at..self.len, at + 1);
        self.order[at] = id;
        self.len += 1;
        self.state[id as usize] = self.state_of(id);
        Ok(id)
    }

    /// A 0.0 a replacement makes: its own constant until the run ends.
    fn new_zero(&mut self) -> Result<u16, MaliError> {
        if ZERO_NEW + self.zeros >= ZERO_NEW_END {
            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
        }
        self.zeros += 1;
        Ok(ZERO_NEW + self.zeros - 1)
    }

    /// A compare's result: its leaf `k`, `flt` and `b2f`; the `b2f`.
    pub fn leaf(&mut self, k: u16) -> Result<u16, MaliError> {
        let l = self.push(Op::Leaf, [k, NONE, NONE])?;
        let f = self.push(Op::Flt, [l, C, NONE])?;
        self.push(Op::B2f, [f, NONE, NONE])
    }

    /// `b == false ? 1.0 : 0.0` of a boolean word `k` as the products
    /// first meet it: `bcsel(inot(b), 1.0, 0.0)` (glsl_to_nir's `ieq(b,
    /// false)` is `inot(b)`, :878), under lower_precision's `f2fmp`, which
    /// the first run makes a new 16-bit select; the `f2fmp`.
    pub fn bool_neg(&mut self, k: u16) -> Result<u16, MaliError> {
        let l = self.push(Op::BoolLeaf, [k, NONE, NONE])?;
        let n = self.push(Op::Inot, [l, NONE, NONE])?;
        let b = self.push(Op::Bcsel, [n, ONE, ZERO])?;
        self.push(Op::F2fmp, [b, NONE, NONE])
    }

    /// A compare of booleans' result, `b2f` of boolean `k`: a bool
    /// uniform's word or a vector's `==` as it is (`ieq(a, true)` is `a`,
    /// nir_opt_algebraic.py:879), `neg` for a scalar `== false`
    /// (`ieq(a, false)` is `inot(a)`, :878).
    pub fn bool_leaf(&mut self, k: u16, neg: bool) -> Result<u16, MaliError> {
        let mut b = self.push(Op::BoolLeaf, [k, NONE, NONE])?;
        if neg {
            b = self.push(Op::Inot, [b, NONE, NONE])?;
        }
        self.push(Op::B2f, [b, NONE, NONE])
    }

    /// A scalar `int == 0`'s result: `b2f(ieq(x, 0))` of word `k`.
    pub fn zero_leaf(&mut self, k: u16) -> Result<u16, MaliError> {
        let w = self.push(Op::BoolLeaf, [k, NONE, NONE])?;
        let z = self.push(Op::Ieq0, [w, NONE, NONE])?;
        self.push(Op::B2f, [z, NONE, NONE])
    }

    /// The 1.0 a statement chain starts from (`v = 1.0; v *= ..` is
    /// `fmul(f2fmp(1.0), ..)` to the first run).
    pub fn one(&self) -> u16 {
        ONE_RAW
    }

    pub fn fmul(&mut self, a: u16, b: u16) -> Result<u16, MaliError> {
        self.push(Op::Fmul, [a, b, NONE])
    }

    pub fn out(&mut self, v: u16) -> Result<u16, MaliError> {
        self.push(Op::Out, [v, NONE, NONE])
    }

    fn pos(&self, id: u16) -> Option<usize> {
        self.order[..self.len].iter().position(|&x| x == id)
    }

    /// Instruction `u` reads `id` (a leaf's operand is its index, no
    /// instruction).
    fn reads(&self, u: u16, id: u16) -> bool {
        let i = self.ins[u as usize];
        !matches!(i.op, Op::Leaf | Op::BoolLeaf) && i.src.contains(&id)
    }

    fn users(&self, id: u16) -> usize {
        self.order[..self.len].iter().filter(|&&u| self.reads(u, id)).count()
    }

    fn is(&self, v: u16, op: Op) -> bool {
        !konst(v) && self.ins[v as usize].op == op
    }

    /// One `nir_algebraic_impl` run; true when it replaced something.
    fn run(&mut self) -> Result<bool, MaliError> {
        let mut progress = false;
        let (mut head, mut tail) = (0usize, 0usize);
        for k in 0..self.len {
            let id = self.order[k];
            self.state[id as usize] = self.state_of(id);
        }
        for k in (0..self.len).rev() {
            self.work[tail] = self.order[k];
            tail += 1;
        }
        let mut gone = [0u64; MAX_INS / 64];
        while head != tail {
            let id = self.work[head % MAX_WORK];
            head += 1;
            if gone[id as usize / 64] & (1 << (id % 64)) != 0 {
                continue;
            }
            let Some(at) = self.pos(id) else { continue };
            let Some(new) = self.rewrite(id, at)? else { continue };
            /* the users of the replaced instruction read the new root */
            for k in 0..self.len {
                let u = self.order[k];
                if u != id && self.reads(u, id) {
                    for s in self.ins[u as usize].src.iter_mut() {
                        if *s == id {
                            *s = new;
                        }
                    }
                }
            }
            gone[id as usize / 64] |= 1 << (id % 64);
            if let Some(p) = self.pos(id) {
                self.order.copy_within(p + 1..self.len, p);
                self.len -= 1;
            }
            /* the users of the new root whose automaton state changed are
             * visited again, at the end of the list; the new instructions
             * themselves are not */
            if !konst(new) {
                for k in 0..self.len {
                    let u = self.order[k];
                    if !self.reads(u, new) {
                        continue;
                    }
                    let st = self.state_of(u);
                    if st == self.state[u as usize] {
                        continue;
                    }
                    self.state[u as usize] = st;
                    if tail - head >= MAX_WORK {
                        return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
                    }
                    self.work[tail % MAX_WORK] = u;
                    tail += 1;
                }
            }
            progress = true;
        }
        Ok(progress)
    }

    /// What stands between two runs beside [`Model::dce`]:
    /// `nir_opt_constant_folding` (the chain's `f2fmp(1.0)` is 1.0, and so
    /// is its `fcanonicalize`; an `fcanonicalize` of a select of two
    /// constants is that select again) and `nir_opt_cse` (the 0.0
    /// constants of the run are one).
    fn fold(&mut self) {
        self.zeros = 0;
        for k in 0..self.len {
            let id = self.order[k] as usize;
            if matches!(self.ins[id].op, Op::Leaf | Op::BoolLeaf) {
                continue;
            }
            for s in self.ins[id].src.iter_mut() {
                if *s == ONE_RAW {
                    *s = ONE;
                } else if zero(*s) {
                    *s = ZERO;
                }
            }
        }
        let mut k = 0;
        while k < self.len {
            let id = self.order[k];
            /* an operation of a select of two constants is the select of
             * the two folded constants, in the operation's place
             * (nir_opt_constant_folding.c `nir_try_constant_fold_alu`):
             * `fcanonicalize(bcsel(a, 1.0, 0.0))`, the chain's first
             * factor under the second's select */
            if self.ins[id as usize].op == Op::Fcanon && self.is(self.ins[id as usize].src[0], Op::Bcsel) {
                let c = self.ins[self.ins[id as usize].src[0] as usize].src;
                if konst(c[1]) && konst(c[2]) {
                    self.ins[id as usize] = Ins { op: Op::Bcsel, src: c };
                    k += 1;
                    continue;
                }
            }
            if self.ins[id as usize].op == Op::Fcanon && self.ins[id as usize].src[0] == ONE {
                for j in 0..self.len {
                    let u = self.order[j] as usize;
                    if !matches!(self.ins[u].op, Op::Leaf | Op::BoolLeaf) {
                        for s in self.ins[u].src.iter_mut() {
                            if *s == id {
                                *s = ONE;
                            }
                        }
                    }
                }
                self.order.copy_within(k + 1..self.len, k);
                self.len -= 1;
            } else {
                k += 1;
            }
        }
    }

    /// The replacement of instruction `id` (at order position `at`), its
    /// new instructions put before it: the value its users read now.
    fn rewrite(&mut self, id: u16, at: usize) -> Result<Option<u16>, MaliError> {
        let Ins { op, src: s } = self.ins[id as usize];
        let src0 = |m: &Model<'_>, v: u16| m.ins[v as usize].src[0];
        match op {
            Op::Fcanon => Ok(Some(s[0])),
            Op::Fmul => {
                for (a, b) in [(0, 1), (1, 0)] {
                    if s[b] == ONE {
                        return Ok(Some(self.insert(at, Op::Fcanon, [s[a], NONE, NONE])?));
                    }
                }
                if self.is(s[0], Op::B2f) && self.is(s[1], Op::B2f) {
                    let (x, y) = (src0(self, s[0]), src0(self, s[1]));
                    let i = self.insert(at, Op::Iand, [x, y, NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::B2f, [i, NONE, NONE])?));
                }
                for (a, b) in [(0, 1), (1, 0)] {
                    if self.is(s[a], Op::B2f) {
                        let c = src0(self, s[a]);
                        let z = self.new_zero()?;
                        let f = self.insert(at, Op::Fcanon, [s[b], NONE, NONE])?;
                        return Ok(Some(self.insert(at + 1, Op::Bcsel, [c, f, z])?));
                    }
                }
                Ok(None)
            }
            /* in nir_opt_algebraic.py's order: :926, :928, :971, :980,
             * :983, :2486, :2487, :2488, :2489, then :2067 and :2068 */
            Op::Bcsel => {
                /* :926-:929, a `b2f` arm beside a constant */
                for (x, y) in [(1, 2), (2, 1)] {
                    if self.is(s[x], Op::B2f) && (zero(s[y]) || s[y] == ONE) {
                        let b = src0(self, s[x]);
                        let k = if zero(s[y]) { FALSE } else { TRUE };
                        let arms = if x == 1 { [s[0], b, k] } else { [s[0], k, b] };
                        let i = self.insert(at, Op::Bcsel, arms)?;
                        return Ok(Some(self.insert(at + 1, Op::B2f, [i, NONE, NONE])?));
                    }
                }
                /* :971 */
                if self.is(s[0], Op::Inot) {
                    let a = src0(self, s[0]);
                    return Ok(Some(self.insert(at, Op::Bcsel, [a, s[2], s[1]])?));
                }
                /* :978-:983, the selects of booleans */
                if s[1] == TRUE {
                    return Ok(Some(self.insert(at, Op::Ior, [s[0], s[2], NONE])?));
                }
                if s[2] == FALSE {
                    return Ok(Some(self.insert(at, Op::Iand, [s[0], s[1], NONE])?));
                }
                if s[2] == TRUE {
                    let n = self.insert(at, Op::Inot, [s[0], NONE, NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::Ior, [n, s[1], NONE])?));
                }
                if s[1] == FALSE {
                    let n = self.insert(at, Op::Inot, [s[0], NONE, NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::Iand, [n, s[2], NONE])?));
                }
                if self.is(s[1], Op::Bcsel) && self.users(s[1]) == 1 {
                    let inner = self.ins[s[1] as usize].src;
                    if inner[2] == s[2] {
                        let i = self.insert(at, Op::Iand, [s[0], inner[0], NONE])?;
                        return Ok(Some(self.insert(at + 1, Op::Bcsel, [i, inner[1], s[2]])?));
                    }
                    if inner[1] == s[2] {
                        let n = self.insert(at, Op::Inot, [inner[0], NONE, NONE])?;
                        let i = self.insert(at + 1, Op::Iand, [s[0], n, NONE])?;
                        return Ok(Some(self.insert(at + 2, Op::Bcsel, [i, inner[2], s[2]])?));
                    }
                }
                if self.is(s[2], Op::Bcsel) && self.users(s[2]) == 1 {
                    let inner = self.ins[s[2] as usize].src;
                    if inner[1] == s[1] {
                        let o = self.insert(at, Op::Ior, [s[0], inner[0], NONE])?;
                        return Ok(Some(self.insert(at + 1, Op::Bcsel, [o, s[1], inner[2]])?));
                    }
                    if inner[2] == s[1] {
                        let n = self.insert(at, Op::Inot, [s[0], NONE, NONE])?;
                        let i = self.insert(at + 1, Op::Iand, [inner[0], n, NONE])?;
                        return Ok(Some(self.insert(at + 2, Op::Bcsel, [i, inner[1], s[1]])?));
                    }
                }
                if s[1] == ONE && zero(s[2]) {
                    return Ok(Some(self.insert(at, Op::B2f, [s[0], NONE, NONE])?));
                }
                if zero(s[1]) && s[2] == ONE {
                    let n = self.insert(at, Op::Inot, [s[0], NONE, NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::B2f, [n, NONE, NONE])?));
                }
                Ok(None)
            }
            /* `f2fmp(bcsel(a, #b, #c))` is `bcsel(a, f2fmp(b), f2fmp(c))`
             * (nir_opt_algebraic.py's f2fmp rules for a select, then
             * constant folding), a new select this run does not visit */
            Op::F2fmp if self.is(s[0], Op::Bcsel) => {
                let b = self.ins[s[0] as usize].src;
                Ok(Some(self.insert(at, Op::Bcsel, b)?))
            }
            /* :1727 */
            Op::Inot if self.is(s[0], Op::Inot) => Ok(Some(src0(self, s[0]))),
            Op::Iand => {
                for (a, b) in [(0, 1), (1, 0)] {
                    let (x, y) = (s[a], s[b]);
                    if self.is(x, Op::Flt) && self.is(y, Op::Flt) && self.users(x) == 1 {
                        let mx = self.insert(at, Op::Fmax, [src0(self, x), src0(self, y), NONE])?;
                        return Ok(Some(self.insert(at + 1, Op::Flt, [mx, C, NONE])?));
                    }
                }
                /* :1383, two zero tests */
                if self.is(s[0], Op::Ieq0) && self.is(s[1], Op::Ieq0) {
                    let m = self.insert(at, Op::Umax, [src0(self, s[0]), src0(self, s[1]), NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::Ieq0, [m, NONE, NONE])?));
                }
                /* :1783, De Morgan */
                if self.is(s[0], Op::Inot) && self.is(s[1], Op::Inot) {
                    let o = self.insert(at, Op::Ior, [src0(self, s[0]), src0(self, s[1]), NONE])?;
                    return Ok(Some(self.insert(at + 1, Op::Inot, [o, NONE, NONE])?));
                }
                Ok(None)
            }
            /* :1784 */
            Op::Ior if self.is(s[0], Op::Inot) && self.is(s[1], Op::Inot) => {
                let i = self.insert(at, Op::Iand, [src0(self, s[0]), src0(self, s[1]), NONE])?;
                Ok(Some(self.insert(at + 1, Op::Inot, [i, NONE, NONE])?))
            }
            _ => Ok(None),
        }
    }

    /// Instructions nothing reads leave (`nir_opt_dce` between the runs).
    fn dce(&mut self) {
        loop {
            let mut changed = false;
            let mut k = 0;
            while k < self.len {
                let id = self.order[k];
                if self.ins[id as usize].op != Op::Out && self.users(id) == 0 {
                    self.order.copy_within(k + 1..self.len, k);
                    self.len -= 1;
                    changed = true;
                } else {
                    k += 1;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// The runs until none replaces anything (nir_opt_algebraic in the
    /// optimisation loop). Err: the products did not end as one `fmax`
    /// tree of the leaves under one `flt` ([`Model::root`]).
    pub fn solve(&mut self) -> Result<Ref, MaliError> {
        self.runs()?;
        self.root().ok_or(MaliError::IntValue)
    }

    /// [`Model::solve`] of a chain with boolean leaves: the boolean under
    /// the output's `b2f`, a tree of `iand`, `ior` and `inot` over the
    /// leaves ([`Model::program`] has it in order).
    pub fn solve_bool(&mut self) -> Result<u16, MaliError> {
        self.runs()?;
        let out = self.order[..self.len].iter().copied().find(|&i| self.ins[i as usize].op == Op::Out);
        let b = self.ins[out.ok_or(MaliError::IntValue)? as usize].src[0];
        if !self.is(b, Op::B2f) {
            return Err({ std::eprintln!("CFTRACE IntValue {}:{}", file!(), line!()); MaliError::IntValue });
        }
        Ok(self.ins[b as usize].src[0])
    }

    fn runs(&mut self) -> Result<(), MaliError> {
        for _ in 0..64 {
            if !self.run()? {
                break;
            }
            self.fold();
            self.dce();
        }
        Ok(())
    }

    fn as_ref(&self, v: u16) -> Option<Ref> {
        if konst(v) {
            return None;
        }
        match self.ins[v as usize] {
            Ins { op: Op::Leaf, src } => Some(Ref::Leaf(src[0])),
            Ins { op: Op::Fmax, src } => {
                self.as_ref(src[0])?;
                self.as_ref(src[1])?;
                Some(Ref::Max(v))
            }
            _ => None,
        }
    }

    /// The tree under the output's `b2f(flt(..))`.
    fn root(&self) -> Option<Ref> {
        let out = self.order[..self.len].iter().copied().find(|&i| self.ins[i as usize].op == Op::Out)?;
        let b = self.ins[out as usize].src[0];
        if !self.is(b, Op::B2f) {
            return None;
        }
        let f = self.ins[b as usize].src[0];
        if !self.is(f, Op::Flt) {
            return None;
        }
        self.as_ref(self.ins[f as usize].src[0])
    }

    /// The condition under the output's `b2f`, when the products did not
    /// end as one `fmax` tree under one `flt` ([`Model::solve`]'s Err) but
    /// as an `iand` tree whose leaves are such `flt`s and the `inot`s of
    /// boolean words ([`Model::bool_neg`]): its instruction.
    pub fn mask_root(&self) -> Option<u16> {
        fn ok(m: &Model<'_>, v: u16) -> bool {
            if konst(v) {
                return false;
            }
            let i = m.ins[v as usize];
            match i.op {
                Op::Iand => ok(m, i.src[0]) && ok(m, i.src[1]),
                Op::Flt => m.as_ref(i.src[0]).is_some(),
                Op::Inot => m.is(i.src[0], Op::BoolLeaf),
                _ => false,
            }
        }
        let out = self.order[..self.len].iter().copied().find(|&i| self.ins[i as usize].op == Op::Out)?;
        let b = self.ins[out as usize].src[0];
        if !self.is(b, Op::B2f) {
            return None;
        }
        let t = self.ins[b as usize].src[0];
        ok(self, t).then_some(t)
    }

    /// The runs until none replaces anything, the condition left as
    /// [`Model::mask_root`] reads it.
    pub fn solve_mask(&mut self) -> Result<u16, MaliError> {
        for _ in 0..32 {
            if !self.run()? {
                break;
            }
            self.fold();
            self.dce();
        }
        self.mask_root().ok_or(MaliError::IntValue)
    }

    /// Instruction `id`.
    pub fn ins(&self, id: u16) -> Ins {
        self.ins[id as usize]
    }

    /// The `k`th instruction of the program in its order.
    pub fn at(&self, k: usize) -> Option<(u16, Ins)> {
        let id = *self.order[..self.len].get(k)?;
        Some((id, self.ins[id as usize]))
    }

    /// An `fmax` tree's operand `v` as [`Model::items`] names it.
    pub fn ref_of(&self, v: u16) -> Option<Ref> {
        self.as_ref(v)
    }

    /// The program's leaves and `fmax`es in their order: (instruction id,
    /// the item), an `fmax`'s two operands.
    pub fn items(&self) -> impl Iterator<Item = (u16, Ref, Option<(Ref, Ref)>)> + '_ {
        self.order[..self.len].iter().filter_map(move |&id| match self.ins[id as usize] {
            Ins { op: Op::Leaf, src } => Some((id, Ref::Leaf(src[0]), None)),
            Ins { op: Op::Fmax, src } => Some((id, Ref::Max(id), Some((self.as_ref(src[0])?, self.as_ref(src[1])?)))),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The condition under `root` as a string: `f(..)` a `flt` of an
    /// `fmax` tree, `m(a, b)` an `fmax`, `&(a, b)` an `iand`, `!b` a
    /// word's `inot`, a number a leaf.
    fn show(m: &Model<'_>, v: u16) -> std::string::String {
        let i = m.ins(v);
        match i.op {
            Op::Leaf => std::format!("{}", i.src[0]),
            Op::Fmax => std::format!("m({}, {})", show(m, i.src[0]), show(m, i.src[1])),
            Op::Flt => std::format!("f({})", show(m, i.src[0])),
            Op::Iand => std::format!("&({}, {})", show(m, i.src[0]), show(m, i.src[1])),
            Op::Inot => std::format!("!{}", show(m, i.src[0])),
            Op::BoolLeaf => std::format!("b{}", i.src[0]),
            op => std::format!("{op:?}"),
        }
    }

    /// dEQP-GLES2 uniform_api.random.99's statement chain
    /// (deqp_vsuniarr3_r99): `v *= compare_bool(b, false)`, then two
    /// `compare_mat4`s, as Mesa 26.2.1 leaves it (its final NIR with
    /// `NIR_DEBUG=print_vs`): `iand(iand(iand(flt(c3), inot(b)),
    /// flt(fmax(c2, fmax(c0, c1)))), flt(fmax(fmax(d3, d2), fmax(d0,
    /// d1))))`, each column `fmax(fmax(w, z), fmax(x, y))`.
    #[test]
    fn a_bool_factor_joins_the_first_matrix_last_column_first() {
        let mut buf = std::vec![0u8; 1 << 20];
        let arena = Arena::new(&mut buf);
        let mut m = Model::new(&arena).unwrap();
        let mut leaf = 0u16;
        let mut mat = |m: &mut Model<'_>| {
            let mut cols = [0u16; 4];
            for c in &mut cols {
                let mut l = [0u16; 4];
                for x in &mut l {
                    *x = m.leaf(leaf).unwrap();
                    leaf += 1;
                }
                let mut v = l[0];
                for &f in &l[1..] {
                    v = m.fmul(v, f).unwrap();
                }
                *c = v;
            }
            let mut v = cols[0];
            for &f in &cols[1..] {
                v = m.fmul(v, f).unwrap();
            }
            v
        };
        let mut v = m.one();
        let b = m.bool_neg(100).unwrap();
        v = m.fmul(v, b).unwrap();
        let m0 = mat(&mut m);
        v = m.fmul(v, m0).unwrap();
        let m2 = mat(&mut m);
        v = m.fmul(v, m2).unwrap();
        m.out(v).unwrap();
        let root = m.solve_mask().unwrap();
        let col = |k: u16| std::format!("m(m({}, {}), m({}, {}))", k + 3, k + 2, k, k + 1);
        let want = std::format!(
            "&(&(&(f({}), !b100), f(m({}, m({}, {})))), f(m(m({}, {}), m({}, {}))))",
            col(12),
            col(8),
            col(0),
            col(4),
            col(28),
            col(24),
            col(16),
            col(20)
        );
        assert_eq!(show(&m, root), want);
    }
}
