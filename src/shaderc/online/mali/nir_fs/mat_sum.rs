// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A matrix product's sum of terms ([`MatSum`]).

use super::*;

/// One scalar instruction of [`MatSum`] (indices into its table).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Term {
    Leaf(Val),
    Neg(u8),
    Add(u8, u8),
    Mul(u8, u8),
}

pub(super) const MAT_TERMS: usize = 64;

/// One lane of a matrix product by a constant vector as NIR holds it after
/// `nir_lower_alu_to_scalar` (gl_nir_linker.c:71-75: Bifrost's
/// `lower_to_scalar`), simplified as the GL front end's optimisation loop
/// does: `nir_opt_algebraic` (nir_search.c:869-905: the last instruction
/// first, a rewritten instruction's users queued again, the new
/// instructions before the old one's place, nir_search.c:700-750), each
/// pass after `nir_opt_dce` and `nir_opt_cse`, a constant operation folded
/// as it is made (`nir_opt_constant_folding`). The rules are the ones the
/// sums of scaled terms reach, in their list order: `fadd(fmul(a, b),
/// fmul(a, c))` (nir_opt_algebraic.py:246), `fadd(a, a)` (:274),
/// `fadd(a, fadd(a, b))` (:275), `fadd(fadd(fmul, fmul), c)` (:2419);
/// `fmul(fneg(a), b)` (:2387), `fmul(fmul(a, b), #c)` (:2394) and
/// `fmul(#a, fmul(b, #c))` (:2406); each commutative operand tried in
/// nir_search's order (a combination's bit k swaps the k-th commutative
/// expression of the pattern, the outer one first). A sum with a constant
/// left after the folding meets the constant reassociations
/// (:2398-2412), which are not transcribed ([`MaliError::ArithConstant`]).
/// Measured: algfold_189_half and algfold_189_mulone.expect.json.
pub(super) struct MatSum {
    pub(super) t: [Term; MAT_TERMS],
    /// A leaf that is a product (`is_fmul`, nir_search_helpers.h:403-416).
    pub(super) fmul: [bool; MAT_TERMS],
    /// Replaced or dropped by the dead code.
    pub(super) gone: [bool; MAT_TERMS],
    pub(super) n: usize,
    /// The instructions in program order.
    pub(super) order: [u8; MAT_TERMS],
    pub(super) len: usize,
    /// Where a rule's new instructions go.
    pub(super) cursor: Option<usize>,
}

impl MatSum {
    pub(super) fn new() -> MatSum {
        MatSum {
            t: [Term::Leaf(Val::Undef); MAT_TERMS],
            fmul: [false; MAT_TERMS],
            gone: [false; MAT_TERMS],
            n: 0,
            order: [0; MAT_TERMS],
            len: 0,
            cursor: None,
        }
    }

    pub(super) fn konst(&self, i: u8) -> Option<u32> {
        match self.t[i as usize] {
            Term::Leaf(Val::Const(k)) => Some(k),
            _ => None,
        }
    }

    pub(super) fn is_fmul(&self, i: u8) -> bool {
        match self.t[i as usize] {
            Term::Mul(..) => true,
            Term::Neg(x) => self.is_fmul(x),
            Term::Leaf(_) => self.fmul[i as usize],
            Term::Add(..) => false,
        }
    }

    pub(super) fn leaf(&mut self, v: Val, fmul: bool) -> Result<u8, MaliError> {
        let i = self.mk(Term::Leaf(v))?;
        self.fmul[i as usize] |= fmul;
        Ok(i)
    }

    pub(super) fn fold(x: u32, y: u32, mul: bool) -> Result<u32, MaliError> {
        let (a, b) = (f32::from_bits(x), f32::from_bits(y));
        let r = if mul { a * b } else { a + b }.to_bits();
        if !nir::plain(x) || !nir::plain(y) || !nir::plain(r) {
            return Err({ std::eprintln!("CFTRACE ConstantFold {}:{}", file!(), line!()); MaliError::ConstantFold });
        }
        Ok(r)
    }

