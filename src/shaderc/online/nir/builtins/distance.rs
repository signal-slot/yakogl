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

use super::{dot, op, Arg, NirOp, PassError, Site, Val, VarId, KONST_ARG, NO_OVERLOAD};

pub(super) const NAME: &str = "distance";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    /* a difference of two constants is one */
    if args.iter().all(|a| a.konst.is_some()) {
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

/// `p = p0 - p1` of vectors, the body's first statement.
pub(super) fn first<S: Site>(s: &mut S) -> Result<VarId, PassError> {
    let n = s.arg_width(0);
    s.temp(n, difference)
}

fn difference<S: Site>(s: &mut S) -> Result<Val, PassError> {
    let (p0, p1) = (s.param(0)?, s.param(1)?);
    op(s, NirOp::Fsub, 0, &[p0, p1])
}

/// Build the body at `s`: the call's value. Of vectors, `p` is a
/// temporary of the body (builtin_functions.cpp:7141-7145) read twice, a
/// statement of its own.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    if s.arg_width(0) == 1 {
        s.expression();
        let d = difference(s)?;
        return op(s, NirOp::Fabs, 0, &[d]);
    }
    let p = first(s)?;
    s.expression();
    let (a, b) = (s.read(p)?, s.read(p)?);
    let d = dot(s, a, b)?;
    op(s, NirOp::Fsqrt, 0, &[d])
}

#[cfg(test)]
mod tests {
    use super::super::Of;
    use super::*;

    /// GLSL folds a call of constants before its body is asked for; one that
    /// is asked for all the same is refused, as a difference it would fold.
    #[test]
    fn two_constants_are_refused_and_one_is_taken() {
        let arg = |konst| Arg { width: 2, of: Of::Float, konst, bits: None, product: false, minmax: false };
        let (k, x) = (arg(Some([0.5, 1.0, 0.0, 0.0])), arg(None));
        assert_eq!(plan(1, &[k, k], false), Err(KONST_ARG));
        for args in [[k, x], [x, k], [x, x]] {
            assert_eq!(plan(1, &args, false), Ok(Kind));
        }
    }
}
