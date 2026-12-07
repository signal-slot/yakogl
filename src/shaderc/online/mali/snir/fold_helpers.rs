// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_constant_expressions.py (the helpers of its template)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.h (nir_const_value_for_raw_uint)
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_const_value_as_float)
// Upstream: Mesa 26.2.1 src/util/rounding.h
// Upstream: Mesa 26.2.1 src/util/u_math.h
// Upstream: Mesa 26.2.1 src/util/macros.h
// Upstream: Mesa 26.2.1 src/util/half_float.h
// Upstream: Mesa 26.2.1 src/util/half_float.c
// Upstream: Mesa 26.2.1 src/util/format/format_utils.h
// Upstream: Mesa 26.2.1 src/util/bfloat.h
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir_constant_expressions.py)
// Upstream-Copyright: Copyright (C) 2014 Connor Abbott (nir.h)
// Upstream-Copyright: Copyright 2008 VMware, Inc. (u_math.h)
// Upstream-Copyright: Copyright (C) 1999-2007 Brian Paul All Rights Reserved. (half_float.h)
// Upstream-Copyright: Copyright 2015 Philip Taylor (half_float.c)
// Upstream-Copyright: Copyright 2018 Advanced Micro Devices, Inc. (half_float.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! The functions fold.rs calls, by the C name's Rust form: the arithmetic,
//! conversions and C library calls of the const expressions, and the helpers
//! of `nir_constant_expressions.py`'s template and of Mesa's `util/`.
//!
//! The folds must give the bits Mesa's x86-64 build gives (the reference,
//! tools/mali/nir_fold_vectors.c), so where C leaves a result to the machine
//! these give what that build does:
//!
//! - float arithmetic is SSE's: a NaN operand gives that NaN quieted (the
//!   first one, as the instruction's first operand), an invalid operation
//!   (inf - inf, 0 * inf, 0 / 0, sqrt of a negative) the default NaN
//!   0xffc00000 / 0xfff8000000000000; `f32_to_f64` and `f64_to_f32`
//!   keep a NaN's top payload bits and quiet it (cvtss2sd, cvtsd2ss);
//! - a float to integer conversion is cvttss2si/cvttsd2si: a NaN or a value
//!   out of range gives the "integer indefinite" (the lowest value); to an
//!   8- or 16-bit type through 32 bits, to uint32 through 64 bits, to uint64
//!   by GCC's sequence (subtract 2^63 above it);
//! - Mesa's half-float conversions are the F16C instructions (the reference
//!   host has them): a NaN is quieted and keeps its top payload bits;
//! - the C library is glibc's x86-64 one: fmin/fmax from the generic C,
//!   floor/ceil/trunc/rint as roundss/roundsd, fma/fmaf as vfmadd213, and
//!   sinf, cosf, exp2f, log2f, powf in fold_libm.rs (their FMA variants).
//!
//! No heap and no `std`: integer arithmetic only where `core` has no float
//! function.

use super::fold_libm;

/* ---- the bits of a float ---- */

const QUIET32: u32 = 0x0040_0000;
const QUIET64: u64 = 0x0008_0000_0000_0000;
/// SSE's default NaN ("QNaN floating-point indefinite").
const DEFAULT_NAN32: u32 = 0xffc0_0000;
const DEFAULT_NAN64: u64 = 0xfff8_0000_0000_0000;

fn quiet32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() | QUIET32)
}

fn quiet64(x: f64) -> f64 {
    f64::from_bits(x.to_bits() | QUIET64)
}

/// A binary IEEE format: precision (with the hidden bit), exponent bias and
/// width.
#[derive(Clone, Copy)]
struct Fmt {
    p: i32,
    bias: i32,
    ebits: u32,
}

const F16: Fmt = Fmt { p: 11, bias: 15, ebits: 5 };
const F32: Fmt = Fmt { p: 24, bias: 127, ebits: 8 };
const F64: Fmt = Fmt { p: 53, bias: 1023, ebits: 11 };

#[derive(Clone, Copy, PartialEq)]
enum Rnd {
    /// to nearest, ties to even
    Ne,
    /// toward zero
    Z,
}

/// `r * 2^e` (plus a sticky bit below `r`'s last one) rounded once to
/// `fmt`, with the sign `neg`: the bits of the result. `r` must have at
/// least two bits below the result's last one when `sticky` is set.
#[inline(never)]
fn round_to(neg: bool, r: u128, e: i32, sticky: bool, fmt: Fmt, rnd: Rnd) -> u64 {
    let sign = u64::from(neg) << (fmt.ebits as i32 + fmt.p - 1);
    if r == 0 {
        return sign;
    }
    let len = 128 - r.leading_zeros() as i32;
    let qmin = 2 - fmt.bias - fmt.p;
    let q = (e + len - fmt.p).max(qmin);
    let mut m: u128;
    let mut q = q;
    if q > e {
        let shift = (q - e) as u32;
        let (kept, rest, half) = if shift >= 128 {
            (0, r, None)
        } else {
            (r >> shift, r & ((1u128 << shift) - 1), Some(1u128 << (shift - 1)))
        };
        m = kept;
        if rnd == Rnd::Ne {
            let up = match half {
                /* everything is below half of the last place */
                None => false,
                Some(h) => rest > h || (rest == h && (sticky || m & 1 != 0)),
            };
            if up {
                m += 1;
            }
        }
    } else {
        m = r << (e - q) as u32;
    }
    if m >> fmt.p != 0 {
        /* rounded up to the next power of two */
        m >>= 1;
        q += 1;
    }
    let maxfield = (1i32 << fmt.ebits) - 2;
    if m >> (fmt.p - 1) != 0 {
        let field = q + fmt.p - 1 + fmt.bias;
        if field > maxfield {
            let inf = ((1u64 << fmt.ebits) - 1) << (fmt.p - 1);
            return sign | if rnd == Rnd::Ne { inf } else { inf - 1 };
        }
        sign | (field as u64) << (fmt.p - 1) | (m as u64 & ((1u64 << (fmt.p - 1)) - 1))
    } else {
        sign | m as u64
    }
}

