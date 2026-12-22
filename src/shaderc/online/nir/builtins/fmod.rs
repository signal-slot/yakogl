// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of mod)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `mod(x, y)`: `return x % y;`, one `ir_binop_mod` of x's type whose `y`
//! is of that type or a float (builtin_functions.cpp:6672-6677, `binop`),
//! glsl_to_nir's `fmod` (glsl_to_nir.cpp:2431-2434). No GLSL pass rewrites
//! it; `x - y * floor(x / y)` is NIR's, later (nir_opt_algebraic.py
//! `lower_fmod`, which bifrost sets: rules_opt.rs). The file is named for
//! the opcode: `mod` is Rust's keyword.

use super::{gen, op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "mod";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x, y] if x.width == width && gen(y, width) => Ok(Kind),
        _ => Err(NO_OVERLOAD),
    }
}

/// How many times the body reads parameter `k`.
pub(super) fn reads(_: Kind, _k: usize) -> u8 {
    1
}

/// Build the body at `s`: the call's value, a float `y` broadcast.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    s.expression();
    let (x, y) = (s.param(0)?, s.param(1)?);
    op(s, NirOp::Fmod, 0, &[x, y])
}
