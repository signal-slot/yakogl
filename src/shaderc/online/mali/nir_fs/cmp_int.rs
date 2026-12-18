// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A vector `==` of floats that one constant lane decides, in a fragment
//! shader: dEQP's `if (vec4(c, o, c, n) == vec4(m, l, a, k))` with `o` and
//! `l` the constants 4 and 0 (fragment_ops.interaction.basic_shader.91,
//! tools/mali/testdata/deqp_fsint3_basic91). `all(a == b)` is one GLSL IR
//! operation that `nir_lower_alu_width`'s `lower_reduction` scalarises
//! into `iand`s of each lane's `feq`; constant folding makes the constant
//! lane's `feq` false and `iand(a, false)` false, so no lane's compare is
//! left: Mesa 26.2.1's program for the case has neither the `FCMP` of the
//! varying `c` with `float(a)` (a lane narrowed alone against an integer's
//! float, which [`instr_float`] refuses: no reference draws that compare)
//! nor the `S32_TO_F32` it would read, and the `if` is its `else` side.
//!
//! The lane walk of [`instr_float`] takes the lanes in order and refuses
//! the whole operation at the first lane it has no form for, before the
//! reduction sees the false lane. [`false_lane`] is asked first.

use super::*;

/// The lanes of the float `==` `id` (operation `a`, sources `s`) when a
/// lane of two unequal constants decides it: every lane false. Only for a
/// compare of two or more lanes whose live readers are all `all(..)`
/// reductions over its lanes in place (`Ball`, the `==` of two vectors),
/// each of which then reads the false lane; a lane-wise reader (`equal()`)
/// keeps the other lanes' compares, so the walk draws them.
pub(super) fn false_lane(
    f: &Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    a: AluOp,
    s: &[ir::Src],
    vals: &[[Val; 4]],
) -> Option<[Val; 4]> {
    let w = width_of(m, ir::ValueId(id.0)).min(4);
    if a != AluOp::Feq || w < 2 {
        return None;
    }
    let v = ir::ValueId(id.0);
    let mut reduced = false;
    for (i, op) in m.instrs.iter().enumerate() {
        let mut reads = false;
        op.for_each_src(|x| reads |= x.val == v);
        if !reads || !f.ir_live.get(i).copied().unwrap_or(false) {
            continue;
        }
        match op {
            ir::Op::Alu(AluOp::Ball, r) if (0..w).all(|k| r[0].swizzle[k] as usize == k) => reduced = true,
            _ => return None,
        }
    }
    let decided = (0..w).any(|i| {
        let (x, y) = (lane(vals, s[0], i), lane(vals, s[1], i));
        matches!((x, y), (Val::Const(_), Val::Const(_))) && nir::fold_int(a, x, y) == Some(Val::Const(0))
    });
    (reduced && decided).then_some([Val::Const(0); 4])
}
