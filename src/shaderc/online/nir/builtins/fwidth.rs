// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of fwidth)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `abs(dFdx(p)) + abs(dFdy(p))` (builtin_functions.cpp:8184-8194).

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "fwidth";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    2
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let p = s.param(0)?;
    let x = s.derivative(false, p)?;
    let x = op(s, NirOp::Fabs, 0, &[x])?;
    let p = s.param(0)?;
    let y = s.derivative(true, p)?;
    let y = op(s, NirOp::Fabs, 0, &[y])?;
    op(s, NirOp::Fadd, 0, &[x, y])
}
