// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// SPDX-FileCopyrightText: 2018 Advanced Micro Devices, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_idiv_const.c (build_udiv, build_umod, build_idiv,
//    build_irem, build_imod)
// Upstream: Mesa 26.2.1 src/util/fast_idiv_by_const.c (util_compute_fast_udiv_info,
//    util_compute_fast_sdiv_info, which that file imports from ridiculous_fish's public-domain
//    libdivide reference)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h (nir_iand_imm, nir_iadd_imm, _nir_mul_imm,
//    nir_ishr_imm, nir_ushr_imm)
// Upstream-Copyright: Copyright (C) 2018 Intel Corporation (nir_opt_idiv_const.c)
// Upstream-Copyright: Copyright (C) 2018 Advanced Micro Devices, Inc. (fast_idiv_by_const.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0.
//! Integer division and remainder by a constant, for every GPU (issue
//! #31114): the forms of Mesa's `nir_opt_idiv_const` once, over a small
//! set of operations that each code generator supplies ([`Emit`]).
//!
//! The shader NIR's pass (`nir/opt_idiv_const.rs`) asks for Mesa's forms
//! word for word ([`Emit::mesa`]), since the Mali's words are compared with
//! Mesa's. A code generator that is not on the shader NIR yet (the
//! PowerVR's selection, issue #30694) asks for the shortest exact forms:
//!
//! - a signed division by `±2^k` is `(n + bias) >> k` (arithmetic), the
//!   bias `2^k - 1` for a negative `n` and 0 else, then a negation for a
//!   negative divisor; Mesa's is `|n| >> k` and a select on the signs;
//! - a signed division by another constant on a target with an unsigned
//!   multiply-high only is the unsigned division of `|n|` and a select on
//!   the signs; Mesa's needs a signed multiply-high;
//! - a remainder is `n + q * -d`, `q` the quotient's form (which a
//!   division of the same operands then shares), one operation less than
//!   `n - q * d` where a subtraction is a negation and an addition;
//! - an `uadd_sat` the target lacks is an add where the operand is at most
//!   `2^(bits-1)` (the magnitude of a signed value), else an add and a
//!   select.
//!
//! A target without the multiply-high a form needs gets `None` for that
//! divisor and keeps its general sequence. Every function returns `None`
//! for a divisor of 0 too: what a division by 0 gives is undefined in GLSL
//! ES (3.00, 5.9), and each caller keeps what it did for it before (the
//! NIR pass Mesa's 0, the PowerVR its general sequence). `INT_MIN / -1` is
//! the negation, `INT_MIN` again, as every general sequence here computes
//! it; GLSL ES defines no result for it (it defines the wrap of `+`, `-`
//! and `*` only, 4.1.3). A signed remainder with a negative
//! operand is undefined in GLSL ES 3.00 (5.9); [`irem`] is the remainder
//! with the dividend's sign, as the IR's `Imod` and NIR's `irem` define it.
//!
//! `tests/idiv_const_values.rs` checks every form against the reference on
//! dense operands of both signs, at 8, 16 and 32 bits.

/// An operation the forms are made of. A shift's count and an `imm`
/// operand of a shift are 32-bit, as `nir_imm_int` makes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Ushr,
    Ishr,
    Ishl,
    Iand,
    Ior,
    Iadd,
    Isub,
    Ineg,
    Iabs,
    /// Bitwise not; here only of a compare's result.
    Inot,
    Imul,
    /// Compares, to a boolean.
    Ieq,
    Ilt,
    Ige,
    Ult,
    Uge,
    /// `c ? a : b`, the boolean first.
    Bcsel,
    /// A boolean to an integer of this many bits, 0 or 1.
    B2i(u8),
    UaddSat,
    /// The high half of the product, unsigned or signed.
    UmulHigh,
    ImulHigh,
}

