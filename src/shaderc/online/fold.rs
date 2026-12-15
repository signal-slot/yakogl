// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018-2026 Arm Limited
// Upstream: Arm optimized-routines math/scalar/ha/sinf.c, math/scalar/ha/cosf.c,
//    math/scalar/sincosf.h, math/scalar/sincosf_data.c (sinf and cosf below
//    120 in magnitude: sinf_poly, reduce_fast, __sincosf_table)
// Upstream-Copyright: Copyright (c) 2018-2026, Arm Limited (sinf.c, cosf.c,
//    sincosf.h, sincosf_data.c)
// Upstream-License: MIT
// Upstream-Note: Arm's files are MIT OR Apache-2.0 WITH LLVM-exception, used
//    under MIT; glibc's sinf and cosf (the same routines) are run as the
//    reference in the tests, not translated.
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! Float operations on constants, folded exactly (the V3D's `prepare` and
//! the USC's `select` both use it). It lived in `v3d::prepare` until the V3D
//! compiler became a `gpu-v3d`-only module; the PowerVR compiler calls it
//! too, so it is shared rather than V3D's.

use super::ir::AluOp;

/// A float operation on constants, evaluated exactly as the IR defines it
/// (eval.rs), where core arithmetic can do so: the crate is `no_std` and
/// has no libm. `None` leaves the operation to the QPU:
/// - any NaN, infinity or denormal input or result (the QPU flushes
///   denormals; the host does not);
/// - `exp2` / `log2` except where the result is exact (an integer
///   exponent, a power of two);
/// - `sin` / `cos` of an argument of magnitude 120 or more.
///
/// `sin` and `cos` are glibc's `sinf` and `cosf` ([`sincosf`]), which
/// Mesa's GLSL IR and NIR folders call (`docs/notes/mali-libm-fold.md`
/// section 1): the fold is Mesa's bits. A QPU or USC that computed the
/// constant at run time gives it within its own precision.
///
/// `sqrt` is correctly rounded (IEEE, as the host's and Mesa's `sqrtf`);
/// `rsq` is `1 / sqrt(x)` with two roundings, as eval.rs and Mesa's
/// nir_opcodes.py (`1.0f / sqrtf(src0)`) compute it; `rcp` is `1 / x`.
///
/// The USC folds with it too (`powervr::select` `fold_constants`, dEQP
/// random all_features.fragment.53 and vertex.39 on the AM62P).
#[doc(hidden)]
pub fn fold_float(alu: AluOp, x: u32, y: u32, z: u32) -> Option<u32> {
    let (fx, fy, fz) = (f32::from_bits(x), f32::from_bits(y), f32::from_bits(z));
    let plain = |v: f32| v == 0.0 || v.is_normal();
    let n = alu.arity();
    if !plain(fx) || (n >= 2 && !plain(fy)) || (n >= 3 && !plain(fz)) {
        /* a bool or int operand is not a float: only the float ops below
         * read these, and they return None for such bits */
        if !matches!(alu, AluOp::I2f | AluOp::B2f | AluOp::I2b) {
            return None;
        }
    }
    let b = |c: bool| if c { u32::MAX } else { 0 };
    let r = match alu {
        AluOp::Fadd => fx + fy,
        AluOp::Fmul => fx * fy,
        AluOp::Ffma => fx * fy + fz,
        AluOp::Fmin => fx.min(fy),
        AluOp::Fmax => fx.max(fy),
        AluOp::Fneg => -fx,
        AluOp::Fabs => fx.abs(),
        AluOp::Fsign => {
            if fx > 0.0 {
                1.0
            } else if fx < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        AluOp::Frcp => 1.0 / fx,
        AluOp::Fsqrt => sqrt_exact(fx)?,
        AluOp::Frsq => 1.0 / sqrt_exact(fx)?,
        AluOp::Fexp2 => {
            if trunc_exact(fx) != fx || !(-126.0..=127.0).contains(&fx) {
                return None;
            }
            f32::from_bits(((fx as i32 + 127) as u32) << 23)
        }
        AluOp::Flog2 => {
            if fx <= 0.0 || x & 0x7f_ffff != 0 {
                return None;
            }
            ((x >> 23) as i32 - 127) as f32
        }
        AluOp::Fsin if fx == 0.0 => fx,
        AluOp::Fcos if fx == 0.0 => 1.0,
        AluOp::Fsin => sincosf(fx, 0)?,
        AluOp::Fcos => sincosf(fx, 1)?,
        AluOp::Ftrunc => trunc_exact(fx),
        AluOp::Ffloor => floor_exact(fx),
        AluOp::Fceil => -floor_exact(-fx),
        AluOp::Ffract => fx - floor_exact(fx),
        AluOp::Flt => return Some(b(fx < fy)),
        AluOp::Fle => return Some(b(fx <= fy)),
        AluOp::Feq => return Some(b(fx == fy)),
        AluOp::Fne => return Some(b(fx != fy)),
        /* in range only: the QPU's out-of-range ftoiz is not measured */
        AluOp::F2i if fx.abs() < 2147483648.0 => return Some(fx as i32 as u32),
        AluOp::F2b => return Some(b(fx != 0.0)),
        AluOp::I2f => (x as i32) as f32,
        AluOp::B2f => {
            if x != 0 {
                1.0
            } else {
                0.0
            }
        }
        _ => return None,
    };
    plain(r).then_some(r.to_bits())
}

/* ---- glibc's sinf and cosf for |x| < 120 ----
 * Translated from Arm's optimized-routines (math/scalar/ha/sinf.c, cosf.c,
 * math/scalar/sincosf.h, sincosf_data.c; MIT OR Apache-2.0 WITH
 * LLVM-exception, used under MIT), the routines glibc 2.28 and later
 * build as sinf and cosf (sysdeps/ieee754/flt-32, the same algorithm and
 * table). glibc is the library whose bits the results equal: it is run in
 * the tests, not translated. mali/snir/fold_libm.rs holds the whole
 * routines (and their large-argument reduction) for the Mali crate, which
 * sits above this one; this is the part `fold_float` needs. */

/// `sincos_t` (sincosf.h): the quadrant signs, 2/pi * 2^24 (TOINT_INTRINSICS
/// 0, glibc's choice off AArch64), pi/2, the cosine polynomial c0..c4 and
/// the sine polynomial s1..s3.
struct SinCos {
    sign: [f64; 4],
    hpi_inv: f64,
    hpi: f64,
    c: [f64; 5],
    s: [f64; 3],
}

/// `__sincosf_table` (sincosf_data.c), as bit patterns; the second entry
/// negates the cosine polynomial.
const SINCOSF_TABLE: [SinCos; 2] = [
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: f64::from_bits(0x4164_5f30_6dc9_c883),
        hpi: f64::from_bits(0x3ff9_21fb_5444_2d18),
        c: [
            1.0,
            f64::from_bits(0xbfdf_ffff_fd0c_621c),
            f64::from_bits(0x3fa5_5553_e106_8f19),
            f64::from_bits(0xbf56_c087_e89a_359d),
            f64::from_bits(0x3ef9_9343_027b_f8c3),
        ],
        s: [
            f64::from_bits(0xbfc5_5554_5995_a603),
            f64::from_bits(0x3f81_1076_0523_0bc4),
            f64::from_bits(0xbf29_94eb_3774_cf24),
        ],
    },
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: f64::from_bits(0x4164_5f30_6dc9_c883),
        hpi: f64::from_bits(0x3ff9_21fb_5444_2d18),
        c: [
            -1.0,
            f64::from_bits(0x3fdf_ffff_fd0c_621c),
            f64::from_bits(0xbfa5_5553_e106_8f19),
            f64::from_bits(0x3f56_c087_e89a_359d),
            f64::from_bits(0xbef9_9343_027b_f8c3),
        ],
        s: [
            f64::from_bits(0xbfc5_5554_5995_a603),
            f64::from_bits(0x3f81_1076_0523_0bc4),
            f64::from_bits(0xbf29_94eb_3774_cf24),
        ],
    },
];

