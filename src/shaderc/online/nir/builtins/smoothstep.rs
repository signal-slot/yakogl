// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of smoothstep)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (clamp)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `t = sat((x - edge0) / (edge1 - edge0))`, then `t * (t * (3.0 - 2.0 *
//! t))` (builtin_functions.cpp:6804-6824; the clamp is a saturate).

use super::{gen, op, Arg, NirOp, PassError, Site, Val, VarId, MINMAX, NO_OVERLOAD};

pub(super) const NAME: &str = "smoothstep";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [e0, e1, x] if x.width == width && gen(e0, width) && e1.width == e0.width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, k: usize) -> u8 {
    if k == 0 {
        2
    } else {
        1
    }
}

/// `t = clamp((x - e0) / (e1 - e0), 0.0, 1.0)`, the body's first statement:
/// `t` is of x's type, the call's.
pub(super) fn first<S: Site>(s: &mut S, width: u8) -> Result<VarId, PassError> {
    s.temp(width, |s| {
        let (x, e0) = (s.param(2)?, s.param(0)?);
        let a = op(s, NirOp::Fsub, 0, &[x, e0])?;
        let (e1, e0) = (s.param(1)?, s.param(0)?);
        let b = op(s, NirOp::Fsub, 0, &[e1, e0])?;
        let q = op(s, NirOp::Fdiv, 0, &[a, b])?;
        /* `clamp(q, 0.0, 1.0)` of ir_builder (min2(max2(..)),
         * builtin_functions.cpp's smoothstep); GLSL's saturate
         * rule does not take the fp16 constants of a lowered
         * body (Mesa's print of a mediump smoothstep) */
        if s.lowered() {
            let zero = s.imm(0.0)?;
            let m = op(s, NirOp::Fmax, MINMAX, &[q, zero])?;
            let one = s.imm(1.0)?;
            return op(s, NirOp::Fmin, MINMAX, &[m, one]);
        }
        op(s, NirOp::Fsat, MINMAX, &[q])
    })
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, width: u8) -> Result<Val, PassError> {
    let t = first(s, width)?;
    s.expression();
    let (t0, t1) = (s.read(t)?, s.read(t)?);
    let three = s.imm(3.0)?;
    let two = s.imm(2.0)?;
    let t2 = s.read(t)?;
    let m = op(s, NirOp::Fmul, 0, &[two, t2])?;
    let d = op(s, NirOp::Fsub, 0, &[three, m])?;
    let m = op(s, NirOp::Fmul, 0, &[t1, d])?;
    op(s, NirOp::Fmul, 0, &[t0, m])
}