/// What a code generator supplies: its values, constants and the
/// operations of [`Op`].
pub trait Emit {
    /// A value of the program being built.
    type V: Copy;
    /// What building one may fail with.
    type E;
    /// The bit size of an integer value.
    fn bits(&self, x: Self::V) -> u32;
    /// A constant of `bits` bits; `v` is already masked to that size.
    fn imm(&mut self, bits: u32, v: u64) -> Result<Self::V, Self::E>;
    /// `op` of `srcs`, in the order [`Op`] names them.
    fn op(&mut self, op: Op, srcs: &[Self::V]) -> Result<Self::V, Self::E>;
    /// Mesa's forms, word for word, rather than the shortest.
    fn mesa(&self) -> bool;
    /// Whether the target has `op`; asked of [`Op::UmulHigh`],
    /// [`Op::ImulHigh`] and [`Op::UaddSat`] only.
    fn has(&self, op: Op) -> bool;
}

/// What the forms return: `None` where the caller keeps its general
/// sequence.
pub type Built<E> = Result<Option<<E as Emit>::V>, <E as Emit>::E>;

/// `u_uintN_max`.
pub fn uint_max(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

/// `u_intN_min`.
pub fn int_min(bits: u32) -> i64 {
    i64::MIN >> (64 - bits)
}

/// `v`'s low `bits` bits, sign-extended (`util_sign_extend`).
pub fn sign_extend(v: u64, bits: u32) -> i64 {
    ((v << (64 - bits)) as i64) >> (64 - bits)
}

/// `struct util_fast_udiv_info` (fast_idiv_by_const.h:118-124).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UdivInfo {
    pub multiplier: u64,
    pub pre_shift: u32,
    pub post_shift: u32,
    pub increment: u32,
}

/// `util_compute_fast_udiv_info` (fast_idiv_by_const.c:46-170): the
/// "round down" variant of ridiculous_fish's magic numbers for dividing a
/// `num_bits`-bit value by `d` (not 0) in `uint_bits`-bit arithmetic.
pub fn fast_udiv_info(d: u64, num_bits: u32, uint_bits: u32) -> UdivInfo {
    debug_assert!(num_bits > 0 && num_bits <= uint_bits && d != 0);
    if d.is_power_of_two() {
        let div_shift = d.trailing_zeros();
        return if div_shift != 0 {
            /* dividing by a power of two */
            UdivInfo { multiplier: 1u64 << (uint_bits - div_shift), pre_shift: 0, post_shift: 0, increment: 0 }
        } else {
            /* dividing by 1 */
            UdivInfo { multiplier: uint_max(uint_bits), pre_shift: 0, post_shift: 0, increment: 1 }
        };
    }
    let extra_shift = uint_bits - num_bits;
    let initial_power_of_2 = 1u64 << (uint_bits - 1);
    let mut quotient = initial_power_of_2 / d;
    let mut remainder = initial_power_of_2 % d;
    /* ceil(log_2 D) */
    let ceil_log_2_d = 64 - d.leading_zeros();
    let (mut down_multiplier, mut down_exponent, mut has_magic_down) = (0u64, 0u32, false);
    let mut exponent = 0u32;
    loop {
        if remainder >= d - remainder {
            quotient = quotient.wrapping_mul(2).wrapping_add(1);
            remainder = remainder.wrapping_mul(2).wrapping_sub(d);
        } else {
            quotient = quotient.wrapping_mul(2);
            remainder = remainder.wrapping_mul(2);
        }
        if exponent + extra_shift >= ceil_log_2_d || d - remainder <= 1u64 << (exponent + extra_shift) {
            break;
        }
        if !has_magic_down && remainder <= 1u64 << (exponent + extra_shift) {
            has_magic_down = true;
            down_multiplier = quotient;
            down_exponent = exponent;
        }
        exponent += 1;
    }
    if exponent < ceil_log_2_d {
        /* magic_up is efficient */
        UdivInfo { multiplier: quotient.wrapping_add(1), pre_shift: 0, post_shift: exponent, increment: 0 }
    } else if d & 1 != 0 {
        /* odd divisor: magic_down, which must have been set */
        debug_assert!(has_magic_down);
        UdivInfo { multiplier: down_multiplier, pre_shift: 0, post_shift: down_exponent, increment: 1 }
    } else {
        /* even divisor: a prefix-shifted dividend */
        let pre_shift = d.trailing_zeros();
        let mut r = fast_udiv_info(d >> pre_shift, num_bits - pre_shift, uint_bits);
        debug_assert!(r.increment == 0 && r.pre_shift == 0);
        r.pre_shift = pre_shift;
        r
    }
}