/// A finite f64 as (negative, integer significand, exponent).
fn parts64(x: f64) -> (bool, u64, i32) {
    let b = x.to_bits();
    let e = ((b >> 52) & 0x7ff) as i32;
    let m = b & 0x000f_ffff_ffff_ffff;
    if e == 0 {
        (b >> 63 != 0, m, -1074)
    } else {
        (b >> 63 != 0, m | 1 << 52, e - 1075)
    }
}

/* ---- arithmetic (SSE) ---- */

fn nan2_32(a: f32, b: f32) -> Option<f32> {
    if a.is_nan() {
        Some(quiet32(a))
    } else if b.is_nan() {
        Some(quiet32(b))
    } else {
        None
    }
}

fn nan2_64(a: f64, b: f64) -> Option<f64> {
    if a.is_nan() {
        Some(quiet64(a))
    } else if b.is_nan() {
        Some(quiet64(b))
    } else {
        None
    }
}

fn result32(r: f32) -> f32 {
    if r.is_nan() {
        f32::from_bits(DEFAULT_NAN32)
    } else {
        r
    }
}

fn result64(r: f64) -> f64 {
    if r.is_nan() {
        f64::from_bits(DEFAULT_NAN64)
    } else {
        r
    }
}

#[inline(never)]
pub(super) fn add32(a: f32, b: f32) -> f32 {
    nan2_32(a, b).unwrap_or_else(|| result32(a + b))
}

#[inline(never)]
pub(super) fn sub32(a: f32, b: f32) -> f32 {
    nan2_32(a, b).unwrap_or_else(|| result32(a - b))
}

#[inline(never)]
pub(super) fn mul32(a: f32, b: f32) -> f32 {
    nan2_32(a, b).unwrap_or_else(|| result32(a * b))
}

#[inline(never)]
pub(super) fn div32(a: f32, b: f32) -> f32 {
    nan2_32(a, b).unwrap_or_else(|| result32(a / b))
}

#[inline(never)]
pub(super) fn add64(a: f64, b: f64) -> f64 {
    nan2_64(a, b).unwrap_or_else(|| result64(a + b))
}

#[inline(never)]
pub(super) fn sub64(a: f64, b: f64) -> f64 {
    nan2_64(a, b).unwrap_or_else(|| result64(a - b))
}

#[inline(never)]
pub(super) fn mul64(a: f64, b: f64) -> f64 {
    nan2_64(a, b).unwrap_or_else(|| result64(a * b))
}

#[inline(never)]
pub(super) fn div64(a: f64, b: f64) -> f64 {
    nan2_64(a, b).unwrap_or_else(|| result64(a / b))
}

/* ---- conversions ---- */

/// cvtss2sd.
#[inline(never)]
pub(super) fn f32_to_f64(x: f32) -> f64 {
    if x.is_nan() {
        let b = x.to_bits();
        return f64::from_bits(u64::from(b >> 31) << 63 | 0x7ff8_0000_0000_0000 | u64::from(b & 0x7f_ffff) << 29);
    }
    f64::from(x)
}

/// cvtsd2ss (round to nearest even).
#[inline(never)]
pub(super) fn f64_to_f32(x: f64) -> f32 {
    if x.is_nan() {
        let b = x.to_bits();
        return f32::from_bits(((b >> 63) as u32) << 31 | 0x7fc0_0000 | ((b >> 29) as u32 & 0x7f_ffff));
    }
    x as f32
}

/// cvttsd2si with a 32-bit destination.
fn cvtt32(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 {
        i32::MIN
    } else {
        x as i32
    }
}

/// cvttsd2si with a 64-bit destination.
fn cvtt64(x: f64) -> i64 {
    if x.is_nan() || x >= 9223372036854775808.0 || x < -9223372036854775808.0 {
        i64::MIN
    } else {
        x as i64
    }
}

/// GCC's float to uint64: cvtt below 2^63, else cvtt of x - 2^63 (in the
/// source's precision, given as `less`) with the top bit flipped.
fn cvtt_u64(x: f64, less: f64) -> u64 {
    /* comiss: a NaN is "not above or equal" */
    if x.is_nan() || x < 9223372036854775808.0 {
        cvtt64(x) as u64
    } else {
        (cvtt64(less) as u64) ^ (1 << 63)
    }
}

