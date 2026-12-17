// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The operand of a mediump fragment shader's float compare with an
//! integer's float when it is a varying's lane narrowed alone (plan #494
//! item `fix-c1-fcmpint`, contract F-CMPINT).
//!
//! The compare is fp32: lower_precision lowers no conversion from an
//! integer, so the mediump varying's lane, narrowed where it is read
//! (`f2fmp` of the fp32 load), is widened again at the edge of the lowered
//! tree. NIR then reads the load itself: `f2f32(f2fmp(a@32))` is `a`
//! (nir_opt_algebraic.py:1991). No `F16_TO_F32` is made, and the narrowing
//! stays for its other readers.
//!
//! References (`tests/mali_c1_fcmpint.rs`): `deqp_c1_fcmpint_eq`, `vec4(j
//! == float(l) ? 1.0 : 0.0)`: `S32_TO_F32 r0, u2.w0`, `LD_VAR_BUF_IMM.f32
//! @r1`, `FCMP_OR.f32.eq.m1 r0, r1^, r0^, 0x0`; `deqp_c1_fcmpint_le`, its
//! `<=`: `FCMP_OR.f32.ge.m1`. The case it is cut from is
//! `deqp_fsint3_basic91` (dEQP-GLES2.functional.fragment_ops.interaction.
//! basic_shader.91), `vec4(c, o, c, n) == vec4(m, l, a, k)` with `c` a
//! mediump varying and `a` an int uniform: lane 2 is `c == float(a)`.

use super::*;

/// The fp32 lane a compare with an integer's float reads for `v`, a
/// mediump generic varying's lane narrowed alone: the fp32 load's lane,
/// whether the walk holds `v` as that lane (the narrowing not made yet) or
/// as its `f2f16`. `None` for any other value.
pub(super) fn lane32(f: &Fs<'_>, v: Val) -> Option<Val> {
    let w = match f.alu_of(v) {
        Some((Alu::F2f16, [w, ..])) => w,
        _ => v,
    };
    (f.varying_lane(w) && !f.hp_lane(w)).then_some(w)
}