/// `struct util_fast_sdiv_info` (fast_idiv_by_const.h:66-69).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SdivInfo {
    pub multiplier: i64,
    pub shift: u32,
}

/// `util_compute_fast_sdiv_info` (fast_idiv_by_const.c:172-237), Warren's
/// signed magic numbers, for a `d` that is not 0, 1 or -1.
pub fn fast_sdiv_info(d: i64, sint_bits: u32) -> SdivInfo {
    debug_assert!(d != 0 && d != 1 && d != -1);
    let abs_d = d.unsigned_abs();
    let mut exponent = sint_bits - 1;
    let initial_power_of_2 = 1u64 << exponent;
    let tmp = initial_power_of_2 + u64::from(d < 0);
    let abs_test_numer = tmp - 1 - tmp % abs_d;
    let mut quotient1 = initial_power_of_2 / abs_test_numer;
    let mut remainder1 = initial_power_of_2 % abs_test_numer;
    let mut quotient2 = initial_power_of_2 / abs_d;
    let mut remainder2 = initial_power_of_2 % abs_d;
    loop {
        exponent += 1;
        quotient1 = quotient1.wrapping_mul(2);
        remainder1 = remainder1.wrapping_mul(2);
        if remainder1 >= abs_test_numer {
            quotient1 = quotient1.wrapping_add(1);
            remainder1 -= abs_test_numer;
        }
        quotient2 = quotient2.wrapping_mul(2);
        remainder2 = remainder2.wrapping_mul(2);
        if remainder2 >= abs_d {
            quotient2 = quotient2.wrapping_add(1);
            remainder2 -= abs_d;
        }
        let delta = abs_d - remainder2;
        if !(quotient1 < delta || (quotient1 == delta && remainder1 == 0)) {
            break;
        }
    }
    let mut multiplier = sign_extend(quotient2.wrapping_add(1), sint_bits);
    if d < 0 {
        multiplier = multiplier.wrapping_neg();
    }
    SdivInfo { multiplier, shift: exponent - sint_bits }
}

/* nir_builder.h's helpers, with their folds (the words Mesa makes) */

fn imm<E: Emit>(e: &mut E, bits: u32, v: u64) -> Result<E::V, E::E> {
    e.imm(bits, v & uint_max(bits))
}

/// `nir_ushr_imm` and `nir_ishr_imm` (nir_builder.h:1260-1277).
fn shr_imm<E: Emit>(e: &mut E, op: Op, x: E::V, y: u32) -> Result<E::V, E::E> {
    if y == 0 {
        return Ok(x);
    }
    let c = e.imm(32, u64::from(y))?;
    e.op(op, &[x, c])
}

/// `nir_iand_imm` (nir_builder.h:1212-1225).
fn iand_imm<E: Emit>(e: &mut E, x: E::V, y: u64) -> Result<E::V, E::E> {
    let bits = e.bits(x);
    let y = y & uint_max(bits);
    if y == 0 {
        e.imm(bits, 0)
    } else if y == uint_max(bits) {
        Ok(x)
    } else {
        let c = e.imm(bits, y)?;
        e.op(Op::Iand, &[x, c])
    }
}

