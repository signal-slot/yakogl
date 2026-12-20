// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of length)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `sqrt(dot(x, x))` of a vector (builtin_functions.cpp:7121-7129).

use super::{dot, op, Arg, NirOp, PassError, Site, Val};

pub(super) const NAME: &str = "length";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if (2..=4).contains(&x.width) && width == 1 => Ok(Kind),
        _ => Err("a call to length of a float (Mesa's body is sqrt(x * x), not translated yet)"),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize, _width: u8) -> u8 {
    2
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let (a, b) = (s.param(0)?, s.param(0)?);
    let d = dot(s, a, b)?;
    op(s, NirOp::Fsqrt, 0, &[d])
}
