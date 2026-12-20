// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of step)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `step(edge, x)`: a temporary `t` of x's type, each lane its own
//! assignment `t.i = b2f(x.i >= edge.i)` (`edge` whole when a float),
//! then `t` (builtin_functions.cpp:6758-6801).

use super::{gen, op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "step";

/// The one body, of the call's lanes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind {
    lanes: u8,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [edge, x] if x.width == width && gen(edge, width) => Ok(Kind { lanes: width }),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`: once for each lane's
/// assignment of a vector call, `edge` too when it is a float.
pub(super) fn reads(kind: Kind, _k: usize) -> u8 {
    kind.lanes.max(1)
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, width: u8) -> Result<Val, PassError> {
    /* `t` is of x's type, the call's; `gequal(swizzle(x, i, 1),
     * edge)` reads x first. A lowered body's `b2f` is of its
     * float16 type (lower_precision) */
    let b2f = if s.lowered() { NirOp::B2f16 } else { NirOp::B2f32 };
    let t = s.temp_lanes(width, |s, i| {
        let x = s.param(1)?;
        let x = if width == 1 { x } else { s.swizzle(x, &[i])? };
        let e = s.param(0)?;
        let e = if e.width == 1 { e } else { s.swizzle(e, &[i])? };
        let c = op(s, NirOp::Fge, 0, &[x, e])?;
        op(s, b2f, 0, &[c])
    })?;
    s.expression();
    s.read(t)
}