#[inline(never)]
pub(super) fn f32_to_i8(x: f32) -> i8 {
    cvtt32(f64::from(x)) as i8
}
#[inline(never)]
pub(super) fn f32_to_u8(x: f32) -> u8 {
    cvtt32(f64::from(x)) as u8
}
#[inline(never)]
pub(super) fn f32_to_i16(x: f32) -> i16 {
    cvtt32(f64::from(x)) as i16
}
#[inline(never)]
pub(super) fn f32_to_u16(x: f32) -> u16 {
    cvtt32(f64::from(x)) as u16
}
#[inline(never)]
pub(super) fn f32_to_i32(x: f32) -> i32 {
    cvtt32(f64::from(x))
}
#[inline(never)]
pub(super) fn f32_to_u32(x: f32) -> u32 {
    cvtt64(f64::from(x)) as u32
}
#[inline(never)]
pub(super) fn f32_to_i64(x: f32) -> i64 {
    cvtt64(f64::from(x))
}
#[inline(never)]
pub(super) fn f32_to_u64(x: f32) -> u64 {
    cvtt_u64(f64::from(x), f64::from(sub32(x, 9223372036854775808.0)))
}
#[inline(never)]
pub(super) fn f64_to_i8(x: f64) -> i8 {
    cvtt32(x) as i8
}
#[inline(never)]
pub(super) fn f64_to_u8(x: f64) -> u8 {
    cvtt32(x) as u8
}
#[inline(never)]
pub(super) fn f64_to_i16(x: f64) -> i16 {
    cvtt32(x) as i16
}
#[inline(never)]
pub(super) fn f64_to_u16(x: f64) -> u16 {
    cvtt32(x) as u16
}
#[inline(never)]
pub(super) fn f64_to_i32(x: f64) -> i32 {
    cvtt32(x)
}
#[inline(never)]
pub(super) fn f64_to_u32(x: f64) -> u32 {
    cvtt64(x) as u32
}
#[inline(never)]
pub(super) fn f64_to_i64(x: f64) -> i64 {
    cvtt64(x)
}
#[inline(never)]
pub(super) fn f64_to_u64(x: f64) -> u64 {
    cvtt_u64(x, sub64(x, 9223372036854775808.0))
}

/// cvtss2si with a 64-bit destination (round to nearest even):
/// `_mesa_lroundevenf` (util/rounding.h:97-110).
fn lroundeven32(x: f32) -> i64 {
    cvtt64(f64::from(roundeven32(x)))
}

/* ---- classification (math.h's type-generic macros) ---- */

pub(super) trait Float: Copy {
    fn class(self) -> (bool, bool, bool);
}

impl Float for f32 {
    /// (NaN, infinite, normal)
    fn class(self) -> (bool, bool, bool) {
        (self.is_nan(), self.is_infinite(), self.is_normal())
    }
}

impl Float for f64 {
    fn class(self) -> (bool, bool, bool) {
        (self.is_nan(), self.is_infinite(), self.is_normal())
    }
}

#[inline(never)]
pub(super) fn is_nan<F: Float>(x: F) -> bool {
    x.class().0
}

#[inline(never)]
pub(super) fn is_finite<F: Float>(x: F) -> bool {
    let (nan, inf, _) = x.class();
    !nan && !inf
}

#[inline(never)]
pub(super) fn is_normal<F: Float>(x: F) -> bool {
    x.class().2
}

/* ---- the C library (glibc 2.44, x86-64) ---- */

#[inline(never)]
pub(super) fn fabs32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

#[inline(never)]
pub(super) fn fabs64(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0x7fff_ffff_ffff_ffff)
}

#[inline(never)]
pub(super) fn copysign32(x: f32, y: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff | y.to_bits() & 0x8000_0000)
}

#[inline(never)]
pub(super) fn copysign64(x: f64, y: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0x7fff_ffff_ffff_ffff | y.to_bits() & 0x8000_0000_0000_0000)
}

/// The rounding of roundss/roundsd to an integral value: `x`'s bits with
/// `frac` fraction bits (`man` mantissa bits) rounded by `up` (which sees
/// the dropped part, its half and the kept part's parity).
#[inline(never)]
fn round_integral(bits: u64, man: u32, ebias: i32, ebits: u32, up: fn(bool, u64, u64, u64) -> bool) -> u64 {
    let neg = bits >> (man + ebits) != 0;
    let e = ((bits >> man) & ((1 << ebits) - 1)) as i32 - ebias;
    let sign = bits & (1u64 << (man + ebits));
    if e >= man as i32 {
        return bits;
    }
    let mag = bits & !sign;
    if e < 0 {
        /* |x| < 1: 0 or 1 */
        if mag == 0 {
            return bits;
        }
        let one = (ebias as u64) << man;
        /* the dropped part is the whole value; "half" is 0.5 */
        let half = ((ebias - 1) as u64) << man;
        return sign | if up(neg, mag, half, 0) { one } else { 0 };
    }
    let frac = man - e as u32;
    let mask = (1u64 << frac) - 1;
    let rest = mag & mask;
    let kept = mag & !mask;
    if rest == 0 {
        return bits;
    }
    let lsb = (kept >> frac) & 1;
    let r = if up(neg, rest, 1u64 << (frac - 1), lsb) { kept + (1u64 << frac) } else { kept };
    sign | r
}

fn floor_up(neg: bool, _rest: u64, _half: u64, _lsb: u64) -> bool {
    neg
}

fn ceil_up(neg: bool, _rest: u64, _half: u64, _lsb: u64) -> bool {
    !neg
}

fn trunc_up(_: bool, _: u64, _: u64, _: u64) -> bool {
    false
}

