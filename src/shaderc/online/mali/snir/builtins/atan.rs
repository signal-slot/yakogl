// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2013 Intel Corporation
// SPDX-FileCopyrightText: 2018 Red Hat Inc.
// Upstream: Mesa 26.2.1 src/compiler/glsl/builtin_functions.cpp (the body of atan)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.c (nir_atan, nir_atan2)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builtin_builder.h (nir_copysign)
// Upstream-Copyright: Copyright (C) 2012-2013 Intel Corporation
// Upstream-Copyright: Copyright (C) 2018 Red Hat Inc. (nir_builtin_builder.c, nir_builtin_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `atan(y_over_x)` and `atan(y, x)`: GLSL's `ir_unop_atan` and
//! `ir_binop_atan2`, which glsl_to_nir makes with `nir_atan` and
//! `nir_atan2`.

use super::{fp, op, Arg, NirOp, PassError, Site, Val, NO_OVERLOAD};

pub(super) const NAME: &str = "atan";

/// Which of its two bodies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in super::super) enum Kind {
    /// `ir_unop_atan` of the parameter (builtin_functions.cpp:6656), which
    /// glsl_to_nir makes with `nir_atan` (glsl_to_nir.cpp:2370-2372,
    /// nir_builtin_builder.c:250-298): [`atan`].
    One,
    /// `ir_binop_atan2` of the parameters `y` and `x` (builtin_functions.cpp
    /// :6867-6871), which glsl_to_nir makes with `nir_atan2`
    /// (glsl_to_nir.cpp:2568-2569, nir_builtin_builder.c:300-393):
    /// [`atan2`].
    Two,
}

/// The body of a call of `width` lanes with `args`, or the refusal's text.
pub(super) fn plan(width: u8, args: &[Arg], _scaled: bool) -> Result<Kind, &'static str> {
    match args {
        [x] if x.width == width => Ok(Kind::One),
        [y, x] if y.width == width && x.width == width => Ok(Kind::Two),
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
        Kind::One => {
            let y = s.param(0)?;
            atan(s, y)
        }
        Kind::Two => {
            let y = s.param(0)?;
            let x = s.param(1)?;
            atan2(s, y, x)
        }
    }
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
    atan_ctrl(s, y, 0)
}

/// [`atan`] of the builder's `fp_math_ctrl` `ctrl` (nir_atan2's, which
/// calls it).
fn atan_ctrl<S: Site>(s: &mut S, y: Val, ctrl: u8) -> Result<Val, PassError> {
    let bits = if s.lowered() { 16 } else { 32 };
    let abs = op(s, NirOp::Fabs, ctrl, &[y])?;
    /* nir_fle_imm: `1.0 >= |y|` */
    let one = s.load_const(bits, imm_float(1.0, bits))?;
    let le_1 = op(s, NirOp::Fge, ctrl, &[one, abs])?;
    let rcp = op(s, NirOp::Frcp, ctrl, &[y])?;
    let u = op(s, NirOp::Bcsel, ctrl, &[le_1, y, rcp])?;
    /* `coeffs[]`, Mesa's float literals -0.0121323213173444f,
     * 0.0536813784310406f, -0.1173503194786851f, 0.1938924977115610f,
     * -0.3326756418091246f and 0.9999793128310355f, as the f32s they are */
    const COEFFS: [f32; 6] = [-0.012_132_321_5, 0.053_681_377, -0.117_350_32, 0.193_892_5, -0.332_675_64, 0.999_979_3];
    let x_2 = op(s, NirOp::Fmul, ctrl, &[u, u])?;
    let mut res = s.load_const(bits, imm_float(COEFFS[0], bits))?;
    for &c in &COEFFS[1..] {
        /* nir_ffma_weak_imm2 */
        let k = s.load_const(bits, imm_float(c, bits))?;
        res = op(s, NirOp::FfmaWeak, ctrl, &[res, x_2, k])?;
    }
    /* `nir_bcsel(b, le_1, imm(0), imm(-M_PI_2))`: the arguments as GCC
     * evaluates them, the last first */
    let half_pi = s.load_const(bits, imm_float(-core::f64::consts::FRAC_PI_2 as f32, bits))?;
    let zero = s.load_const(bits, imm_float(0.0, bits))?;
    let bias = op(s, NirOp::Bcsel, ctrl, &[le_1, zero, half_pi])?;
    let abs_u = op(s, NirOp::Fabs, ctrl, &[u])?;
    let tmp = op(s, NirOp::FfmaWeak, ctrl, &[abs_u, res, bias])?;
    /* nir_copysign: `(x & ~sign) | (y & sign)` */
    let sign = 1u64 << (bits - 1);
    let ms = s.load_const(bits, sign)?;
    let mv = s.load_const(bits, sign - 1)?;
    let ys = op(s, NirOp::Iand, ctrl, &[y, ms])?;
    let xv = op(s, NirOp::Iand, ctrl, &[tmp, mv])?;
    op(s, NirOp::Ior, ctrl, &[xv, ys])
}

