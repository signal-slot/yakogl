// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A lane of a vector operation on lanes [`vector_mates`] took apart
//! (tipmeasure-c1's contracts F-TAN and F-CF11, plan #494 item
//! fix-c1-fsplitlanes): dEQP's operator harness reads its operands through
//! a swizzle (`in0 = v_in0.yzwx`), the loads' aligned pairs are not the
//! result's, and [`lane_tree`] builds each such lane alone, a half of its
//! mate's pair, before the colour words pair the lanes again.
//!
//! An `add`, `mul`, `fma`, `min` or `max` has its own arms there. Of the
//! other operations, [`split_op`] lets through the ones whose one-lane
//! nodes are Mesa's:
//!
//! - `frcp`, `tan`'s `1.0 / cos(x)` of a vector kernel's lanes: Mesa keeps
//!   each lane's `cos` (and `sin`) at fp32 (`FSIN_TABLE`, `FCOS_TABLE` and
//!   the `FMA` chain), narrows the pairs of the loads (`V2F32_TO_V2F16`)
//!   and takes `FRCP.f16` of each half alone (`r4.h11`, `r4^.h00`), the
//!   colour's pairs `MKVEC.v2i16` of the reciprocals and of the `sin`
//!   halves under one `FMA.v2f16` (deqp_arithres_fsvec_tan_vec4,
//!   deqp_c1_fsplitlanes_tan_mediump_vec2). The same `frcp` of a computed
//!   lane, smoothstep's `1.0 / (e1 - e0)`, is one `FRCP.f16` per lane too
//!   (deqp_c1_fsplitlanes_smoothstep_mediump_vec3);
//! - `fneg`, cross's `-(a.z * b.y)` of a lane alone, a source modifier of
//!   its reader (deqp_arith_op_geometric_cross_fs_mediump: `MKVEC.v2i16
//!   r4, r4^.h0, r5^.h0` of two products, then `FMA.v2f16 r0, r0^, r2^,
//!   r4^.neg`).
//!
//! Where the colour words then read these lanes is the selection's operand
//! gate's to admit (a `vec2` of the reciprocals second in a product, a
//! negated `vec2` an `ffma`'s addend): a form no admitted reference draws
//! stays refused there as `FsOperandForm`. Any other operation (a vector
//! `exp2`, a kernel's `frsq`) keeps the refusal it had here: `Arithmetic`
//! when it reads a kernel ([`raw_transc`]), else `ColourForm`.

use super::*;

/// Lane `v`, when it is a lane of a vector operation other than `add`,
/// `mul`, `fma`, `min` or `max` with a source lane [`vector_mates`] took
/// apart: Ok when [`lane_tree`]'s arms build it as Mesa does (the module's
/// list), else the refusal. Any other lane is Ok, for the arms to take.
pub(super) fn split_op(f: &Fs<'_>, pr: &Pairs, v: Val) -> Result<(), MaliError> {
    let (Val::Lane(n, _), Some((op, s))) = (v, f.alu_of(v)) else { return Ok(()) };
    let apart = |x: Val| matches!(x, Val::Lane(m, 0) if pr.apart.get(m as usize).copied().unwrap_or(false));
    let srcs = &s[..op.arity()];
    if matches!(op, Alu::Fadd | Alu::Fmul | Alu::Ffma | Alu::Fmin | Alu::Fmax)
        || !f.is_vector_node(n)
        || !srcs.iter().any(|&x| apart(x))
    {
        return Ok(());
    }
    match op {
        Alu::Frcp | Alu::Fneg => Ok(()),
        _ if srcs.iter().any(|&x| raw_transc(f, x)) => Err(MaliError::Arithmetic),
        _ => Err(MaliError::ColourForm),
    }
}