/// `nir_iadd_imm` (nir_builder.h:1054-1065).
fn iadd_imm<E: Emit>(e: &mut E, x: E::V, y: u64) -> Result<E::V, E::E> {
    let bits = e.bits(x);
    let y = y & uint_max(bits);
    if y == 0 {
        Ok(x)
    } else {
        let c = e.imm(bits, y)?;
        e.op(Op::Iadd, &[x, c])
    }
}

/// `_nir_mul_imm` (nir_builder.h:1129-1150) without `amul`, as
/// `nir_imul_imm`: 0 and 1 by name, a power of two an `ishl`, else an
/// `imul` by a constant.
fn imul_imm<E: Emit>(e: &mut E, x: E::V, y: u64) -> Result<E::V, E::E> {
    let bits = e.bits(x);
    let y = y & uint_max(bits);
    if y == 0 {
        e.imm(bits, 0)
    } else if y == 1 {
        Ok(x)
    } else if y.is_power_of_two() {
        let c = e.imm(32, u64::from(y.trailing_zeros()))?;
        e.op(Op::Ishl, &[x, c])
    } else {
        let c = e.imm(bits, y)?;
        e.op(Op::Imul, &[x, c])
    }
}

/// `nir_<cmp>_imm`: `op` of `x` and a constant of `x`'s size.
fn cmp_imm<E: Emit>(e: &mut E, op: Op, x: E::V, y: u64) -> Result<E::V, E::E> {
    let bits = e.bits(x);
    let c = imm(e, bits, y)?;
    e.op(op, &[x, c])
}

/// `nir_b2iN`.
fn b2i<E: Emit>(e: &mut E, x: E::V, bits: u32) -> Result<E::V, E::E> {
    e.op(Op::B2i(bits as u8), &[x])
}

/// `n - q * d`: Mesa's `nir_isub(n, nir_imul_imm(q, d))`, or `n + q * -d`.
fn sub_mul<E: Emit>(e: &mut E, n: E::V, q: E::V, d: u64) -> Result<E::V, E::E> {
    if e.mesa() {
        let m = imul_imm(e, q, d)?;
        e.op(Op::Isub, &[n, m])
    } else {
        let m = imul_imm(e, q, d.wrapping_neg())?;
        e.op(Op::Iadd, &[n, m])
    }
}

/// `n + 1` saturated, for an increment of [`fast_udiv_info`]. `bounded`:
/// `n` is at most `2^(bits-1)`, so the add cannot wrap.
fn inc_sat<E: Emit>(e: &mut E, n: E::V, bounded: bool) -> Result<E::V, E::E> {
    let bits = e.bits(n);
    if e.has(Op::UaddSat) && (e.mesa() || !bounded) {
        let c = e.imm(bits, 1)?;
        e.op(Op::UaddSat, &[n, c])
    } else if bounded {
        iadd_imm(e, n, 1)
    } else {
        /* n + 1, or n where it wrapped to 0 (n was the maximum) */
        let t = iadd_imm(e, n, 1)?;
        let z = cmp_imm(e, Op::Ieq, t, 0)?;
        e.op(Op::Bcsel, &[z, n, t])
    }
}

/// `build_udiv` (nir_opt_idiv_const.c:30-56) for a `d` that is not 0.
fn udiv_nz<E: Emit>(e: &mut E, n: E::V, d: u64, bounded: bool) -> Built<E> {
    let bits = e.bits(n);
    let max = uint_max(bits);
    Ok(Some(if d == max {
        let c = cmp_imm(e, Op::Ieq, n, max)?;
        b2i(e, c, bits)?
    } else if d > max / 2 {
        let c = cmp_imm(e, Op::Uge, n, d)?;
        b2i(e, c, bits)?
    } else if d.is_power_of_two() {
        shr_imm(e, Op::Ushr, n, d.trailing_zeros())?
    } else {
        if !e.has(Op::UmulHigh) {
            return Ok(None);
        }
        let m = fast_udiv_info(d, bits, bits);
        let mut n = shr_imm(e, Op::Ushr, n, m.pre_shift)?;
        if m.increment != 0 {
            n = inc_sat(e, n, bounded)?;
        }
        let c = imm(e, bits, m.multiplier)?;
        n = e.op(Op::UmulHigh, &[n, c])?;
        shr_imm(e, Op::Ushr, n, m.post_shift)?
    }))
}