/// `abstop12` (sincosf.h): the top 12 bits of `x` without its sign.
fn abstop12(x: f32) -> u32 {
    (x.to_bits() >> 20) & 0x7ff
}

/// `sinf_poly` (sincosf.h): the sine polynomial for an even quadrant `n`,
/// the cosine one for an odd. Each `a * b + c` is one fused multiply-add,
/// as GCC contracts it in the `-mfma` build glibc runs on an x86-64 CPU
/// with FMA (`__sinf_fma`, `__cosf_fma`) and in every AArch64 build: on
/// every binary32 below 120 in magnitude the unfused evaluation differs
/// from it on 34 arguments, this one on none (the tests).
fn sinf_poly(x: f64, x2: f64, p: &SinCos, n: i32) -> f32 {
    if n & 1 == 0 {
        let x3 = x * x2;
        let s1 = fma64(x2, p.s[2], p.s[1]);
        let x7 = x3 * x2;
        let s = fma64(x3, p.s[0], x);
        fma64(x7, s1, s) as f32
    } else {
        let x4 = x2 * x2;
        let c2 = fma64(x2, p.c[4], p.c[3]);
        let c1 = fma64(x2, p.c[1], p.c[0]);
        let x6 = x4 * x2;
        let c = fma64(x4, p.c[2], c1);
        fma64(x6, c2, c) as f32
    }
}

