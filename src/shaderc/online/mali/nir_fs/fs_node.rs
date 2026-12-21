// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: the nodes, their keys and the common-subexpression lookup.

use super::*;

impl<'s> Fs<'s> {
    /// The render targets the program writes, bit i = target i: the colour
    /// (target 0) and each further target stored (`MaliShader::colour_outputs`).
    pub fn colour_outputs(&self) -> u32 {
        targets(self).fold(u32::from(self.colour.is_some()), |m, (rt, _)| m | 1 << rt)
    }

    pub(super) fn key(&self, v: Val) -> u32 {
        /* an unrolled loop's nodes stand at the loop's last instruction
         * ([`walk_loop`]), pass after pass, as Mesa's unrolled body
         * (deqp_uniarray_loop_vec4_fs: each pass's two `FADD.v2f16`, xy then
         * zw, before the next pass's) */
        match v {
            Val::Lane(n, _) | Val::Pair(n, _) => {
                self.keys[self.origin[n as usize] as usize].saturating_add(u32::from(self.pass[n as usize]))
            }
            _ => u32::MAX,
        }
    }

    /// Node `n` is a dot product's (its IR instruction, the one
    /// [`Self::alu32`] lowered into the `fmul` and `ffma` chain): what
    /// Mesa's linker still sees as one `fdot` (motion.rs).
    pub(in super::super) fn is_dot_node(&self, m: &Module<'_>, n: u16) -> bool {
        matches!(
            m.def(ir::ValueId(self.origin[n as usize] as u32)),
            Some(ir::Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _))
        )
    }

    /// One lane's two operands of a mediump `dot`, in the order of Mesa's
    /// product. `lower_fdot` makes each lane an `fmul` and the chain
    /// `fadd`s, fused late. An operand that is a negation goes through
    /// `fmul(fneg(a), b)` -> `fneg(fmul(a, b))` (nir_opt_algebraic.py:2387),
    /// a commutative match whose `a` is the negated operand wherever it
    /// stood, and the late fusion's `fadd(fneg(fmul(a, b)), c)` ->
    /// `ffma(fneg(a), b, c)` keeps that order: the negated operand first
    /// (gm2_l6dot_1's `dot(n, -l)`: `FMA.v2f16 r3, r2.neg.h11, r0.h11,
    /// r1.h00`). With `second`, the dot's second vector is a negation as a
    /// whole (the IR's `fneg`), so a lane of it whose own negation
    /// cancelled (`-l.z` of `l.z = -(p.z / p.w)`) is first as well.
    ///
    /// A product equal to one made before is that one (`nir_opt_cse` reads
    /// a commutative operation's sources in either order and keeps the
    /// earlier instruction): a lane whose product was made before takes
    /// that product's order, negated or not (`dot(n, l)` after `dot(n, -l)`
    /// reads `l` first, gm2_l6dot_1's `FMA.v2f16 r1, r2.h11, r0.h11,
    /// r1^.neg.h00`). The walk's order stands for Mesa's here; where
    /// grafting moves a later statement's dot before an earlier one's it
    /// does not (docs/notes/mali-lower6-dot.md, "Not lowered"), and a
    /// negated lane that took an earlier product's order says so
    /// ([`Self::dot_read`]).
    pub(super) fn dot_operands(&mut self, m: &Module<'_>, p: Val, q: Val, second: bool) -> (Val, Val) {
        let inner = |v: Val| match self.alu_of(v) {
            Some((Alu::Fneg, [a, ..])) => (a, true),
            _ => (v, false),
        };
        let ((a, np), (b, nq)) = (inner(p), inner(q));
        /* Some(the earlier product's node, it has `b` first) */
        let found = self.nir.nodes[..self.nir.n].iter().enumerate().find_map(|(k, nd)| match *nd {
            NirNode { kind: Kind::Alu(Alu::Fmul | Alu::Ffma), src, bits: 16, width: 1 } => {
                let (x, y) = (inner(src[0]).0, inner(src[1]).0);
                ((x, y) == (a, b) || (x, y) == (b, a)).then_some((k, (x, y) == (b, a)))
            }
            _ => None,
        });
        let earlier = found.map(|(_, first)| first);
        let negated_first = (second && !np) || (nq && !np);
        let swap = earlier.unwrap_or(negated_first);
        /* a negated lane in an earlier product's order, not its own
         * ([`Self::dot_read`]) */
        self.dot_read |= (second || np != nq) && swap != negated_first;
        let (x, y) = if swap { (q, p) } else { (p, q) };
        /* a negated lane CSE'd into an earlier product that is not: the
         * rule's `fneg(fmul(a, b))` is that product in its own order, and
         * the late fusion negates its first factor, `ffma(fneg(a), b, c)`
         * (cel fs fea0's `reflect(-L, N)` after `dot(N, L)`, gm2_fsarith_5:
         * `FMA.v2f16 r8, r3.neg.h11, r0.h11, r7.neg.h00` of N and L). Only
         * where the earlier dot stands before this one in Mesa too
         * ([`Self::dot_kept`]); else the walk's order, as before */
        if found.is_some_and(|(k, _)| self.dot_kept(m, k)) && np != nq {
            if let (Some((Alu::Fneg, [b, ..])), Val::Lane(n, _)) = (self.alu_of(y), y) {
                let at = self.origin[n as usize] as usize;
                if let Ok(na) = self.node(Alu::Fneg, [x, Val::Undef, Val::Undef], at) {
                    return (na, b);
                }
            }
        }
        (x, y)
    }

    /// The dot product that made node `k` is held in a local the shader
    /// reads more than once (`float ndl = dot(N, L)`, read by a `max` and
    /// by an `if`'s compare): GLSL's tree grafting moves only a value read
    /// once into its reader's expression, so this dot stays in its own
    /// statement, before every later one, and the walk's order of the two
    /// dots is Mesa's. A dot read once may be grafted behind a later one
    /// (tests/mali_lower6_dot.rs `the_plain_dot_written_first_keeps_its_own_order`).
    fn dot_kept(&self, m: &Module<'_>, k: usize) -> bool {
        let dot = ir::ValueId(self.origin[k] as u32);
        if !matches!(m.def(dot), Some(ir::Op::Alu(AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _))) {
            return false;
        }
        let live = |i: usize| self.ir_live.get(i).copied().unwrap_or(false);
        m.instrs.iter().any(|op| match *op {
            ir::Op::StoreLocal { local, index: None, src, .. } if src.val == dot => {
                let loads = m.instrs.iter().enumerate().filter(|&(i, o)| {
                    matches!(*o, ir::Op::LoadLocal { local: l, index: None, .. } if l == local) && live(i)
                });
                loads.count() > 1
            }
            _ => false,
        })
    }

    /// Node `n` is one lane of a vector operation: its IR instruction made
    /// another node of the same operation (the lanes [`Self::alu32`] wrote
    /// out; the IR's width table is no answer, a scalar conversion has no
    /// width there). Mesa's linker runs before `nir_lower_alu_width` and
    /// sees the vector, which is unmovable (nir_opt_varyings.c:3845-3848,
    /// motion.rs). Lanes CSE'd into one node read as a scalar.
    pub(in super::super) fn is_vector_node(&self, n: u16) -> bool {
        let (at, kind) = (self.origin[n as usize], self.nir.nodes[n as usize].kind);
        (0..self.nir.n).any(|k| k != n as usize && self.origin[k] == at && self.nir.nodes[k].kind == kind)
    }

    pub(super) fn is_const(&self, v: Val, bits: &[u32]) -> bool {
        matches!(v, Val::Const(b) if bits.contains(&b))
    }

    pub(super) fn alu_of(&self, v: Val) -> Option<(Alu, [Val; 3])> {
        match v {
            Val::Lane(n, _) => match self.nir.nodes[n as usize] {
                NirNode { kind: Kind::Alu(a), src, width: 1, .. } => Some((a, src)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The node equal to `nd` that `nir_opt_cse` replaces it by: one in
    /// the current block or a block dominating it. An equal node of a block
    /// that does not dominate the current one is no source: a kept loop's
    /// body does not dominate its exit, so `fract(3.0 * d)` after the loop
    /// is not the body's (gm2_intloop_uniform_fs; plan #367 lower-train-4,
    /// docs/notes/mali-loop-fp16.md).
    pub(super) fn cse_node(&self, nd: &NirNode) -> Option<usize> {
        let cur = self.nir.cur;
        (0..self.nir.n).find(|&i| self.nir.nodes[i] == *nd && self.nir.dominates(self.nir.block[i], cur))
    }

    /// A scalar 16-bit node, CSE'd (`nir_opt_cse`), made by IR instruction
    /// `at`.
    pub(super) fn node(&mut self, op: Alu, src: [Val; 3], at: usize) -> Result<Val, MaliError> {
        let nd = NirNode { kind: Kind::Alu(op), src, bits: 16, width: 1 };
        if let Some(i) = self.cse_node(&nd) {
            return Ok(Val::Lane(i as u16, 0));
        }
        let id = self.nir.push_node(nd)?;
        self.origin[id as usize] = at as u16;
        Ok(Val::Lane(id, 0))
    }

    /// Lane `v` is one the walk made alone from a split pair ([`Fs::split`]).
    pub(super) fn is_split(&self, v: Val) -> bool {
        v != Val::Undef && self.split[..self.nsplit].contains(&v)
    }

    /// Lane `v` is a product the late fusion leaves apart from its sum
    /// ([`Fs::unfused`]).
    pub(super) fn is_unfused(&self, v: Val) -> bool {
        v != Val::Undef && self.unfused[..self.nunfused].contains(&v)
    }

    /// Lane `v` is a select of an inlined call's return slot
    /// ([`Fs::retsel`]).
    pub(super) fn is_retsel(&self, v: Val) -> bool {
        matches!(v, Val::Lane(n, 0) if self.retsel[..self.nretsel].contains(&n))
    }

    /// Lane `v` is a lane of a local vector's select ([`Fs::vsel`]).
    pub(super) fn is_vsel(&self, v: Val) -> bool {
        v != Val::Undef && self.vsel[..self.nvsel].contains(&v)
    }

    /// Operand `v` of an fp16 operation the walk folds away: a varying's
    /// lane is marked [`Fs::folded`].
    pub(super) fn fold(&mut self, v: Val) -> Val {
        if let Some((loc, c)) = self.input_lane(v) {
            if let Some(m) = self.folded.get_mut(loc as usize) {
                *m |= 1 << (c & 3);
            }
        }
        v
    }
}
