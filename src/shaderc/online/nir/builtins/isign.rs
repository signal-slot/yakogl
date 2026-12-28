// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of sign)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `sign(x)` of an int (ES 3.00): `ir_unop_sign` of x's type
//! (builtin_functions.cpp `UNOP(sign, ...)`), glsl_to_nir's `isign`. The
//! front end has no such operation and makes `min(max(x, -1), 1)`
//! (builtin_call.rs `integer_common`); a float's is one opcode of it too
//! (call.rs `one_opcode`).

use super::{op, Arg, NirOp, Of, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "sign";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width && x.of == Of::Int => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let x = s.param(0)?;
    op(s, NirOp::Isign, 0, &[x])
}
