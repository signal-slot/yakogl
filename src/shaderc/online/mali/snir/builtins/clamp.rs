// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of clamp)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (clamp)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `clamp(x, minVal, maxVal)`: `min(max(x, minVal), maxVal)`
//! (builtin_functions.cpp:6709-6720, ir_builder.cpp:211-214).

use super::{gen, op, Arg, NirOp, PassError, Site, Val, MINMAX, NO_OVERLOAD};

pub(super) const NAME: &str = "clamp";

/// Which of its two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `clamp(x, 0.0, 1.0)`: a saturate after `do_algebraic`.
    Sat,
    /// Bounds that are no constants: `min(max(x, minVal), maxVal)`.
    MinMax,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x, lo, hi] if x.width == width && gen(lo, width) && hi.width == lo.width => {
            if x.minmax {
                return Err("a call to clamp of a min or max (GLSL's do_minmax_prune and do_rebalance_tree)");
            }
            let all = |a: &Arg, v: f32| a.konst.is_some_and(|k| k[..a.width as usize].iter().all(|&c| c == v));
            match (lo.konst, hi.konst) {
                /* is_zero and is_one compare as floats: -0.0 is zero */
                _ if all(lo, 0.0) && all(hi, 1.0) => Ok(Kind::Sat),
                (None, None) => Ok(Kind::MinMax),
                _ => Err("a call to clamp with constant bounds other than 0.0 and 1.0 (GLSL's \
                          do_minmax_prune and saturate rules)"),
            }
        }
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(kind: Kind, k: usize) -> u8 {
    match (kind, k) {
        (Kind::Sat, 1 | 2) => 0,
        _ => 1,
    }
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    match kind {
        Kind::Sat => {
            let x = s.param(0)?;
            op(s, NirOp::Fsat, MINMAX, &[x])
        }
        Kind::MinMax => {
            let (x, lo) = (s.param(0)?, s.param(1)?);
            let m = op(s, NirOp::Fmax, MINMAX, &[x, lo])?;
            let hi = s.param(2)?;
            op(s, NirOp::Fmin, MINMAX, &[m, hi])
        }
    }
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
            &vs("gl_Position = clamp(a, 0.0, u.x);"),
            "a call to clamp with constant bounds other",
        );
        refused(SHC_STAGE_VERTEX, &vs("gl_Position = clamp(max(a, u), 0.0, 1.0);"), "a call to clamp of a min or max");
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = clamp(a, 0.0, 2.0);"),
            "a call to clamp with constant bounds other",
        );
    }
}