    /// Instruction `t`, folded and CSE'd.
    pub(super) fn mk(&mut self, t: Term) -> Result<u8, MaliError> {
        let zero = |k: Option<u32>| k.is_some_and(|k| k & !F32_NEG_ZERO == 0);
        let t = match t {
            Term::Neg(x) => match (self.konst(x), self.t[x as usize]) {
                (Some(k), _) => Term::Leaf(Val::Const(k ^ F32_NEG_ZERO)),
                (_, Term::Neg(y)) => return Ok(y),
                _ => t,
            },
            Term::Add(x, y) => match (self.konst(x), self.konst(y)) {
                (Some(a), Some(b)) => Term::Leaf(Val::Const(Self::fold(a, b, false)?)),
                (a, _) if zero(a) => return Ok(y),
                (_, b) if zero(b) => return Ok(x),
                (Some(_), _) | (_, Some(_)) => return Err({ std::eprintln!("CFTRACE ArithConstant {}:{}", file!(), line!()); MaliError::ArithConstant }),
                _ => t,
            },
            Term::Mul(x, y) => match (self.konst(x), self.konst(y)) {
                (Some(a), Some(b)) => Term::Leaf(Val::Const(Self::fold(a, b, true)?)),
                (a, b) if zero(a) || zero(b) => Term::Leaf(Val::Const(0)),
                (Some(F32_ONE), _) => return Ok(y),
                (_, Some(F32_ONE)) => return Ok(x),
                (Some(F32_MINUS_ONE), _) | (_, Some(F32_MINUS_ONE)) => return Err({ std::eprintln!("CFTRACE ArithConstant {}:{}", file!(), line!()); MaliError::ArithConstant }),
                _ => t,
            },
            Term::Leaf(_) => t,
        };
        let same = |u: Term| match (u, t) {
            (Term::Add(a, b), Term::Add(c, d)) | (Term::Mul(a, b), Term::Mul(c, d)) => u == t || (a == d && b == c),
            _ => u == t,
        };
        if let Some(i) = (0..self.n).find(|&i| !self.gone[i] && same(self.t[i])) {
            return Ok(i as u8);
        }
        if self.n == MAT_TERMS {
            return Err({ std::eprintln!("CFTRACE TooManyValues {}:{}", file!(), line!()); MaliError::TooManyValues });
        }
        let i = self.n;
        self.t[i] = t;
        self.n += 1;
        if !matches!(t, Term::Leaf(_)) {
            let at = self.cursor.unwrap_or(self.len);
            self.order.copy_within(at..self.len, at + 1);
            self.order[at] = i as u8;
            self.len += 1;
            if let Some(c) = self.cursor.as_mut() {
                *c += 1;
            }
        }
        Ok(i as u8)
    }

    pub(super) fn srcs(&self, i: u8) -> [Option<u8>; 2] {
        match self.t[i as usize] {
            Term::Add(a, b) | Term::Mul(a, b) => [Some(a), Some(b)],
            Term::Neg(a) => [Some(a), None],
            Term::Leaf(_) => [None, None],
        }
    }

    /// The instructions `root` reads, transitively.
    pub(super) fn live(&self, root: u8) -> [bool; MAT_TERMS] {
        let mut live = [false; MAT_TERMS];
        let mut stack = [0u8; MAT_TERMS];
        let mut sp = 1;
        stack[0] = root;
        while sp > 0 {
            sp -= 1;
            let i = stack[sp];
            if live[i as usize] {
                continue;
            }
            live[i as usize] = true;
            for s in self.srcs(i).into_iter().flatten() {
                if !live[s as usize] && sp < MAT_TERMS {
                    stack[sp] = s;
                    sp += 1;
                }
            }
        }
        live
    }

