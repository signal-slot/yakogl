// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_acos)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc. (nir_builtin_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `acos(x)`: GLSL's `ir_unop_acos` (builtin_functions.cpp:6509), which
//! glsl_to_nir makes with `nir_acos` (glsl_to_nir.cpp:2367-2369,
//! nir_builtin_builder.c:239-248).

use super::asin::build_asin;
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
    acos(s, x)
}

/// `nir_acos` of `x`: of a 16-bit `x`, `nir_f2f16(nir_acos(nir_f2f32(x)))`
/// as asin's; else `nir_fsub_imm(M_PI_2f, build_asin(x, false))`, the
/// argument made first, then the constant at its bit size.
fn acos<S: Site>(s: &mut S, x: Val) -> Result<Val, PassError> {
    if s.lowered() {
        let wide = op(s, NirOp::F2f32, 0, &[x])?;
        let r = acos32(s, wide)?;
        return op(s, NirOp::F2f16, 0, &[r]);
    }
    acos32(s, x)
}

/// `nir_acos` of a 32-bit `x`.
fn acos32<S: Site>(s: &mut S, x: Val) -> Result<Val, PassError> {
    let r = build_asin(s, x, false)?;
    let half_pi = s.nir_imm(f64::from(core::f32::consts::FRAC_PI_2), r)?;
    op(s, NirOp::Fsub, 0, &[half_pi, r])
}
