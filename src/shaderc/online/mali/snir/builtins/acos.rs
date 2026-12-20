// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_acos)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `acos(x)`: GLSL's `ir_unop_acos` (builtin_functions.cpp:6509, `UNOPA`),
//! which glsl_to_nir makes with `nir_acos` (glsl_to_nir.cpp:2367-2369,
//! nir_builtin_builder.c:239-248): `nir_fsub_imm(M_PI_2f, build_asin(x,
//! false))` at 32 bits, a lowered call's parameter widened first and the
//! result narrowed (asin.rs [`super::asin::promoted`]).

use super::asin::{build_asin, promoted};
use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "acos";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => Ok(Kind),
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
    promoted(s, x, |s, x| {
        /* nir_fsub_imm(b, M_PI_2f, build_asin(b, x, false)): the body first */
        let a = build_asin(s, x, false)?;
        let k = s.nir_imm(f64::from(core::f32::consts::FRAC_PI_2), a)?;
        op(s, NirOp::Fsub, 0, &[k, a])
    })
}