/// Unsigned `n / d`.
pub fn udiv<E: Emit>(e: &mut E, n: E::V, d: u64) -> Built<E> {
    let d = d & uint_max(e.bits(n));
    if d == 0 {
        return Ok(None);
    }
    udiv_nz(e, n, d, false)
}

/// `build_umod` (nir_opt_idiv_const.c:58-68): unsigned `n % d`.
pub fn umod<E: Emit>(e: &mut E, n: E::V, d: u64) -> Built<E> {
    let d = d & uint_max(e.bits(n));
    if d == 0 {
        return Ok(None);
    }
    if d.is_power_of_two() {
        return iand_imm(e, n, d - 1).map(Some);
    }
    let Some(q) = udiv_nz(e, n, d, false)? else { return Ok(None) };
    sub_mul(e, n, q, d).map(Some)
}

/// `build_idiv` (nir_opt_idiv_const.c:70-106): signed `n / d`, `d`
/// sign-extended from the operand's size.
pub fn idiv<E: Emit>(e: &mut E, n: E::V, d: i64) -> Built<E> {
    let bits = e.bits(n);
    let d = sign_extend(d as u64, bits);
    let min = int_min(bits);
    if d == 0 {
        return Ok(None);
    }
    if d == min {
        let c = cmp_imm(e, Op::Ieq, n, min as u64)?;
        return b2i(e, c, bits).map(Some);
    }
    let abs_d = d.unsigned_abs();
    Ok(Some(if d == 1 {
        n
    } else if d == -1 {
        e.op(Op::Ineg, &[n])?
    } else if abs_d.is_power_of_two() {
        let k = abs_d.trailing_zeros();
        if e.mesa() {
            let a = e.op(Op::Iabs, &[n])?;
            let uq = shr_imm(e, Op::Ushr, a, k)?;
            let n_neg = cmp_imm(e, Op::Ilt, n, 0)?;
            let neg = if d < 0 { e.op(Op::Inot, &[n_neg])? } else { n_neg };
            let nq = e.op(Op::Ineg, &[uq])?;
            e.op(Op::Bcsel, &[neg, nq, uq])?
        } else {
            let t = pow2_bias(e, n, k)?;
            let t = e.op(Op::Iadd, &[n, t])?;
            let q = shr_imm(e, Op::Ishr, t, k)?;
            if d < 0 {
                e.op(Op::Ineg, &[q])?
            } else {
                q
            }
        }
    } else if e.has(Op::ImulHigh) {
        let m = fast_sdiv_info(d, bits);
        let c = imm(e, bits, m.multiplier as u64)?;
        let mut res = e.op(Op::ImulHigh, &[n, c])?;
        if d > 0 && m.multiplier < 0 {
            res = e.op(Op::Iadd, &[res, n])?;
        }
        if d < 0 && m.multiplier > 0 {
            res = e.op(Op::Isub, &[res, n])?;
        }
        res = shr_imm(e, Op::Ishr, res, m.shift)?;
        let s = shr_imm(e, Op::Ushr, res, bits - 1)?;
        e.op(Op::Iadd, &[res, s])?
    } else if e.has(Op::UmulHigh) && !e.mesa() {
        /* |n| / |d| unsigned, its sign then n's and d's */
        let a = e.op(Op::Iabs, &[n])?;
        let Some(q) = udiv_nz(e, a, abs_d, true)? else { return Ok(None) };
        let neg = cmp_imm(e, Op::Ilt, n, 0)?;
        let nq = e.op(Op::Ineg, &[q])?;
        if d > 0 {
            e.op(Op::Bcsel, &[neg, nq, q])?
        } else {
            e.op(Op::Bcsel, &[neg, q, nq])?
        }
    } else {
        return Ok(None);
    }))
}

