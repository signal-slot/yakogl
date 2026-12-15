// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A float compare of an integer's float with a varying's lane (plan #494
//! item `fix-c1-fcmpint`, tipmeasure-c1 contract F-CMPINT), an arm of
//! [`instr_float`]'s fp32 compare.

use super::*;

/// The fp32 operand of a compare with an integer's float for `v`, a
/// mediump varying's lane as the load gives it (a 32-bit input lane): the
/// lane rounded through fp16 and widened again, `f2f32(f2fmp(c))`. The
/// varying is mediump, so GLSL's lower_precision reads it as `f2fmp`; the
/// compare is not lowered (no conversion from an integer is), so the read
/// is widened at the edge of the lowered tree as a computed fp16 operand
/// is (`F16_TO_F32`, [`Fs::widen_local`]). basic_shader.91's `vec4(c, o,
/// c, n) == vec4(m, l, a, k)` holds `c == float(a)` (deqp_fsint3_basic91's
/// SSA NIR: `16 %77 = f2fmp %76`, `32 %78 = f2f32 %77`, then
/// `ball_fequal4`); the compare is dead there, its `if` false
/// ([`and_false`]). `None` for any other operand.
pub(super) fn varying_lane(f: &mut Fs<'_>, v: Val, at: usize) -> Result<Option<Val>, MaliError> {
    if f.input_lane(v).is_none() {
        return Ok(None);
    }
    let u = Val::Undef;
    let h = f.node16(Alu::F2f16, [v, u, u], 1, at)?;
    f.widen_local(h).map(Some)
}

/// A boolean reduction's `iand` with a constant false lane: `iand(a, 0)`
/// is `0` (nir_opt_algebraic.py), so `vec4(c, o, c, n) == vec4(m, l, a,
/// k)`, whose `o == l` and `n == k` the front end folds to false, is false
/// whatever the compare of `c` with `float(a)` gives, and the `if` on it
/// is dead (deqp_fsint3_basic91 draws neither its compares nor its side).
/// `None` for any other merge.
pub(super) fn and_false(op: Alu, a: Val, b: Val) -> Option<Val> {
    (op == Alu::Iand && (a == Val::Const(0) || b == Val::Const(0))).then_some(Val::Const(0))
}