/// glibc's `sinf(y)` (`quad` 0) or `cosf(y)` (`quad` 1) for a finite `y`
/// (sinf.c, cosf.c): the two differ only in what `|y| < 2^-12` returns and
/// in the quadrant they pass to [`sinf_poly`]. `None` for `|y| >= 120`,
/// where glibc's `reduce_large` would be needed (fold_libm.rs has it; no
/// constant `fold_float` sees has needed it).
fn sincosf(y: f32, quad: i32) -> Option<f32> {
    let x = f64::from(y);
    let t = &SINCOSF_TABLE;
    if abstop12(y) < abstop12(f32::from_bits(0x3f49_0fdb)) {
        /* |y| < pi/4 (pio4f, compared by its top 12 bits) */
        if abstop12(y) < abstop12(f32::from_bits(0x3980_0000)) {
            /* |y| < 0x1p-12f */
            return Some(if quad == 0 { y } else { 1.0 });
        }
        return Some(sinf_poly(x, x * x, &t[0], quad));
    }
    if abstop12(y) >= abstop12(120.0) {
        return None;
    }
    /* reduce_fast (sincosf.h, TOINT_INTRINSICS 0): `(int32_t) r` truncates
     * (cvttsd2si); `x - n * hpi` is contracted into one fused operation */
    let r = x * t[0].hpi_inv;
    let n = ((r as i32).wrapping_add(0x80_0000)) >> 24;
    let x = fma64(-f64::from(n), t[0].hpi, x);
    let s = t[0].sign[(n & 3) as usize];
    let p = if n & 2 != 0 { &t[1] } else { &t[0] };
    Some(sinf_poly(x * s, x * x, p, n ^ quad))
}

/* ---- fma in core arithmetic ---- */

/// `a + b` and its rounding error, exactly (Knuth's TwoSum).
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

/// `a * b` and its rounding error, exactly where neither underflows
/// (Dekker's product, Veltkamp's split by 2^27 + 1).
fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let split = |v: f64| {
        let c = 134_217_729.0 * v;
        let h = c - (c - v);
        (h, v - h)
    };
    let p = a * b;
    let ((ah, al), (bh, bl)) = (split(a), split(b));
    (p, ((ah * bh - p) + ah * bl + al * bh) + al * bl)
}

/// `a + b` rounded to odd: an inexact sum whose last bit is even moves one
/// unit toward the exact value.
fn add_odd(a: f64, b: f64) -> f64 {
    let (s, e) = two_sum(a, b);
    if e == 0.0 || s.to_bits() & 1 == 1 {
        return s;
    }
    let bits = s.to_bits();
    f64::from_bits(if (e > 0.0) == (s > 0.0) { bits + 1 } else { bits - 1 })
}

