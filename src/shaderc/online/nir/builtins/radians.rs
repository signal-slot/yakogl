// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of radians)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `radians(degrees)`: `ret(mul(degrees, IMM_FP(type, 0.0174532925f)))`
//! (builtin_functions.cpp:6487-6494), glsl_to_nir's `fmul` of the parameter
//! and a float `ir_constant` read broadcast.

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "radians";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// Mesa's literal `0.0174532925f`, as the f32 it is.
const FACTOR: f32 = 0.017_453_292;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => {
            /* `c * radians(x)` or `radians(x * y)`: do_algebraic's
             * reassociate_constant follows the body's product into the
             * other one (opt_algebraic.cpp:175-226), not modelled */
            if scaled || x.product {
                return Err(super::REASSOC);
            }
            Ok(Kind)
        }
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let x = s.param(0)?;
    let k = s.imm(FACTOR)?;
    op(s, NirOp::Fmul, 0, &[x, k])
}
