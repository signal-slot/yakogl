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

/// What is made of a `min` or `max`'s two operands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Keep {
    /// The operation.
    Both,
    /// The operation with its operands the other way round.
    Swapped,
    /// This operand alone.
    Operand(u8),
}

/// What GLSL's passes leave of a `min` or `max` (from_ir/minmax.rs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Form {
    pub keep: Keep,
    /// A saturate of that.
    pub sat: bool,
}

impl Form {
    /// The operation as the source has it.
    pub const MADE: Form = Form { keep: Keep::Both, sat: false };
}

/// Which body: the operations' type, and what is left of the two.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind {
    max_op: NirOp,
    min_op: NirOp,
    ctrl: u8,
    max: Form,
    min: Form,
}

impl Kind {
    fn new(max_op: NirOp, min_op: NirOp, ctrl: u8) -> Kind {
        Kind { max_op, min_op, ctrl, max: Form::MADE, min: Form::MADE }
    }

    /// The body with this left of its `max` and its `min`.
    pub(in super::super) fn of(self, max: Form, min: Form) -> Kind {
        Kind { max, min, ..self }
    }
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x, lo, hi] if x.width == width && gen(lo, width) && hi.width == lo.width => Ok(match x.of {
            Of::Float => Kind::new(NirOp::Fmax, NirOp::Fmin, MINMAX),
            /* ES 3.00 */
            Of::Int => Kind::new(NirOp::Imax, NirOp::Imin, 0),
            _ => Kind::new(NirOp::Umax, NirOp::Umin, 0),
        }),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_kind: Kind, _k: usize) -> u8 {
    1
}

/// The operation `o` with `form` left of it, over what `operand` makes.
fn left<S: Site>(
    s: &mut S,
    o: NirOp,
    ctrl: u8,
    form: Form,
    mut operand: impl FnMut(&mut S, u8) -> Result<Val, PassError>,
) -> Result<Val, PassError> {
    let v = match form.keep {
        Keep::Operand(k) => operand(s, k)?,
        k => {
            let first = u8::from(k == Keep::Swapped);
            let (a, b) = (operand(s, first)?, operand(s, 1 - first)?);
            op(s, o, ctrl, &[a, b])?
        }
    };
    if form.sat {
        op(s, NirOp::Fsat, ctrl, &[v])
    } else {
        Ok(v)
    }
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let Kind { max_op, min_op, ctrl, max, min } = kind;
    left(s, min_op, ctrl, min, |s, k| match k {
        0 => left(s, max_op, ctrl, max, |s, k| s.param(usize::from(k))),
        _ => s.param(2),
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::from_ir_tests::{refused, vs};
    use crate::shaderc::SHC_STAGE_VERTEX;

    /// Bounds that leave a constant alone, in a product (from_ir/minmax.rs).
    #[test]
    fn bounds_out_of_order_are_refused_by_name() {
        refused(SHC_STAGE_VERTEX, &vs("gl_Position = u * clamp(a, 2.0, 0.0);"), "leaves a constant");
    }
}
