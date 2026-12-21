// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of distance)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `abs(p0 - p1)` of floats; of vectors `p = p0 - p1`, a temporary, then
//! `sqrt(dot(p, p))` (builtin_functions.cpp:7132-7147).

use super::{dot, op, Arg, NirOp, PassError, Site, Val, KONST_ARG, NO_OVERLOAD};

pub(super) const NAME: &str = "distance";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    if args.iter().any(|a| a.konst.is_some()) {
        return Err(KONST_ARG);
    }
    match args {
        [p0, p1] if width == 1 && (1..=4).contains(&p0.width) && p1.width == p0.width => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value. Of vectors, `p` is a
/// temporary of the body (builtin_functions.cpp:7141-7145) read twice, a
/// statement of its own.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    let n = s.arg_width(0);
    let sub = |s: &mut S| {
        let (p0, p1) = (s.param(0)?, s.param(1)?);
        op(s, NirOp::Fsub, 0, &[p0, p1])
    };
    if n == 1 {
        s.expression();
        let d = sub(s)?;
        return op(s, NirOp::Fabs, 0, &[d]);
    }
    let p = s.temp(n, sub)?;
    s.expression();
    let (a, b) = (s.read(p)?, s.read(p)?);
    let d = dot(s, a, b)?;
    op(s, NirOp::Fsqrt, 0, &[d])
}

#[cfg(test)]
mod tests {
    use super::super::super::from_ir_tests::{refused, vs};
    use crate::shaderc::SHC_STAGE_VERTEX;

    /// The overloads and arguments refused by name.
    #[test]
    fn shapes_outside_the_rules_are_refused_by_name() {
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = vec4(distance(a.xy, vec2(0.5)));"),
            "a call to distance, faceforward",
        );
    }
}