/// `2^k - 1` where `n` is negative, else 0 (`k` at least 1): the sign's
/// copies shifted down.
fn pow2_bias<E: Emit>(e: &mut E, n: E::V, k: u32) -> Result<E::V, E::E> {
    let bits = e.bits(n);
    let s = shr_imm(e, Op::Ishr, n, k - 1)?;
    shr_imm(e, Op::Ushr, s, bits - k)
}

/// `build_irem` (nir_opt_idiv_const.c:108-126): signed `n % d` with the
/// dividend's sign.
pub fn irem<E: Emit>(e: &mut E, n: E::V, d: i64) -> Built<E> {
    let bits = e.bits(n);
    let d = sign_extend(d as u64, bits);
    let min = int_min(bits);
    if d == 0 {
        return Ok(None);
    }
    if d == min {
        let c = cmp_imm(e, Op::Ieq, n, min as u64)?;
        let z = e.imm(bits, 0)?;
        return e.op(Op::Bcsel, &[c, z, n]).map(Some);
    }
    let abs_d = d.unsigned_abs();
    if abs_d.is_power_of_two() && e.mesa() {
        let neg = cmp_imm(e, Op::Ilt, n, 0)?;
        let t = iadd_imm(e, n, abs_d - 1)?;
        let tmp = e.op(Op::Bcsel, &[neg, t, n])?;
        let m = iand_imm(e, tmp, abs_d.wrapping_neg())?;
        return e.op(Op::Isub, &[n, m]).map(Some);
    }
    if abs_d == 1 {
        return e.imm(bits, 0).map(Some);
    }
    /* the shortest: n + q * -|d|, whose q a division of the same operands
     * shares (a power of two: the bias form's quotient) */
    let Some(q) = idiv(e, n, abs_d as i64)? else { return Ok(None) };
    sub_mul(e, n, q, abs_d).map(Some)
}

/// `build_imod` (nir_opt_idiv_const.c:128-152): signed `n % d` with the
/// divisor's sign (NIR's `imod`; the IR has none).
pub fn imod<E: Emit>(e: &mut E, n: E::V, d: i64) -> Built<E> {
    let bits = e.bits(n);
    let d = sign_extend(d as u64, bits);
    let min = int_min(bits);
    if d == 0 {
        return Ok(None);
    }
    Ok(Some(if d == min {
        let int_min_def = imm(e, bits, min as u64)?;
        let is_neg_not_int_min = e.op(Op::Ult, &[int_min_def, n])?;
        let is_zero = cmp_imm(e, Op::Ieq, n, 0)?;
        let c = e.op(Op::Ior, &[is_neg_not_int_min, is_zero])?;
        let s = e.op(Op::Iadd, &[int_min_def, n])?;
        e.op(Op::Bcsel, &[c, n, s])?
    } else if d > 0 && (d as u64).is_power_of_two() {
        iand_imm(e, n, d as u64 - 1)?
    } else if d < 0 && d.unsigned_abs().is_power_of_two() {
        let d_def = imm(e, bits, d as u64)?;
        let res = e.op(Op::Ior, &[n, d_def])?;
        let c = e.op(Op::Ieq, &[res, d_def])?;
        let z = e.imm(bits, 0)?;
        e.op(Op::Bcsel, &[c, z, res])?
    } else {
        let Some(rem) = irem(e, n, d)? else { return Ok(None) };
        let zero = e.imm(bits, 0)?;
        let sign_same = e.op(if d < 0 { Op::Ilt } else { Op::Ige }, &[n, zero])?;
        let rem_zero = e.op(Op::Ieq, &[rem, zero])?;
        let c = e.op(Op::Ior, &[rem_zero, sign_same])?;
        let r = iadd_imm(e, rem, d as u64)?;
        e.op(Op::Bcsel, &[c, rem, r])?
    }))
}