fn even_up(_: bool, rest: u64, half: u64, lsb: u64) -> bool {
    rest > half || (rest == half && lsb == 1)
}

/// Round `x` to an integral value with `up`; a NaN is quieted.
fn round32(x: f32, up: fn(bool, u64, u64, u64) -> bool) -> f32 {
    if x.is_nan() {
        return quiet32(x);
    }
    f32::from_bits(round_integral(u64::from(x.to_bits()), 23, 127, 8, up) as u32)
}

fn round64(x: f64, up: fn(bool, u64, u64, u64) -> bool) -> f64 {
    if x.is_nan() {
        return quiet64(x);
    }
    f64::from_bits(round_integral(x.to_bits(), 52, 1023, 11, up))
}

/// `floor` / `floorf` (roundsd / roundss toward -inf).
#[inline(never)]
pub(super) fn floor32(x: f32) -> f32 {
    round32(x, floor_up)
}

#[inline(never)]
pub(super) fn floor64(x: f64) -> f64 {
    round64(x, floor_up)
}

/// `ceil` / `ceilf` (toward +inf).
#[inline(never)]
pub(super) fn ceil32(x: f32) -> f32 {
    round32(x, ceil_up)
}

#[inline(never)]
pub(super) fn ceil64(x: f64) -> f64 {
    round64(x, ceil_up)
}

/// `trunc` / `truncf` (toward zero).
#[inline(never)]
pub(super) fn trunc32(x: f32) -> f32 {
    round32(x, trunc_up)
}

#[inline(never)]
pub(super) fn trunc64(x: f64) -> f64 {
    round64(x, trunc_up)
}

/// `_mesa_roundevenf` / `_mesa_roundeven` (util/rounding.h:62-90): rintf
/// and rint in the build without __SSE4_1__ (to nearest even).
#[inline(never)]
pub(super) fn roundeven32(x: f32) -> f32 {
    round32(x, even_up)
}