    /// The reads of `i` by live instructions, the store's of the root.
    pub(super) fn uses(&self, live: &[bool; MAT_TERMS], root: u8, i: u8) -> usize {
        let reads = (0..self.n)
            .filter(|&k| live[k] && !self.gone[k])
            .map(|k| self.srcs(k as u8).iter().filter(|&&s| s == Some(i)).count())
            .sum::<usize>();
        reads + usize::from(root == i)
    }

    /// The first rule of the list that matches instruction `i`, applied.
    pub(super) fn rule(&mut self, i: u8, live: &[bool; MAT_TERMS], root: u8) -> Result<Option<u8>, MaliError> {
        let flip = |p: (u8, u8), on: bool| if on { (p.1, p.0) } else { p };
        let pair = |s: &Self, x: u8| match s.t[x as usize] {
            Term::Mul(a, b) => Some((a, b)),
            _ => None,
        };
        let sum = |s: &Self, x: u8| match s.t[x as usize] {
            Term::Add(a, b) => Some((a, b)),
            _ => None,
        };
        match self.t[i as usize] {
            Term::Add(p, q) => {
                /* :246, `fadd(fmul(a, b), fmul(a, c))` -> `fmul(a, fadd(b, c))` */
                if let (Some(_), Some(_)) = (pair(self, p), pair(self, q)) {
                    for comb in 0..8 {
                        let (f, s) = flip((p, q), comb & 1 != 0);
                        let (Some(fp), Some(sp)) = (pair(self, f), pair(self, s)) else { continue };
                        let (a, b) = flip(fp, comb & 2 != 0);
                        let (a2, c) = flip(sp, comb & 4 != 0);
                        if a == a2 {
                            let bc = self.mk(Term::Add(b, c))?;
                            return self.mk(Term::Mul(a, bc)).map(Some);
                        }
                    }
                }
                /* :274, `fadd(a, a)` -> `fmul(a, 2.0)` */
                if p == q {
                    let two = self.leaf(Val::Const(F32_TWO), false)?;
                    return self.mk(Term::Mul(p, two)).map(Some);
                }
                /* :275, `fadd(a, fadd(is_used_once)(a, b))` -> `fadd(b, fmul(a, 2.0))` */
                for comb in 0..4 {
                    let (a, inner) = flip((p, q), comb & 1 != 0);
                    let Some(s) = sum(self, inner) else { continue };
                    let (a2, b) = flip(s, comb & 2 != 0);
                    if a2 == a && self.uses(live, root, inner) == 1 {
                        let two = self.leaf(Val::Const(F32_TWO), false)?;
                        let m2 = self.mk(Term::Mul(a, two))?;
                        return self.mk(Term::Add(b, m2)).map(Some);
                    }
                }
                /* :2419, `fadd(fadd(is_used_once)(a(is_fmul), b(is_fmul)),
                 * c(is_not_fmul))` -> `fadd(fadd(a, c), b)` */
                for comb in 0..4 {
                    let (inner, c) = flip((p, q), comb & 1 != 0);
                    let Some(s) = sum(self, inner) else { continue };
                    let (a, b) = flip(s, comb & 2 != 0);
                    if self.is_fmul(a) && self.is_fmul(b) && !self.is_fmul(c) && self.uses(live, root, inner) == 1 {
                        let ac = self.mk(Term::Add(a, c))?;
                        return self.mk(Term::Add(ac, b)).map(Some);
                    }
                }
                Ok(None)
            }
            Term::Mul(p, q) => {
                /* :2387, `fmul(fneg(a), b)` -> `fneg(fmul(a, b))` */
                for (x, y) in [(p, q), (q, p)] {
                    if let Term::Neg(a) = self.t[x as usize] {
                        let ab = self.mk(Term::Mul(a, y))?;
                        return self.mk(Term::Neg(ab)).map(Some);
                    }
                }
                let nonconst = |s: &Self, x: u8| s.konst(x).is_none();
                /* :2394, `fmul(fmul(is_used_once)(a, b), #c)` -> `fmul(fmul(a, c), b)`,
                 * `a` and `b` not constants */
                for comb in 0..4 {
                    let (inner, c) = flip((p, q), comb & 1 != 0);
                    let Some(s) = pair(self, inner) else { continue };
                    let (a, b) = flip(s, comb & 2 != 0);
                    if self.konst(c).is_some()
                        && nonconst(self, a)
                        && nonconst(self, b)
                        && self.uses(live, root, inner) == 1
                    {
                        let ac = self.mk(Term::Mul(a, c))?;
                        return self.mk(Term::Mul(ac, b)).map(Some);
                    }
                }
                /* :2406, `fmul(#a, fmul(b, #c))` -> `fmul(fmul(a, c), b)` */
                for comb in 0..4 {
                    let (a, inner) = flip((p, q), comb & 1 != 0);
                    let Some(s) = pair(self, inner) else { continue };
                    let (b, c) = flip(s, comb & 2 != 0);
                    if self.konst(a).is_some() && self.konst(c).is_some() {
                        let ac = self.mk(Term::Mul(a, c))?;
                        return self.mk(Term::Mul(ac, b)).map(Some);
                    }
                }
                Ok(None)
            }
            Term::Neg(_) | Term::Leaf(_) => Ok(None),
        }
    }