/// `nir_atan2` (nir_builtin_builder.c:300-393) of `y` and `x`, in its
/// order: the operands of a call in C as GCC evaluates them, the last
/// first (as [`atan`]'s bias). Every operation preserves signed zeros and
/// infinities (:312-313), the nested [`atan`] too; the constants are the
/// builder's `load_const`s of the operands' bit size.
fn atan2<S: Site>(s: &mut S, y: Val, x: Val) -> Result<Val, PassError> {
    const CTRL: u8 = fp::PRESERVE_SIGNED_ZERO | fp::PRESERVE_INF;
    let bits = if s.lowered() { 16 } else { 32 };
    let zero = s.load_const(bits, imm_float(0.0, bits))?;
    let one = s.load_const(bits, imm_float(1.0, bits))?;
    let flip = op(s, NirOp::Fge, CTRL, &[zero, x])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let sv = op(s, NirOp::Bcsel, CTRL, &[flip, abs_x, y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let t = op(s, NirOp::Bcsel, CTRL, &[flip, y, abs_x])?;
    /* `nir_bcsel(b, nir_fge_imm(b, nir_fabs(b, t), huge_val), imm(0.25),
     * one)`: the 0.25 first */
    let quarter = s.load_const(bits, imm_float(0.25, bits))?;
    let abs_t = op(s, NirOp::Fabs, CTRL, &[t])?;
    let huge = s.load_const(bits, imm_float(if bits >= 32 { 1e18 } else { 16384.0 }, bits))?;
    let big = op(s, NirOp::Fge, CTRL, &[abs_t, huge])?;
    let scale = op(s, NirOp::Bcsel, CTRL, &[big, quarter, one])?;
    let scaled_t = op(s, NirOp::Fmul, CTRL, &[t, scale])?;
    let rcp_scaled_t = op(s, NirOp::Frcp, CTRL, &[scaled_t])?;
    /* `nir_fmul(b, nir_fabs(b, nir_fmul(b, s, scale)), nir_fabs(b,
     * rcp_scaled_t))`: the second factor first */
    let abs_rcp = op(s, NirOp::Fabs, CTRL, &[rcp_scaled_t])?;
    let scaled_s = op(s, NirOp::Fmul, CTRL, &[sv, scale])?;
    let abs_s = op(s, NirOp::Fabs, CTRL, &[scaled_s])?;
    let abs_s_over_t = op(s, NirOp::Fmul, CTRL, &[abs_s, abs_rcp])?;
    /* `nir_feq(b, nir_fabs(b, x), nir_fabs(b, y))`: |y| first */
    let abs_y = op(s, NirOp::Fabs, CTRL, &[y])?;
    let abs_x = op(s, NirOp::Fabs, CTRL, &[x])?;
    let same = op(s, NirOp::Feq, CTRL, &[abs_x, abs_y])?;
    let tan = op(s, NirOp::Bcsel, CTRL, &[same, one, abs_s_over_t])?;
    /* `nir_ffma_weak_imm1(b, nir_b2fN(b, flip, bit_size), M_PI_2,
     * nir_atan(b, tan))`: the arctangent first */
    let at = atan_ctrl(s, tan, CTRL)?;
    let flipf = op(s, if bits == 16 { NirOp::B2f16 } else { NirOp::B2f32 }, CTRL, &[flip])?;
    let half_pi = s.load_const(bits, imm_float(core::f64::consts::FRAC_PI_2 as f32, bits))?;
    let arc = op(s, NirOp::FfmaWeak, CTRL, &[flipf, half_pi, at])?;
    /* `nir_bcsel(b, nir_flt(b, nir_fmin(b, y, rcp_scaled_t), zero),
     * nir_fneg(b, arc), arc)`: the negation first */
    let neg = op(s, NirOp::Fneg, CTRL, &[arc])?;
    let min = op(s, NirOp::Fmin, CTRL, &[y, rcp_scaled_t])?;
    let lt = op(s, NirOp::Flt, CTRL, &[min, zero])?;
    op(s, NirOp::Bcsel, CTRL, &[lt, neg, arc])
}
