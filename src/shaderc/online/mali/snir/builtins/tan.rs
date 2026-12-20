// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of tan)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `tan(theta)`: `return sin(theta) / cos(theta);`
//! (builtin_functions.cpp:6511-6519), glsl_to_nir's `fsin`, `fcos` and
//! `fdiv` (glsl_to_nir.cpp:2279-2280, :2423-2425).

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "tan";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [theta] if theta.width == width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`: once in sin, once in cos.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    2
}

/// Build the body at `s`: `div(sin(theta), cos(theta))`, each operand a
/// whole subtree in order, each with its own copy of the argument.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let theta = s.param(0)?;
    let sin = op(s, NirOp::Fsin, 0, &[theta])?;
    let theta = s.param(0)?;
    let cos = op(s, NirOp::Fcos, 0, &[theta])?;
    op(s, NirOp::Fdiv, 0, &[sin, cos])
}
