// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of atan)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc. (nir_builtin_builder.c, nir_builtin_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `atan(y_over_x)`: `ir_unop_atan` of the parameter (builtin_functions.cpp
//! :6656), which glsl_to_nir makes with `nir_atan` (glsl_to_nir.cpp
//! :2370-2372, nir_builtin_builder.c:250-298).

use super::{op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "atan";

/// The one body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) struct Kind;

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        /* the one-argument overload; atan(y, x) is ir_binop_atan2 */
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
    let y = s.param(0)?;
    atan(s, y)
}

/// `nir_const_value_for_float` of `x` at `bits` (nir.c): an fp16 one by
/// `_mesa_float_to_half` of the float.
fn imm_float(x: f32, bits: u8) -> u64 {
    if bits == 16 {
        u64::from(super::super::fold_helpers::float_to_half(x))
    } else {
        u64::from(x.to_bits())
    }
}

/// `nir_atan` (nir_builtin_builder.c:250-298) of `y`, in its order, fast
/// math (glsl_to_nir's `fp_math_ctrl` of an expression that is not exact,
/// glsl_to_nir.cpp:1901). Its constants are the builder's `load_const`s of
/// `y`'s bit size; the sign fix-up is `nir_copysign`'s integer form
/// (nir_builtin_builder.h:147-165: Bifrost has integers).
fn atan<S: Site>(s: &mut S, y: Val) -> Result<Val, PassError> {
    let bits = if s.lowered() { 16 } else { 32 };
    let abs = op(s, NirOp::Fabs, 0, &[y])?;
    /* nir_fle_imm: `1.0 >= |y|` */
    let one = s.load_const(bits, imm_float(1.0, bits))?;
    let le_1 = op(s, NirOp::Fge, 0, &[one, abs])?;
    let rcp = op(s, NirOp::Frcp, 0, &[y])?;
    let u = op(s, NirOp::Bcsel, 0, &[le_1, y, rcp])?;
    /* `coeffs[]`, Mesa's float literals -0.0121323213173444f,
     * 0.0536813784310406f, -0.1173503194786851f, 0.1938924977115610f,
     * -0.3326756418091246f and 0.9999793128310355f, as the f32s they are */
    const COEFFS: [f32; 6] = [-0.012_132_321_5, 0.053_681_377, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3];
    let x_2 = op(s, NirOp::Fmul, 0, &[u, u])?;
    let mut res = s.load_const(bits, imm_float(COEFFS[0], bits))?;
    for &c in &COEFFS[1..] {
        /* nir_ffma_weak_imm2 */
        let k = s.load_const(bits, imm_float(c, bits))?;
        res = op(s, NirOp::FfmaWeak, 0, &[res, x_2, k])?;
    }
    /* `nir_bcsel(b, le_1, imm(0), imm(-M_PI_2))`: the arguments as GCC
     * evaluates them, the last first */
    let half_pi = s.load_const(bits, imm_float(-core::f64::consts::FRAC_PI_2 as f32, bits))?;
    let zero = s.load_const(bits, imm_float(0.0, bits))?;
    let bias = op(s, NirOp::Bcsel, 0, &[le_1, zero, half_pi])?;
    let abs_u = op(s, NirOp::Fabs, 0, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, 0, &[abs_u, res, bias])?;
    /* nir_copysign: `(x & ~sign) | (y & sign)` */
    let sign = 1u64 << (bits - 1);
    let ms = s.load_const(bits, sign)?;
    let mv = s.load_const(bits, sign - 1)?;
    let ys = op(s, NirOp::Iand, 0, &[y, ms])?;
    let xv = op(s, NirOp::Iand, 0, &[tmp, mv])?;
    op(s, NirOp::Ior, 0, &[xv, ys])
}
