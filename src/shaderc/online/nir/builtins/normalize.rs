// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of normalize)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `x * rsq(dot(x, x))` of a vector, `sign(x)` of a float
//! (builtin_functions.cpp:7176-7187).

use super::{dot, op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "normalize";

/// Which of its two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `x * rsq(dot(x, x))` of a vector.
    Vector,
    /// `sign(x)` of a float (:7180-7181).
    Float,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if (2..=4).contains(&x.width) && x.width == width => {
            /* `c * (x * rsq(..))`: reassociate_constant follows a product
             * in x (opt_algebraic.cpp:175-226) */
            if x.product && scaled {
                return Err("a call to normalize of a product, in a product with a constant (GLSL's \
                            reassociate_constant moves the constant into it)");
            }
            Ok(Kind::Vector)
        }
        [x] if width == 1 && x.width == 1 => Ok(Kind::Float),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(kind: Kind, _k: usize) -> u8 {
    match kind {
        Kind::Vector => 3,
        Kind::Float => 1,
    }
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let x = s.param(0)?;
    if kind == Kind::Float {
        return op(s, NirOp::Fsign, 0, &[x]);
    }
    let (a, b) = (s.param(0)?, s.param(0)?);
    let d = dot(s, a, b)?;
    let r = op(s, NirOp::Frsq, 0, &[d])?;
    op(s, NirOp::Fmul, 0, &[x, r])
}

#[cfg(test)]
mod tests {
    use super::super::super::from_ir_tests::{refused, vs};
    use crate::shaderc::SHC_STAGE_VERTEX;

    /// The overloads and arguments refused by name.
    #[test]
    fn shapes_outside_the_rules_are_refused_by_name() {
        refused(SHC_STAGE_VERTEX, &vs("gl_Position = 2.0 * normalize(a * u);"), "a call to normalize of a product");
    }
}