/// `fma(a, b, c)`, the single rounding of `a * b + c`, for finite operands
/// whose product and sum neither overflow nor underflow (the case of
/// [`sincosf`]'s operands): Boldo and Melquiond's emulation, "Emulation of
/// a FMA and correctly-rounded sums: proved algorithms using rounding to
/// odd" (IEEE Trans. Computers 57(4), 2008), algorithm 5. `core` has no
/// `mul_add` on a `no_std` target.
fn fma64(a: f64, b: f64, c: f64) -> f64 {
    let (uh, ul) = two_prod(a, b);
    let (th, tl) = two_sum(c, uh);
    th + add_odd(tl, ul)
}

/// `x` rounded toward zero to an integer, exactly (by clearing the
/// fraction's bits).
fn trunc_exact(x: f32) -> f32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) & 0xff) as i32 - 127;
    if e < 0 {
        return f32::from_bits(bits & 0x8000_0000);
    }
    if e >= 23 {
        return x;
    }
    f32::from_bits(bits & !((1u32 << (23 - e)) - 1))
}

/// The largest integer not above `x`, exactly.
fn floor_exact(x: f32) -> f32 {
    let t = trunc_exact(x);
    if x < 0.0 && t != x {
        t - 1.0
    } else {
        t
    }
}

/// The correctly rounded square root of a normal, non-negative `x` (or of
/// zero), from the integer square root of its significand: `x = m * 2^e`
/// with `e` even, `sqrt(x) = isqrt(m << 48) * 2^(e / 2 - 24)`, with the
/// remainder as a sticky bit. The ~37-bit root and the sticky bit are exact
/// in an f64, whose conversion to f32 rounds to nearest-even once.
fn sqrt_exact(x: f32) -> Option<f32> {
    if x == 0.0 {
        return Some(x);
    }
    if x < 0.0 || !x.is_normal() {
        return None;
    }
    let bits = x.to_bits();
    let mut m = u128::from((bits & 0x7f_ffff) | 0x80_0000);
    let mut e = ((bits >> 23) & 0xff) as i32 - 150;
    if e & 1 != 0 {
        m <<= 1;
        e -= 1;
    }
    let n = m << 48;
    /* the integer square root, bit by bit */
    let (mut r, mut rem, mut bit) = (0u128, n, 1u128 << 126);
    while bit > rem {
        bit >>= 2;
    }
    while bit != 0 {
        if rem >= r + bit {
            rem -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    let root = (r << 1) | u128::from(rem != 0);
    /* root * 2^(e/2 - 25), every step exact in f64 */
    let k = e / 2 - 25;
    let scale = f64::from_bits(((1023 + k) as u64) << 52);
    Some((root as u64 as f64 * scale) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sqrt_exact` is IEEE's correctly rounded square root: checked against
    /// the host's `f32::sqrt` (an independent implementation) on every
    /// 4099th positive normal bit pattern and on exact squares, and the
    /// helpers `trunc_exact`/`floor_exact` against the host's.
    #[test]
    fn the_float_folds_are_the_hosts() {
        let mut n = 0u32;
        let mut bits = 0x0080_0000u32;
        while bits < 0x7f80_0000 {
            let x = f32::from_bits(bits);
            assert_eq!(super::sqrt_exact(x).map(f32::to_bits), Some(x.sqrt().to_bits()), "sqrt({x:e}) {bits:#x}");
            let neg = -x;
            assert_eq!(super::trunc_exact(x).to_bits(), x.trunc().to_bits(), "trunc({x:e})");
            assert_eq!(super::floor_exact(neg).to_bits(), neg.floor().to_bits(), "floor({neg:e})");
            bits += 4099;
            n += 1;
        }
        assert!(n > 500_000, "the sweep covered {n} values");
        for k in 1..=4096u32 {
            let x = (k * k) as f32 / 16.0;
            assert_eq!(super::sqrt_exact(x), Some(k as f32 / 4.0), "sqrt({x})");
        }
        assert_eq!(super::sqrt_exact(12.25), Some(3.5));
        assert_eq!(super::sqrt_exact(-1.0), None);
        assert_eq!(super::sqrt_exact(f32::from_bits(1)), None, "a denormal stays on the QPU");
        /* the exact transcendentals fold, the others do not */
        let fold = |op, x: f32| super::fold_float(op, x.to_bits(), 0, 0).map(f32::from_bits);
        assert_eq!(fold(AluOp::Flog2, 16.0), Some(4.0));
        assert_eq!(fold(AluOp::Flog2, 20.0), None);
        assert_eq!(fold(AluOp::Fexp2, -1.0), Some(0.5));
        assert_eq!(fold(AluOp::Fexp2, 0.5), None);
        assert_eq!(fold(AluOp::Fsin, 120.0), None, "past reduce_fast's range");
        assert_eq!(fold(AluOp::Frcp, 4.0), Some(0.25));
    }

    /// `fma64` is the host's `f64::mul_add` (the C library's `fma`) on
    /// random operands, near-cancellations and the products of
    /// [`sincosf`]'s polynomial.
    #[test]
    fn fma64_is_the_hosts_fma() {
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        /* a finite operand of exponent in [-60, 60] */
        let operand = |n: u64| f64::from_bits((n & 0x800f_ffff_ffff_ffff) | ((1023 - 60 + (n >> 52) % 121) << 52));
        for i in 0..1_000_000 {
            let (a, b) = (operand(next()), operand(next()));
            let c = match i % 3 {
                0 => operand(next()),
                /* near -a*b: the sum cancels */
                1 => -(a * b) * (1.0 + f64::from_bits(next() >> 12 & 0x000f_ffff) * f64::EPSILON),
                _ => -(a * b),
            };
            assert_eq!(super::fma64(a, b, c).to_bits(), a.mul_add(b, c).to_bits(), "fma({a:e}, {b:e}, {c:e})");
        }
    }

    /// Mesa's folds of `sin` and `cos` (`docs/notes/mali-libm-fold.md`
    /// section 3.1: `sin(3.0)` 0x3e1081c3, `cos(3.2)` 0xbf7f903f), the
    /// arguments of the dEQP vertex shaders that needed them
    /// (random.all_features.vertex.12: `sin(1.0)`, `cos(-2.5)`), and
    /// glibc's own bits wherever its `sinf` and `cosf` are the x86-64 FMA
    /// build's: every 997th binary32 below 120 in magnitude, both signs.
    #[test]
    fn sin_and_cos_are_glibcs() {
        let fold = |op, x: f32| super::fold_float(op, x.to_bits(), 0, 0);
        assert_eq!(fold(AluOp::Fsin, 3.0), Some(0x3e10_81c3));
        assert_eq!(fold(AluOp::Fcos, 3.2), Some(0xbf7f_903f));
        assert_eq!(fold(AluOp::Fsin, 1.0), Some(0x3f57_6aa4));
        assert_eq!(fold(AluOp::Fsin, -1.0), Some(0xbf57_6aa4));
        assert_eq!(fold(AluOp::Fcos, -2.5), Some(0xbf4d_17bf));
        assert_eq!(fold(AluOp::Fsin, -0.0), Some(0x8000_0000));
        assert_eq!(fold(AluOp::Fcos, -119.99), fold(AluOp::Fcos, 119.99));
        assert_eq!(fold(AluOp::Fcos, -120.0), None);
        /* glibc picks `__sinf_fma` on a CPU with FMA; elsewhere (another
         * libm, glibc's unfused build) the host is not the reference */
        #[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
        if std::is_x86_feature_detected!("fma") {
            sweep_against_host();
        }
    }

    #[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
    fn sweep_against_host() {
        let mut n = 0u32;
        let mut bits = 0u32;
        while bits < 0x42f0_0000 {
            for x in [f32::from_bits(bits), f32::from_bits(bits | 0x8000_0000)] {
                if x != 0.0 && !x.is_normal() {
                    continue;
                }
                let (s, c) = (std::hint::black_box(x).sin(), std::hint::black_box(x).cos());
                assert_eq!(super::sincosf(x, 0).map(f32::to_bits), Some(s.to_bits()), "sinf({x:e}) {:#x}", x.to_bits());
                assert_eq!(super::sincosf(x, 1).map(f32::to_bits), Some(c.to_bits()), "cosf({x:e}) {:#x}", x.to_bits());
                n += 1;
            }
            bits += 997;
        }
        assert!(n > 2_000_000, "the sweep covered {n} values");
    }
}
