// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The highp `sign` arm of [`instr_builtin`]: Mesa's fp32 sign of a value
//! that is not a constant, in a mediump fragment shader.

use super::*;

/// The lanes of a highp `sign` (`AluOp::Fsign` of IR instruction `id`,
/// operand `s`): `lower_fsign` (nir_opt_algebraic.py:2818), `fsub(b2f(flt(
/// 0.0, a)), b2f(flt(a, 0.0)))` at 32 bits, each `b2f32` folded into its
/// compare's `.f1` result, on the vector before it is scalarised: every
/// lane's `0 < a`, then every lane's `a < 0`, then each lane's `fadd`
/// (deqp_arith_op_common_sign_fs_highp: `FCMP_OR.f32.lt.f1 r1, 0x0, r0`,
/// `FCMP_OR.f32.lt.f1 r0, r0^, 0x0`, `FADD.f32 r0, r1^, r0^.neg`; the
/// vector of deqp_highpfs_hp_sign_vec3). The result is an fp32 lane the
/// colour's store narrows (`FADD.f32 r0.h0, r0^, 0x0.neg`). A constant lane
/// is the front end's fold, not this arm's.
pub(super) fn sign32(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    s: &[ir::Src; 3],
    vals: &[[Val; 4]],
) -> Result<[Val; 4], MaliError> {
    let at = id.0 as usize;
    let u = Val::Undef;
    let zero = Val::Const(0);
    let w = width_of(m, ir::ValueId(id.0));
    let mut xs = [u; 4];
    for (i, x) in xs.iter_mut().enumerate().take(w) {
        *x = lane(vals, s[0], i);
        match *x {
            Val::Undef => return Err({ std::eprintln!("CFTRACE ColourForm {}:{}", file!(), line!()); MaliError::ColourForm }),
            Val::Const(_) => return Err({ std::eprintln!("CFTRACE Arithmetic {}:{}", file!(), line!()); MaliError::Arithmetic }),
            _ => {}
        }
    }
    let mut pos = [u; 4];
    for (p, &x) in pos.iter_mut().zip(&xs).take(w) {
        let c = f.op32(Alu::Fcmp(Cmpf::Lt), [zero, x, u], at)?;
        *p = f.op32(Alu::B2f, [c, u, u], at)?;
    }
    let mut neg = [u; 4];
    for (n, &x) in neg.iter_mut().zip(&xs).take(w) {
        let c = f.op32(Alu::Fcmp(Cmpf::Lt), [x, zero, u], at)?;
        let b = f.op32(Alu::B2f, [c, u, u], at)?;
        *n = f.op32(Alu::Fneg, [b, u, u], at)?;
    }
    let mut out = [u; 4];
    for (i, o) in out.iter_mut().enumerate().take(w) {
        *o = f.op32(Alu::Fadd, [pos[i], neg[i], u], at)?;
    }
    Ok(out)
}

impl Fs<'_> {
    /// `v` is a lane [`sign32`] made: `fadd(b2f(flt(0.0, a)), fneg(b2f(
    /// flt(a, 0.0))))` at 32 bits of a highp `a` ([`Fs::hp32`]). GLSL's
    /// `sign` of a highp value stays highp (lower_precision cannot lower
    /// it), so a mediump variable that takes it narrows it at the store
    /// (`FADD.f32 r0.h0, r0^, 0x0.neg`), as it does the island's
    /// arithmetic. The `b2f`s `lower_fsign` makes later would hide `a`
    /// from [`Fs::hp32`]'s walk over float arithmetic, so [`Fs::hp32`]
    /// takes such a lane as the island's itself.
    pub(super) fn sign32_lane(&self, v: Val) -> bool {
        let zero = Val::Const(0);
        let Some((Alu::Fadd, [p, n, _])) = self.alu_of(v) else { return false };
        let Val::Lane(id, _) = v else { return false };
        if self.nir.nodes[id as usize].bits != 32 {
            return false;
        }
        let cmp = |b: Val| match self.alu_of(b) {
            Some((Alu::B2f, [c, ..])) => self.alu_of(c),
            _ => None,
        };
        let Some((Alu::Fcmp(Cmpf::Lt), [z, a, _])) = cmp(p) else { return false };
        let Some((Alu::Fneg, [q, ..])) = self.alu_of(n) else { return false };
        z == zero && cmp(q) == Some((Alu::Fcmp(Cmpf::Lt), [a, zero, Val::Undef])) && self.hp32(a, 0)
    }
}
