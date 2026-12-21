// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `atan(y_over_x)`: GLSL's `ir_unop_atan` (builtin_functions.cpp:6656,
//! `UNOPA`), which glsl_to_nir makes with `nir_atan` (glsl_to_nir.cpp
//! :2370-2371, nir_builtin_builder.c:250-298) at the parameter's own bit
//! size (no widening, unlike asin's). The two-argument `atan(y, x)` is
//! `ir_binop_atan2`, not built here.

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "atan";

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

/// The polynomial's coefficients, highest power first: Mesa's float
/// literals (nir_builtin_builder.c:276-280) `-0.0121323213173444f`,
/// `0.0536813784310406f`, `-0.1173503194786851f`, `0.1938924977115610f`,
/// `-0.3326756418091246f`, `0.9999793128310355f`, as their bits.
const COEFFS: [u32; 6] = [0xbc46_c6a5, 0x3d5b_e101, 0xbdf0_555d, 0x3e46_8bc1, 0xbeaa_5476, 0x3f7f_fea5];

/// Build the body at `s`: the call's value. `nir_atan` in its order: the
/// operands of a call in C as GCC evaluates them, the last first; a
/// constant of a builder helper (`nir_fle_imm`, `nir_ffma_weak_imm2`,
/// nir_builder.h) made inside it, before its operation.
pub(super) fn build<S: Site>(s: &mut S, _: Kind, _width: u8) -> Result<Val, PassError> {
    if s.lowered() {
        /* nir_copysign at 16 bits: the selection has no 16-bit iand and
         * ior rows yet (rows.rs) */
        return Err(super::refused("a mediump atan (nir_copysign's 16-bit iand and ior are not selected yet)"));
    }
    s.expression();
    let y = s.param(0)?;
    let abs = op(s, NirOp::Fabs, 0, &[y])?;
    /* nir_fle_imm(b, abs, 1.0): fge(imm(1.0), abs) */
    let one = s.nir_imm(1.0, abs)?;
    let le_1 = op(s, NirOp::Fge, 0, &[one, abs])?;
    /* nir_bcsel(b, le_1, y, nir_frcp(b, y)) */
    let rcp = op(s, NirOp::Frcp, 0, &[y])?;
    let u = op(s, NirOp::Bcsel, 0, &[le_1, y, rcp])?;
    let x_2 = op(s, NirOp::Fmul, 0, &[u, u])?;
    let mut res = s.nir_imm(f64::from(f32::from_bits(COEFFS[0])), u)?;
    for &c in &COEFFS[1..] {
        /* nir_ffma_weak_imm2(b, res, x_2, c): the constant at res's size */
        let k = s.nir_imm(f64::from(f32::from_bits(c)), res)?;
        res = op(s, NirOp::FfmaWeak, 0, &[res, x_2, k])?;
    }
    /* nir_bcsel(b, le_1, imm(0), imm(-M_PI_2)): the last operand first */
    let neg_half_pi = s.nir_imm(-core::f64::consts::FRAC_PI_2, u)?;
    let zero = s.nir_imm(0.0, u)?;
    let bias = op(s, NirOp::Bcsel, 0, &[le_1, zero, neg_half_pi])?;
    /* nir_ffma_weak(b, nir_fabs(b, u), res, bias) */
    let abs_u = op(s, NirOp::Fabs, 0, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, 0, &[abs_u, res, bias])?;
    /* nir_copysign(b, tmp, y): the integer form (bifrost has integers),
     * the sign mask before the value mask, then ior(iand(tmp, v),
     * iand(y, s)) with its last operand first */
    let bits = s.bits(tmp);
    let masks = 1u64 << (bits - 1);
    let maskv = !masks & (u64::MAX >> (64 - bits));
    let sm = s.nir_imm_int(masks, tmp)?;
    let vm = s.nir_imm_int(maskv, tmp)?;
    let ys = op(s, NirOp::Iand, 0, &[y, sm])?;
    let xv = op(s, NirOp::Iand, 0, &[tmp, vm])?;
    op(s, NirOp::Ior, 0, &[xv, ys])
}
