// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `faceforward` and `pow` of a fragment shader's lanes.

use super::*;

/// One lane of `faceforward(N, I, Nref)`'s select, the front end's
/// `bcsel(flt(dot(Nref, I), 0.0), N, fneg(N))` (builtin_call.rs), on mask
/// `c` with sides `y` and `z`: None when the sides are not `N` and its
/// negation.
pub(super) fn ffwd_select(f: &mut Fs<'_>, c: Val, y: Val, z: Val, at: usize) -> Result<Option<Val>, MaliError> {
    let Some((Alu::Fneg, [n, ..])) = f.alu_of(z) else { return Ok(None) };
    if n != y {
        return Ok(None);
    }
    /* (a highp `faceforward` in a mediump shader is the island's fp32
     * select, `CSEL.u32` narrowed at the colour's store
     * (deqp_arith_op_geometric_faceforward_fs_highp), which [`Fs::hp32`]
     * does not take: refused as before) */
    /* a mediump `faceforward` of scalars: the dot is one product. Of a
     * vector, Mesa's `flt(fadd(a, b), 0.0)` is `flt(a, fneg(b))`
     * (nir_opt_algebraic.py) before the dot's last sum fuses, and its two
     * products are no pair (deqp_fsarx_af_faceforward_vec2's
     * `FCMP_OR.v2f16.lt.m1 r2, r2^.h00, r3^.neg.h00`), which the pair
     * graph's mates do not draw: refused as before */
    if f.mask16(c) && scalar_dot(f, c) {
        return f.node(Alu::Bcsel, [c, y, z], at).map(Some);
    }
    Ok(None)
}

/// Mask `c` is `flt(fmul(a, b), 0.0)`: the compare of a one-component dot.
fn scalar_dot(f: &Fs<'_>, c: Val) -> bool {
    let Some((Alu::Fcmp(Cmpf::Lt), [d, Val::Const(0), _])) = f.alu_of(c) else { return false };
    matches!(f.alu_of(d), Some((Alu::Fmul, _)))
}

/// `v` is a 16-bit [`ffwd_select`] lane on its own fp16 compare: a lane of
/// the colour's pair graph as [`super::lane_tree`]'s `Bcsel` arm draws it.
pub(super) fn ffwd_lane(f: &Fs<'_>, v: Val) -> bool {
    let Val::Lane(n, _) = v else { return false };
    let Some((Alu::Bcsel, [m, t, e])) = f.alu_of(v) else { return false };
    f.nir.nodes[n as usize].bits == 16
        && f.mask16(m)
        && matches!(f.alu_of(m), Some((Alu::Fcmp(_), _)))
        && matches!(f.alu_of(e), Some((Alu::Fneg, [x, ..])) if x == t)
}

/// IR select `s` is the front end's `faceforward`: `bcsel(flt(d, 0.0), n,
/// fneg(n))` of `d` a dot product (`fmul` of scalars) (builtin_call.rs). GLSL's `faceforward` is `ir_triop_csel`
/// (builtin_functions.cpp `_faceforward`), an expression of its statement,
/// not a `?:`'s `conditional_tmp` and its `if` ([`order_keys`]).
pub(super) fn ffwd_ir(m: &Module<'_>, s: &[ir::Src; 3]) -> bool {
    let neg = matches!(m.def(s[2].val), Some(ir::Op::Alu(AluOp::Fneg, [x, ..])) if x.val == s[1].val);
    let dot = |v: ir::ValueId| {
        matches!(m.def(v), Some(ir::Op::Alu(AluOp::Fmul | AluOp::Fdot2 | AluOp::Fdot3 | AluOp::Fdot4, _)))
    };
    let zero = |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(c)) if c.iter().all(|&b| b == 0));
    let lt = matches!(m.def(s[0].val), Some(ir::Op::Alu(AluOp::Flt, [d, z, _])) if dot(d.val) && zero(z.val));
    neg && lt
}
