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

use super::{gen, op, Arg, NirOp, Of, PassError, Site, Val, MINMAX, NO_OVERLOAD};

pub(super) const NAME: &str = "clamp";

/// Which of its two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `clamp(x, 0.0, 1.0)`: a saturate after `do_algebraic`.
    Sat,
    /// `clamp(x, 0.0, b)`, `b` a constant below 1.0 in every lane:
    /// `sat(min(x, b))` (opt_algebraic.cpp:331-335).
    SatMin,
    /// `clamp(x, b, 1.0)`, `b` a constant above 0.0 in every lane:
    /// `sat(max(x, b))` (:349-353).
    SatMax,
    /// Other bounds, constants or not: `min(max(x, minVal), maxVal)`.
    MinMax,
    /// The same of ints or uints (ES 3.00); no saturate.
    Ints { signed: bool },
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x, lo, hi] if x.width == width && gen(lo, width) && hi.width == lo.width => {
            if x.minmax {
                return Err("a call to clamp of a min or max (GLSL's do_minmax_prune and do_rebalance_tree)");
            }
            if x.of != Of::Float {
                let signed = x.of == Of::Int;
                /* two constants meet in do_minmax_prune, which keeps the
                 * tree where the low one is below the high one in every
                 * lane (opt_minmax.cpp:401-426) */
                if let (Some(l), Some(h)) = (lo.bits, hi.bits) {
                    let n = usize::from(lo.width);
                    let below = |(&l, &h): (&u32, &u32)| if signed { (l as i32) < h as i32 } else { l < h };
                    if !l[..n].iter().zip(&h[..n]).all(below) {
                        return Err("a call to clamp of ints whose constant bounds are not in order \
                                    (GLSL's do_minmax_prune drops an operand)");
                    }
                }
                return Ok(Kind::Ints { signed });
            }
            let all = |a: &Arg, v: f32| a.konst.is_some_and(|k| k[..a.width as usize].iter().all(|&c| c == v));
            let n = usize::from(lo.width);
            if let (Some(l), Some(h)) = (lo.konst, hi.konst) {
                /* do_minmax_prune drops the `max` where the low bound is
                 * below the high one in no lane (opt_minmax.cpp:341-346) */
                if !l[..n].iter().zip(&h[..n]).any(|(l, h)| l < h) {
                    return Err("a call to clamp whose constant bounds are not in order (GLSL's do_minmax_prune \
                                drops an operand)");
                }
            }
            let every = |a: &Arg, f: fn(f32) -> bool| a.konst.is_some_and(|k| k[..n].iter().all(|&c| f(c)));
            /* is_zero and is_one compare as floats: -0.0 is zero */
            Ok(match (all(lo, 0.0), all(hi, 1.0)) {
                (true, true) => Kind::Sat,
                (true, false) if every(hi, |c| c < 1.0) => Kind::SatMin,
                (false, true) if every(lo, |c| c > 0.0) => Kind::SatMax,
                _ => Kind::MinMax,
            })
        }
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(kind: Kind, k: usize) -> u8 {
    match (kind, k) {
        (Kind::Sat, 1 | 2) | (Kind::SatMin, 1) | (Kind::SatMax, 2) => 0,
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
        Kind::SatMin | Kind::SatMax => {
            let (o, k) = if kind == Kind::SatMin { (NirOp::Fmin, 2) } else { (NirOp::Fmax, 1) };
            let (x, bound) = (s.param(0)?, s.param(k)?);
            let m = op(s, o, MINMAX, &[x, bound])?;
            op(s, NirOp::Fsat, MINMAX, &[m])
        }
        Kind::MinMax => {
            let (x, lo) = (s.param(0)?, s.param(1)?);
            let m = op(s, NirOp::Fmax, MINMAX, &[x, lo])?;
            let hi = s.param(2)?;
            op(s, NirOp::Fmin, MINMAX, &[m, hi])
        }
        Kind::Ints { signed } => {
            let (max, min) = if signed { (NirOp::Imax, NirOp::Imin) } else { (NirOp::Umax, NirOp::Umin) };
            let (x, lo) = (s.param(0)?, s.param(1)?);
            let m = op(s, max, 0, &[x, lo])?;
            let hi = s.param(2)?;
            op(s, min, 0, &[m, hi])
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
        refused(SHC_STAGE_VERTEX, &vs("gl_Position = clamp(max(a, u), 0.0, 1.0);"), "a call to clamp of a min or max");
        refused(
            SHC_STAGE_VERTEX,
            &vs("gl_Position = clamp(a, 2.0, 0.0);"),
            "a call to clamp whose constant bounds are not in order",
        );
    }
}