#[inline(never)]
pub(super) fn roundeven64(x: f64) -> f64 {
    round64(x, even_up)
}
/// The square root of `m * 2^e` (`m` < 2^54), rounded once to `fmt`.
#[inline(never)]
fn sqrt_round(m: u64, e: i32, fmt: Fmt) -> u64 {
    let (mut m, mut e) = (u128::from(m), e);
    if e & 1 != 0 {
        m <<= 1;
        e -= 1;
    }
    /* sqrt(m * 2^e) = sqrt(m << 2s) * 2^(e/2 - s), with 64 + bits to spare */
    let s = (126 - (128 - m.leading_zeros() as i32)) / 2;
    let n = m << (2 * s) as u32;
    let mut root: u128 = 0;
    let mut rem: u128 = n;
    let mut bit: u128 = 1 << 126;
    while bit > n {
        bit >>= 2;
    }
    while bit != 0 {
        if rem >= root + bit {
            rem -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    round_to(false, root, e / 2 - s, rem != 0, fmt, Rnd::Ne)
}

/// sqrtsd.
#[inline(never)]
pub(super) fn sqrt64(x: f64) -> f64 {
    if x.is_nan() {
        return quiet64(x);
    }
    if x == 0.0 || x == f64::INFINITY {
        return x;
    }
    if x < 0.0 {
        return f64::from_bits(DEFAULT_NAN64);
    }
    let (_, m, e) = parts64(x);
    f64::from_bits(sqrt_round(m, e, F64))
}

/// sqrtss.
#[inline(never)]
pub(super) fn sqrt32(x: f32) -> f32 {
    if x.is_nan() {
        return quiet32(x);
    }
    if x == 0.0 || x == f32::INFINITY {
        return x;
    }
    if x < 0.0 {
        return f32::from_bits(DEFAULT_NAN32);
    }
    let (_, m, e) = parts64(f64::from(x));
    f32::from_bits(sqrt_round(m, e, F32) as u32)
}

/// `a * b + c` rounded once to `fmt`; finite, non-zero `a * b`.
#[inline(never)]
fn fma_round(a: f64, b: f64, c: f64, fmt: Fmt) -> u64 {
    let (na, ma, ea) = parts64(a);
    let (nb, mb, eb) = parts64(b);
    let np = na != nb;
    let mp = u128::from(ma) * u128::from(mb);
    let ep = ea + eb;
    if c == 0.0 {
        return round_to(np, mp, ep, false, fmt, Rnd::Ne);
    }
    let (nc, mc, ec) = parts64(c);
    let mc = u128::from(mc);
    /* both with their top bit at 124, then the smaller one shifted down
     * with a sticky bit: the sum keeps 120 exact bits or loses at most one
     * to cancellation */
    let lp = 128 - mp.leading_zeros() as i32;
    let lc = 128 - mc.leading_zeros() as i32;
    let (xp, xep) = (mp << (124 - lp) as u32, ep - (124 - lp));
    let (xc, xec) = (mc << (124 - lc) as u32, ec - (124 - lc));
    let (hi_n, hi, he, lo_n, lo, le) = if xep >= xec { (np, xp, xep, nc, xc, xec) } else { (nc, xc, xec, np, xp, xep) };
    let d = (he - le) as u32;
    let (lo, sticky) = if d >= 126 { (0, true) } else { (lo >> d, lo & ((1u128 << d) - 1) != 0) };
    /* the sticky bit as one more low bit */
    let (hi, lo) = (hi << 1, lo << 1 | u128::from(sticky));
    let e = he - 1;
    if hi_n != lo_n && hi == lo {
        /* an exact zero sum is +0 when rounding to nearest */
        return 0;
    }
    if hi_n == lo_n {
        round_to(hi_n, hi + lo, e, false, fmt, Rnd::Ne)
    } else if hi >= lo {
        round_to(hi_n, hi - lo, e, false, fmt, Rnd::Ne)
    } else {
        round_to(lo_n, lo - hi, e, false, fmt, Rnd::Ne)
    }
}

/// The special cases of vfmadd213 (x * y + z): a NaN (the first of x, y,
/// z, quieted), 0 * inf, an infinite product or addend, a zero product.
fn fma_special(x: f64, y: f64, z: f64) -> Option<Result<f64, ()>> {
    if x.is_nan() {
        return Some(Ok(quiet64(x)));
    }
    if y.is_nan() {
        return Some(Ok(quiet64(y)));
    }
    if z.is_nan() {
        return Some(Ok(quiet64(z)));
    }
    let neg = (x.to_bits() ^ y.to_bits()) >> 63 != 0;
    if x.is_infinite() || y.is_infinite() {
        if x == 0.0 || y == 0.0 {
            return Some(Err(()));
        }
        let p = if neg { f64::NEG_INFINITY } else { f64::INFINITY };
        if z.is_infinite() && (z > 0.0) == neg {
            return Some(Err(()));
        }
        return Some(Ok(p));
    }
    if z.is_infinite() {
        return Some(Ok(z));
    }
    if x == 0.0 || y == 0.0 {
        /* an exact zero product: z, or the sum of two zeros */
        if z == 0.0 {
            let both_neg = neg && z.to_bits() >> 63 != 0;
            return Some(Ok(if both_neg { -0.0 } else { 0.0 }));
        }
        return Some(Ok(z));
    }
    None
}

/// glibc `fma` (vfmadd213sd).
#[inline(never)]
pub(super) fn fma64(x: f64, y: f64, z: f64) -> f64 {
    match fma_special(x, y, z) {
        Some(Ok(v)) => v,
        Some(Err(())) => f64::from_bits(DEFAULT_NAN64),
        None => f64::from_bits(fma_round(x, y, z, F64)),
    }
}

/// glibc `fmaf` (vfmadd213ss).
#[inline(never)]
pub(super) fn fma32(x: f32, y: f32, z: f32) -> f32 {
    if x.is_nan() || y.is_nan() || z.is_nan() {
        let n = if x.is_nan() {
            x
        } else if y.is_nan() {
            y
        } else {
            z
        };
        return quiet32(n);
    }
    match fma_special(f64::from(x), f64::from(y), f64::from(z)) {
        Some(Ok(v)) => v as f32, /* exact: an infinity, a zero or z */
        Some(Err(())) => f32::from_bits(DEFAULT_NAN32),
        None => f32::from_bits(fma_round(f64::from(x), f64::from(y), f64::from(z), F32) as u32),
    }
}

/// glibc's generic fmax (math/s_fmax_template.c:21-37).
#[inline(never)]
pub(super) fn fmax64(x: f64, y: f64) -> f64 {
    if !x.is_nan() && !y.is_nan() {
        if x == y {
            return if x.to_bits() >> 63 != 0 { y } else { x };
        }
        return if x > y { x } else { y };
    }
    if is_signaling64(x) || is_signaling64(y) {
        return add64(x, y);
    }
    if y.is_nan() {
        x
    } else {
        y
    }
}

/// glibc's generic fmin (math/s_fmin_template.c:21-37).
#[inline(never)]
pub(super) fn fmin64(x: f64, y: f64) -> f64 {
    if !x.is_nan() && !y.is_nan() {
        if x == y {
            return if x.to_bits() >> 63 != 0 { x } else { y };
        }
        return if x > y { y } else { x };
    }
    if is_signaling64(x) || is_signaling64(y) {
        return add64(x, y);
    }
    if y.is_nan() {
        x
    } else {
        y
    }
}

fn is_signaling64(x: f64) -> bool {
    x.is_nan() && x.to_bits() & QUIET64 == 0
}

/// glibc `ldexp` (math/s_ldexp_template.c, scalbn): `x * 2^n` rounded once.
#[inline(never)]
pub(super) fn ldexp64(x: f64, n: i32) -> f64 {
    if !x.is_finite() || x == 0.0 {
        return add64(x, x);
    }
    let (neg, m, e) = parts64(x);
    let n = n.clamp(-3000, 3000);
    f64::from_bits(round_to(neg, u128::from(m), e + n, false, F64, Rnd::Ne))
}

/// glibc `ldexpf` (math/s_ldexp_template.c, flt-32/s_scalbnf.c).
#[inline(never)]
pub(super) fn ldexp32(x: f32, n: i32) -> f32 {
    if !x.is_finite() || x == 0.0 {
        return add32(x, x);
    }
    let (neg, m, e) = parts64(f64::from(x));
    let n = n.clamp(-3000, 3000);
    f32::from_bits(round_to(neg, u128::from(m), e + n, false, F32, Rnd::Ne) as u32)
}

/// glibc `frexp` (dbl-64/s_frexp.c): the significand in [0.5, 1) and the
/// exponent; 0, an infinity or a NaN give `x + x` and 0.
#[inline(never)]
pub(super) fn frexp64(x: f64, exp: &mut i32) -> f64 {
    *exp = 0;
    if !x.is_finite() || x == 0.0 {
        return add64(x, x);
    }
    let (neg, m, e) = parts64(x);
    let shift = m.leading_zeros() as i32 - 11;
    let m = m << shift;
    *exp = e - shift + 53;
    f64::from_bits(u64::from(neg) << 63 | (1022u64 << 52) | (m & 0x000f_ffff_ffff_ffff))
}

#[inline(never)]
pub(super) fn sinf(x: f32) -> f32 {
    fold_libm::sinf(x)
}

#[inline(never)]
pub(super) fn cosf(x: f32) -> f32 {
    fold_libm::cosf(x)
}

#[inline(never)]
pub(super) fn exp2f(x: f32) -> f32 {
    fold_libm::exp2f(x)
}

#[inline(never)]
pub(super) fn log2f(x: f32) -> f32 {
    fold_libm::log2f(x)
}

#[inline(never)]
pub(super) fn powf(x: f32, y: f32) -> f32 {
    fold_libm::powf(x, y)
}

/* ---- util/ ---- */

/// util/u_math.h:350-357.
#[inline(never)]
pub(super) fn util_max_num(a: f64, b: f64) -> f64 {
    if a == b {
        return f64::from_bits(a.to_bits() & b.to_bits());
    }
    fmax64(a, b)
}

/// util/u_math.h:365-372.
#[inline(never)]
pub(super) fn util_min_num(a: f64, b: f64) -> f64 {
    if a == b {
        return f64::from_bits(a.to_bits() | b.to_bits());
    }
    fmin64(a, b)
}

/// util/macros.h:426-430.
#[inline(never)]
pub(super) fn u_intn_max(bit_size: u32) -> i64 {
    i64::MAX >> (64 - bit_size)
}

/// util/macros.h:433-440.
#[inline(never)]
pub(super) fn u_intn_min(bit_size: u32) -> i64 {
    -u_intn_max(bit_size) - 1
}

/// util/macros.h:443-447.
#[inline(never)]
pub(super) fn u_uintn_max(bit_size: u32) -> u64 {
    u64::MAX >> (64 - bit_size)
}

/// util/u_math.h:649-654.
#[inline(never)]
pub(super) fn util_mask_sign_extend(val: u64, width: u32) -> i64 {
    let shift = 64 - width;
    ((val << shift) as i64) >> shift
}

/// `_mesa_half_to_float` (util/half_float.h:83-90): vcvtph2ps.
#[inline(never)]
pub(super) fn half_to_float(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let e = u32::from((h >> 10) & 0x1f);
    let m = u32::from(h & 0x3ff);
    if e == 0x1f {
        return f32::from_bits(sign | 0x7f80_0000 | if m != 0 { QUIET32 | m << 13 } else { 0 });
    }
    let v = round_to(false, u128::from(if e == 0 { m } else { m | 0x400 }), e.max(1) as i32 - 25, false, F32, Rnd::Ne);
    f32::from_bits(sign | v as u32)
}

/// vcvtps2ph with the rounding `rnd`.
#[inline(never)]
fn float_to_half_mode(x: f32, rnd: Rnd) -> u16 {
    let b = x.to_bits();
    let neg = b >> 31 != 0;
    if x.is_nan() {
        return ((b >> 16) & 0x8000) as u16 | 0x7e00 | ((b & 0x7f_ffff) >> 13) as u16;
    }
    if x.is_infinite() {
        return ((b >> 16) & 0x8000) as u16 | 0x7c00;
    }
    let (_, m, e) = parts64(f64::from(x));
    round_to(neg, u128::from(m), e, false, F16, rnd) as u16
}

/// `_mesa_float_to_half` / `_mesa_float_to_float16_rtne`
/// (util/half_float.h:59-71): vcvtps2ph $0.
#[inline(never)]
pub(super) fn float_to_half(x: f32) -> u16 {
    float_to_half_mode(x, Rnd::Ne)
}

/// `_mesa_float_to_float16_rtz` (util/half_float.h:93-106): vcvtps2ph $3.
#[inline(never)]
pub(super) fn float_to_half_rtz(x: f32) -> u16 {
    float_to_half_mode(x, Rnd::Z)
}

/// `util_nextafter16` (util/half_float.c:204-222).
fn nextafter16(x: u16, up: bool) -> u16 {
    let f = half_to_float(x);
    if f.is_nan() || (f == f32::INFINITY && up) || (f == f32::NEG_INFINITY && !up) {
        return x;
    }
    let xn = if f == 0.0 { 0x8001 } else { x.wrapping_sub(1) };
    let xp = if f == 0.0 { 1 } else { x.wrapping_add(1) };
    if up ^ (f < 0.0) {
        xp
    } else {
        xn
    }
}

/// `_mesa_float_to_float16_ru` (util/half_float.c:224-231).
#[inline(never)]
pub(super) fn float_to_half_ru(x: f32) -> u16 {
    let h = float_to_half(x);
    if half_to_float(h) < x {
        return nextafter16(h, true);
    }
    h
}

/// `_mesa_float_to_float16_rd` (util/half_float.c:233-240).
#[inline(never)]
pub(super) fn float_to_half_rd(x: f32) -> u16 {
    let h = float_to_half(x);
    if half_to_float(h) > x {
        return nextafter16(h, false);
    }
    h
}

/// `_mesa_reduce_double_for_f16` (util/half_float.h:203-212).
fn reduce_double_for_f16(x: f64) -> f32 {
    let mut b = x.to_bits();
    let low = b as u32;
    b &= 0xffff_ffff_0000_0000;
    if low != 0 {
        b |= 1 << 32;
    }
    f64_to_f32(f64::from_bits(b))
}

/// `_mesa_double_to_float16_rtne` (util/half_float.h:214-218).
#[inline(never)]
pub(super) fn double_to_half(x: f64) -> u16 {
    float_to_half(reduce_double_for_f16(x))
}

/// `_mesa_double_to_float16_rtz` (util/half_float.h:220-224).
#[inline(never)]
pub(super) fn double_to_half_rtz(x: f64) -> u16 {
    float_to_half_rtz(reduce_double_for_f16(x))
}

/// `_mesa_double_to_float_rtz` (util/softfloat.c:1369-1415): a NaN is
/// 0x7f800001 with the sign, the rest rounded toward zero.
#[inline(never)]
pub(super) fn double_to_float_rtz(x: f64) -> f32 {
    let b = x.to_bits();
    if x.is_nan() {
        return f32::from_bits(((b >> 63) as u32) << 31 | 0x7f80_0001);
    }
    if x.is_infinite() || x == 0.0 {
        return x as f32;
    }
    let (neg, m, e) = parts64(x);
    f32::from_bits(round_to(neg, u128::from(m), e, false, F32, Rnd::Z) as u32)
}

/// `_mesa_signed_to_signed` (util/format/format_utils.h:165-168).
#[inline(never)]
pub(super) fn signed_to_signed(src: i32, dst_size: u32) -> i32 {
    let (lo, hi, s) = (u_intn_min(dst_size), u_intn_max(dst_size), i64::from(src));
    (if s > lo {
        if s > hi {
            hi
        } else {
            s
        }
    } else {
        lo
    }) as i32
}

/// `_mesa_unsigned_to_unsigned` (util/format/format_utils.h:153-156).
#[inline(never)]
pub(super) fn unsigned_to_unsigned(src: u32, dst_size: u32) -> u32 {
    u64::from(src).min(u_uintn_max(dst_size)) as u32
}

/// `_mesa_unorm_to_float` (util/format/format_utils.h:43-46).
#[inline(never)]
pub(super) fn unorm_to_float(x: u32, src_bits: u32) -> f32 {
    mul32(x as f32, div32(1.0, u_uintn_max(src_bits) as f32))
}

/// `_mesa_snorm_to_float` (util/format/format_utils.h:49-55).
#[inline(never)]
pub(super) fn snorm_to_float(x: i32, src_bits: u32) -> f32 {
    if i64::from(x) <= -u_intn_max(src_bits) {
        return -1.0;
    }
    mul32(x as f32, div32(1.0, u_intn_max(src_bits) as f32))
}

/// `_mesa_half_to_unorm`, `_mesa_float_to_unorm`
/// (util/format/format_utils.h:69-84).
#[inline(never)]
pub(super) fn half_to_unorm(x: u16, dst_bits: u32) -> u32 {
    let f = half_to_float(x);
    if f < 0.0 {
        0
    } else if f > 1.0 {
        u_uintn_max(dst_bits) as u32
    } else {
        lroundeven32(mul32(f, u_uintn_max(dst_bits) as f32)) as u32
    }
}

/// `_mesa_half_to_snorm`, `_mesa_float_to_snorm`
/// (util/format/format_utils.h:118-132).
#[inline(never)]
pub(super) fn half_to_snorm(x: u16, dst_bits: u32) -> i32 {
    let f = half_to_float(x);
    if f < -1.0 {
        -u_intn_max(dst_bits) as i32
    } else if f > 1.0 {
        u_intn_max(dst_bits) as i32
    } else {
        lroundeven32(mul32(f, u_intn_max(dst_bits) as f32)) as i32
    }
}

/// `_mesa_bfloat16_bits_to_float` (util/bfloat.h).
#[inline(never)]
pub(super) fn bfloat16_bits_to_float(bf: u16) -> f32 {
    f32::from_bits(u32::from(bf) << 16)
}

/// `_mesa_float_to_bfloat16_bits_rte` (util/bfloat.h).
#[inline(never)]
pub(super) fn float_to_bfloat16_bits_rte(f: f32) -> u16 {
    let x = f.to_bits();
    if f.is_nan() {
        return (x >> 16 | 1 << 6) as u16;
    }
    let mut r = x >> 16;
    let tail = x & 0xffff;
    if tail > 0x8000 || (tail == 0x8000 && r & 1 == 1) {
        r += 1;
    }
    r as u16
}

/* ---- nir_constant_expressions.py's template and nir.h ---- */

/// `CLAMP(x, lo, hi)` (util/macros.h:375) on floats.
fn clamp32(x: f32, lo: f32, hi: f32) -> f32 {
    if x > lo {
        if x > hi {
            hi
        } else {
            x
        }
    } else {
        lo
    }
}

/// `pack_snorm_1x8` (nir_constant_expressions.py:136-155).
#[inline(never)]
pub(super) fn pack_snorm_1x8(x: f32) -> u8 {
    f32_to_i32(roundeven32(mul32(clamp32(x, -1.0, 1.0), 127.0))) as u8
}

/// `pack_snorm_1x16` (nir_constant_expressions.py:158-177).
#[inline(never)]
pub(super) fn pack_snorm_1x16(x: f32) -> u16 {
    f32_to_i32(roundeven32(mul32(clamp32(x, -1.0, 1.0), 32767.0))) as u16
}

/// `unpack_snorm_1x8` (nir_constant_expressions.py:180-194).
#[inline(never)]
pub(super) fn unpack_snorm_1x8(u: u8) -> f32 {
    clamp32(div32(f32::from(u as i8), 127.0), -1.0, 1.0)
}

/// `unpack_snorm_1x16` (nir_constant_expressions.py:198-212).
#[inline(never)]
pub(super) fn unpack_snorm_1x16(u: u16) -> f32 {
    clamp32(div32(f32::from(u as i16), 32767.0), -1.0, 1.0)
}

/// `pack_unorm_1x8` (nir_constant_expressions.py:216-231).
#[inline(never)]
pub(super) fn pack_unorm_1x8(x: f32) -> u8 {
    f32_to_i32(roundeven32(mul32(clamp32(x, 0.0, 1.0), 255.0))) as u8
}

/// `pack_unorm_1x16` (nir_constant_expressions.py:235-250).
#[inline(never)]
pub(super) fn pack_unorm_1x16(x: f32) -> u16 {
    f32_to_i32(roundeven32(mul32(clamp32(x, 0.0, 1.0), 65535.0))) as u16
}

/// `unpack_unorm_1x8` (nir_constant_expressions.py:254-268).
#[inline(never)]
pub(super) fn unpack_unorm_1x8(u: u8) -> f32 {
    div32(f32::from(u), 255.0)
}

/// `unpack_unorm_1x16` (nir_constant_expressions.py:272-286).
#[inline(never)]
pub(super) fn unpack_unorm_1x16(u: u16) -> f32 {
    div32(f32::from(u), 65535.0)
}

/// `unpack_half_1x16` (nir_constant_expressions.py:308-315).
#[inline(never)]
pub(super) fn unpack_half_1x16(u: u16, ftz: bool) -> f32 {
    let u = if u & 0x7c00 == 0 && ftz { u & 0x8000 } else { u };
    half_to_float(u)
}

/// `_mesa_float_to_snorm16` (nir_constant_expressions.py:345-350).
#[inline(never)]
pub(super) fn float_bits_to_snorm16(val: u32) -> u16 {
    pack_snorm_1x16(f32::from_bits(val))
}

/// `_mesa_float_to_unorm16` (nir_constant_expressions.py:352-357).
#[inline(never)]
pub(super) fn float_bits_to_unorm16(val: u32) -> u16 {
    pack_unorm_1x16(f32::from_bits(val))
}

/// `msad` (nir_constant_expressions.py:412-422).
#[inline(never)]
pub(super) fn msad(src0: u32, src1: u32, src2: u32) -> u32 {
    let mut res = src2;
    for i in 0..4 {
        let r = (src0 >> (i * 8)) as u8;
        let s = (src1 >> (i * 8)) as u8;
        if r != 0 {
            res = res.wrapping_add(u32::from(r.max(s) - r.min(s)));
        }
    }
    res
}

/// `nir_const_value_for_raw_uint` (nir.h:302-320): the raw bits of a
/// `nir_const_value`.
#[inline(never)]
pub(super) fn const_value_for_raw_uint(x: u64, bit_size: u32) -> u64 {
    match bit_size {
        1 => u64::from(x != 0),
        8 => x & 0xff,
        16 => x & 0xffff,
        32 => x & 0xffff_ffff,
        _ => x,
    }
}

/// `get_float_source` (nir_constant_expressions.py:94-101) with
/// `nir_const_value_as_float` (nir.c) of a 16-bit value.
#[inline(never)]
pub(super) fn get_float_source_16(raw: u64) -> f64 {
    f32_to_f64(half_to_float(raw as u16))
}

/// Of a 32-bit value (the f32 widened, so a NaN is quieted).
#[inline(never)]
pub(super) fn get_float_source_32(raw: u64) -> f64 {
    f32_to_f64(f32::from_bits(raw as u32))
}

/// Of a 64-bit value (returned as it is).
#[inline(never)]
pub(super) fn get_float_source_64(raw: u64) -> f64 {
    f64::from_bits(raw)
}

/// `get_float_source` with its bit size.
#[inline(never)]
pub(super) fn get_float_source(raw: u64, _execution_mode: u32, bit_size: u32) -> f64 {
    match bit_size {
        16 => get_float_source_16(raw),
        32 => get_float_source_32(raw),
        _ => get_float_source_64(raw),
    }
}

/// `handle_intermediate_float_result` (nir_constant_expressions.py:108-131)
/// in execution mode 0.
#[inline(never)]
pub(super) fn handle_intermediate_float_result(value: f64, _execution_mode: u32, bit_size: u32) -> f64 {
    match bit_size {
        64 => value,
        32 => get_float_source_32(u64::from(f64_to_f32(value).to_bits())),
        _ => get_float_source_16(u64::from(float_to_half(f64_to_f32(value)))),
    }
}
