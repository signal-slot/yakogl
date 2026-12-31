// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of mix)
// Upstream: Mesa 26.2.1 src/compiler/glsl/ir_builder.cpp (lrp)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `lrp(x, y, a)` (builtin_functions.cpp:6723-6733), glsl_to_nir's `flrp`
//! (glsl_to_nir.cpp:2576-2577), and, where `a` is a bool or a bvec,
//! `csel(a, y, x)` (`_mix_sel`, :6735-6756), its `bcsel` (:2579-2581).

use super::{gen, op, Arg, NirOp, Of, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "mix";

/// Which of the two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// The interpolation.
    Lrp,
    /// The select: `y` in each lane where `a` is true, `x` where it is not.
    Sel,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        /* a constant of equal lanes is given as one lane (call.rs), which
         * the operation broadcasts */
        [x, y, a] if a.of == Of::Bool && gen(x, width) && gen(y, width) && gen(a, width) => Ok(Kind::Sel),
        [x, y, a] if a.of == Of::Float && x.width == width && y.width == width && gen(a, width) => Ok(Kind::Lrp),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, kind: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    match kind {
        Kind::Lrp => {
            let (x, y, a) = (s.param(0)?, s.param(1)?, s.param(2)?);
            op(s, NirOp::Flrp, 0, &[x, y, a])
        }
        Kind::Sel => {
            let (a, y, x) = (s.param(2)?, s.param(1)?, s.param(0)?);
            op(s, NirOp::Bcsel, 0, &[a, y, x])
        }
    }
}