    /// The optimisation loop to its fixed point; the new root.
    pub(super) fn simplify(&mut self, root: u8) -> Result<u8, MaliError> {
        let mut root = root;
        for _ in 0..16 {
            /* `nir_opt_dce` */
            let live = self.live(root);
            let mut k = 0;
            while k < self.len {
                let i = self.order[k] as usize;
                if live[i] {
                    k += 1;
                } else {
                    self.gone[i] = true;
                    self.order.copy_within(k + 1..self.len, k);
                    self.len -= 1;
                }
            }
            let mut queue = [0u8; 4 * MAT_TERMS];
            let (mut head, mut tail) = (0, 0);
            for k in (0..self.len).rev() {
                queue[tail] = self.order[k];
                tail += 1;
            }
            let mut progress = false;
            while head < tail {
                let i = queue[head];
                head += 1;
                let live = self.live(root);
                if self.gone[i as usize] || !live[i as usize] {
                    continue;
                }
                let Some(pos) = self.order[..self.len].iter().position(|&x| x == i) else { continue };
                self.cursor = Some(pos);
                let r = self.rule(i, &live, root);
                self.cursor = None;
                let Some(r) = r? else { continue };
                if r == i {
                    continue;
                }
                for k in 0..self.n {
                    if self.gone[k] {
                        continue;
                    }
                    self.t[k] = match self.t[k] {
                        Term::Add(a, b) => Term::Add(if a == i { r } else { a }, if b == i { r } else { b }),
                        Term::Mul(a, b) => Term::Mul(if a == i { r } else { a }, if b == i { r } else { b }),
                        Term::Neg(a) if a == i => Term::Neg(r),
                        t => t,
                    };
                }
                if root == i {
                    root = r;
                }
                self.gone[i as usize] = true;
                if let Some(at) = self.order[..self.len].iter().position(|&x| x == i) {
                    self.order.copy_within(at + 1..self.len, at);
                    self.len -= 1;
                }
                for k in 0..self.len {
                    let u = self.order[k];
                    if self.srcs(u).contains(&Some(r)) {
                        if tail == queue.len() {
                            return Err({ std::eprintln!("CFTRACE ArithConstant {}:{}", file!(), line!()); MaliError::ArithConstant });
                        }
                        queue[tail] = u;
                        tail += 1;
                    }
                }
                progress = true;
            }
            if !progress {
                return Ok(root);
            }
        }
        Err(MaliError::ArithConstant)
    }
}
