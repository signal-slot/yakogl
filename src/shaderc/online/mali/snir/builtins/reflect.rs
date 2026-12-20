// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of reflect)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `I - 2.0 * (dot(N, I) * N)` of vectors (builtin_functions.cpp:7217-7227).

use super::{dot, op, Arg, NirOp, PassError, Site, Val};

pub(super) const NAME: &str = "reflect";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    let vector = |a: &Arg| (2..=4).contains(&a.width) && a.width == width;
    match args {
        [i, n] if vector(i) && vector(n) => {
            /* `2.0 * (dot(N, I) * N)`: reassociate_constant swaps the 2.0
             * with a constant N or a constant inside a product N */
            if n.product || n.konst.is_some() {
                return Err("a call to reflect whose N is a product or a constant (GLSL's reassociate_constant \
                            moves the body's 2.0)");
            }
            Ok(Kind)
        }
        _ => Err("a call to reflect of floats (Mesa's body is not translated yet)"),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize, _width: u8) -> u8 {
    2
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let i = s.param(0)?;
    let two = s.imm(2.0)?;
    let (n, i2) = (s.param(1)?, s.param(0)?);
    let d = dot(s, n, i2)?;
    let n2 = s.param(1)?;
    let m = op(s, NirOp::Fmul, 0, &[d, n2])?;
    let m = op(s, NirOp::Fmul, 0, &[two, m])?;
    op(s, NirOp::Fsub, 0, &[i, m])
}
