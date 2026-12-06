// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2017-2026 Arm Limited
// SPDX-FileCopyrightText: 2022-2024 Alexei Sibidanov
// SPDX-FileCopyrightText: 2022-2024 Paul Zimmermann
//
// sinf, cosf, exp2f, log2f, powf, expf and logf are translated from Arm's
// optimized-routines release v26.07 (math/sinf.c, cosf.c, sincosf.h,
// sincosf_data.c, exp2f.c, exp2f_data.c, log2f.c, log2f_data.c, powf.c,
// powf_common.h, powf_log2_data.c, expf.c, logf.c, logf_data.c,
// math_config.h, math_errf.c; MIT OR Apache-2.0 WITH LLVM-exception, used
// under MIT; LICENSES/MIT.txt). asinf, acosf, atanf and atan2f are
// translated from CORE-MATH (MIT; LICENSES/MIT.txt) in the copies glibc
// 2.44 carries with CORE-MATH's MIT text. glibc 2.44 is only the library
// whose bits the results equal: it is run, not translated. NOTICE, entry 15.
//
//! The binary32 `sinf`, `cosf`, `exp2f`, `log2f` and `powf` that Mesa's
//! constant folds of `fsin`, `fcos`, `fexp2`, `flog2` and `fpow` call
//! (fold_helpers.rs), and `expf`, `logf`, `asinf`, `acosf`, `atanf` and
//! `atan2f`, which GLSL IR's folds of `exp`, `log`, `asin`, `acos` and
//! `atan` call (ir_expression_operation.py:455-456, :570-572, :752; read by
//! the translation's constant folding, glsl_const.rs, and the varyings
//! scan, varying_use.rs). Mesa calls the host's libm, so a fold must give
//! the bits of glibc 2.44's libm.so.6 on the reference host.
//!
//! Arm's functions are not correctly rounded: only the same algorithm, the
//! same tables, the same configuration and the same fused operations give
//! glibc's bits. The code below is Arm's text with its `math_config.h`
//! switches set to WANT_ROUNDING 1, WANT_ERRNO 1 (so WANT_ERRNO_UFLOW 1)
//! and TOINT_INTRINSICS 0 (HAVE_FAST_ROUND is 0 off AArch64), round to
//! nearest; the errno itself is not modelled. CORE-MATH's functions are
//! correctly rounded; their code below follows CORE-MATH's text all the
//! same.
//!
//! On x86-64 glibc picks the variants built with `-mfma -mavx2` when the CPU
//! has FMA and AVX2, the reference host's case: GCC contracts each
//! `a * b + c` into one fused multiply-add, which rounds once. Each `fma`
//! below is one of those (checked against the disassembly of libm.so.6's
//! `__sinf_fma`, `__exp2f_fma`, `__log2f_fma`, `__powf_fma`, `__expf_fma`
//! and `__logf_fma`, and of its `acosf`, `atanf` and `atan2f`, which have no
//! such variant and are built with FMA there); every other operation is a
//! plain double one. The tables are Arm's and CORE-MATH's, as bit patterns.

use super::fold_helpers::{add32, div32, fma32, fma64, mul32, sqrt64, sub32};

fn fma(a: f64, b: f64, c: f64) -> f64 {
    fma64(a, b, c)
}

const fn d(bits: u64) -> f64 {
    f64::from_bits(bits)
}

/* ---- math_errf.c (WANT_ERRNO; the errno itself is not modelled) ---- */

/// `__math_invalidf` (math_errf.c:61-66): (x - x) / (x - x).
fn invalidf(x: f32) -> f32 {
    let y = sub32(x, x);
    div32(y, y)
}

/// `xflowf` (math_errf.c:25-30): (sign ? -y : y) * y.
fn xflowf(sign: bool, y: f32) -> f32 {
    mul32(if sign { -y } else { y }, y)
}

/// `__math_oflowf` (math_errf.c:48-52).
fn oflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x7000_0000)) /* 0x1p97f */
}

/// `__math_uflowf` (math_errf.c:32-36).
fn uflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x1000_0000)) /* 0x1p-95f */
}

/// `__math_may_uflowf` (math_errf.c:38-46, WANT_ERRNO_UFLOW).
fn may_uflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x1a20_0000)) /* 0x1.4p-75f */
}

/// `__math_divzerof` (math_errf.c:54-59).
fn divzerof(sign: bool) -> f32 {
    div32(if sign { -1.0 } else { 1.0 }, 0.0)
}

/* ---- exp2f.c, exp2f_data.c ---- */

/// `tab` of exp2f_data.c:16-52 (N == 32).
#[rustfmt::skip]
const EXP2F_TAB: [u64; 32] = [
    0x3ff0000000000000, 0x3fefd9b0d3158574, 0x3fefb5586cf9890f, 0x3fef9301d0125b51,
    0x3fef72b83c7d517b, 0x3fef54873168b9aa, 0x3fef387a6e756238, 0x3fef1e9df51fdee1,
    0x3fef06fe0a31b715, 0x3feef1a7373aa9cb, 0x3feedea64c123422, 0x3feece086061892d,
    0x3feebfdad5362a27, 0x3feeb42b569d4f82, 0x3feeab07dd485429, 0x3feea47eb03a5585,
    0x3feea09e667f3bcd, 0x3fee9f75e8ec5f74, 0x3feea11473eb0187, 0x3feea589994cce13,
    0x3feeace5422aa0db, 0x3feeb737b0cdc5e5, 0x3feec49182a3f090, 0x3feed503b23e255d,
    0x3feee89f995ad3ad, 0x3feeff76f2fb5e47, 0x3fef199bdd85529c, 0x3fef3720dcef9069,
    0x3fef5818dcfba487, 0x3fef7c97337b9b5f, 0x3fefa4afa2a490da, 0x3fefd0765b6e4540,
];
/// `poly` (exp2f_data.c:60): 0x1.c6af84b912394p-5, 0x1.ebfce50fac4f3p-3,
/// 0x1.62e42ff0c52d6p-1
const EXP2F_POLY: [f64; 3] = [d(0x3fac6af84b912394), d(0x3fcebfce50fac4f3), d(0x3fe62e42ff0c52d6)];
/// `shift_scaled` (exp2f_data.c:53): 0x1.8p+52 / 32
const EXP2F_SHIFT_SCALED: f64 = d(0x42e8000000000000);

/// `exp2_inline` of powf.c:73-105 (TOINT_INTRINSICS 0) and the same lines
/// of exp2f.c:61-76 (there `sign_bias` is 0): 2^xd, the sign bias flips the
/// result's sign.
fn exp2_core(xd: f64, sign_bias: u64) -> f64 {
    let mut kd = xd + EXP2F_SHIFT_SCALED;
    let ki = kd.to_bits();
    kd -= EXP2F_SHIFT_SCALED;
    let r = xd - kd;
    let mut t = EXP2F_TAB[(ki % 32) as usize];
    t = t.wrapping_add(ki.wrapping_add(sign_bias) << 47);
    let s = f64::from_bits(t);
    let z = fma(EXP2F_POLY[0], r, EXP2F_POLY[1]);
    let r2 = r * r;
    let y = fma(EXP2F_POLY[2], r, 1.0);
    let y = fma(z, r2, y);
    y * s
}

/// `top12` (exp2f.c:29-33, expf.c:29-33).
fn top12(x: f32) -> u32 {
    x.to_bits() >> 20
}

/// `exp2f` (exp2f.c:35-77).
#[inline(never)]
pub(crate) fn exp2f(x: f32) -> f32 {
    let abstop = top12(x) & 0x7ff;
    if abstop >= top12(128.0) {
        if x.to_bits() == f32::NEG_INFINITY.to_bits() {
            return 0.0;
        }
        if abstop >= top12(f32::INFINITY) {
            return add32(x, x);
        }
        if x > 0.0 {
            return oflowf(false);
        }
        if x <= -150.0 {
            return uflowf(false);
        }
        if x < -149.0 {
            return may_uflowf(false);
        }
    }
    exp2_core(f64::from(x), 0) as f32
}

/* ---- log2f.c, log2f_data.c, powf_log2_data.c ---- */

/// (invc, logc): `tab` of log2f_data.c:11-28, the same as powf_log2_data.c:11-28
/// (POWF_SCALE is 1 with TOINT_INTRINSICS 0).
#[rustfmt::skip]
const LOG2F_TAB: [(u64, u64); 16] = [
    (0x3ff661ec79f8f3be, 0xbfdefec65b963019), (0x3ff571ed4aaf883d, 0xbfdb0b6832d4fca4),
    (0x3ff49539f0f010b0, 0xbfd7418b0a1fb77b), (0x3ff3c995b0b80385, 0xbfd39de91a6dcf7b),
    (0x3ff30d190c8864a5, 0xbfd01d9bf3f2b631), (0x3ff25e227b0b8ea0, 0xbfc97c1d1b3b7af0),
    (0x3ff1bb4a4a1a343f, 0xbfc2f9e393af3c9f), (0x3ff12358f08ae5ba, 0xbfb960cbbf788d5c),
    (0x3ff0953f419900a7, 0xbfaa6f9db6475fce), (0x3ff0000000000000, 0x0000000000000000),
    (0x3fee608cfd9a47ac, 0x3fb338ca9f24f53d), (0x3feca4b31f026aa0, 0x3fc476a9543891ba),
    (0x3feb2036576afce6, 0x3fce840b4ac4e4d2), (0x3fe9c2d163a1aa2d, 0x3fd40645f0c6651c),
    (0x3fe886e6037841ed, 0x3fd88e9c2c1b9ff8), (0x3fe767dcf5534862, 0x3fdce0a44eb17bcc),
];
/// `poly` of log2f_data.c:29-32.
const LOG2F_POLY: [f64; 4] =
    [d(0xbfd712b6f70a7e4d), d(0x3fdecabf496832e0), d(0xbfe715479ffae3de), d(0x3ff715475f35c8b8)];
/// `poly` of powf_log2_data.c:29-33.
const POWF_LOG2_POLY: [f64; 5] =
    [d(0x3fd27616c9496e0b), d(0xbfd71969a075c67a), d(0x3fdec70a6ca7badd), d(0xbfe7154748bef6c8), d(0x3ff71547652ab82b)];
/// `OFF` of log2f.c, logf.c and powf.c.
const OFF: u32 = 0x3f33_0000;

/// `log2f` (log2f.c:27-77).
#[inline(never)]
pub(crate) fn log2f(x: f32) -> f32 {
    let mut ix = x.to_bits();
    if ix == 0x3f80_0000 {
        return 0.0;
    }
    if ix.wrapping_sub(0x0080_0000) >= 0x7f80_0000 - 0x0080_0000 {
        if ix.wrapping_mul(2) == 0 {
            return divzerof(true);
        }
        if ix == 0x7f80_0000 {
            return x;
        }
        if ix & 0x8000_0000 != 0 || ix.wrapping_mul(2) >= 0xff00_0000 {
            return invalidf(x);
        }
        ix = mul32(x, f32::from_bits(0x4b00_0000)).to_bits(); /* 0x1p23f */
        ix = ix.wrapping_sub(23 << 23);
    }
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> 19) % 16) as usize;
    let top = tmp & 0xff80_0000;
    let iz = ix.wrapping_sub(top);
    let k = (tmp as i32) >> 23;
    let (invc, logc) = (d(LOG2F_TAB[i].0), d(LOG2F_TAB[i].1));
    let z = f64::from(f32::from_bits(iz));
    let r = fma(z, invc, -1.0);
    let y0 = logc + f64::from(k);
    let r2 = r * r;
    let y = fma(LOG2F_POLY[1], r, LOG2F_POLY[2]);
    let y = fma(LOG2F_POLY[0], r2, y);
    let p = fma(LOG2F_POLY[3], r, y0);
    fma(y, r2, p) as f32
}

/* ---- expf.c (with exp2f_data.c's tables) ---- */

/// `invln2_scaled` (exp2f_data.c:66): 0x1.71547652b82fep+0 * 32
const EXPF_INVLN2_SCALED: f64 = d(0x40471547652b82fe);
/// `poly_scaled` (exp2f_data.c:73): `poly` divided by 32^3, 32^2 and 32
const EXPF_POLY_SCALED: [f64; 3] = [d(0x3ebc6af84b912394), d(0x3f2ebfce50fac4f3), d(0x3f962e42ff0c52d6)];
/// `shift` (exp2f_data.c:65): 0x1.8p+52
const EXPF_SHIFT: f64 = d(0x4338000000000000);

/// `expf` (expf.c:35-88, TOINT_INTRINSICS 0). glibc's `__expf_fma` fuses
/// both products of `z = InvLn2N * xd` into their two users
/// (`kd = z + SHIFT`, `r = z - kd`) and the three of the polynomial.
#[inline(never)]
pub(crate) fn expf(x: f32) -> f32 {
    let abstop = top12(x) & 0x7ff;
    if abstop >= top12(88.0) {
        if x.to_bits() == f32::NEG_INFINITY.to_bits() {
            return 0.0;
        }
        if abstop >= top12(f32::INFINITY) {
            return add32(x, x);
        }
        if x > f32::from_bits(0x42b1_7217) {
            /* 0x1.62e42ep6f: log(0x1p128) */
            return oflowf(false);
        }
        if x < f32::from_bits(0xc2cf_f1b4) {
            /* -0x1.9fe368p6f: log(0x1p-150) */
            return uflowf(false);
        }
        if x < f32::from_bits(0xc2ce_8ecf) {
            /* -0x1.9d1d9ep6f: log(0x1p-149) */
            return may_uflowf(false);
        }
    }
    let xd = f64::from(x);
    let mut kd = fma(EXPF_INVLN2_SCALED, xd, EXPF_SHIFT);
    let ki = kd.to_bits();
    kd -= EXPF_SHIFT;
    let r = fma(EXPF_INVLN2_SCALED, xd, -kd);
    let t = EXP2F_TAB[(ki % 32) as usize].wrapping_add(ki << 47);
    let s = f64::from_bits(t);
    let c = &EXPF_POLY_SCALED;
    let z = fma(c[0], r, c[1]);
    let r2 = r * r;
    let y = fma(c[2], r, 1.0);
    let y = fma(z, r2, y);
    (y * s) as f32
}

/* ---- logf.c, logf_data.c ---- */

/// (invc, logc): `tab` of logf_data.c:11-28; invc is log2f's, logc the
/// natural logarithm of c.
#[rustfmt::skip]
const LOGF_TAB: [(u64, u64); 16] = [
    (0x3ff661ec79f8f3be, 0xbfd57bf7808caade), (0x3ff571ed4aaf883d, 0xbfd2bef0a7c06ddb),
    (0x3ff49539f0f010b0, 0xbfd01eae7f513a67), (0x3ff3c995b0b80385, 0xbfcb31d8a68224e9),
    (0x3ff30d190c8864a5, 0xbfc6574f0ac07758), (0x3ff25e227b0b8ea0, 0xbfc1aa2bc79c8100),
    (0x3ff1bb4a4a1a343f, 0xbfba4e76ce8c0e5e), (0x3ff12358f08ae5ba, 0xbfb1973c5a611ccc),
    (0x3ff0953f419900a7, 0xbfa252f438e10c1e), (0x3ff0000000000000, 0x0000000000000000),
    (0x3fee608cfd9a47ac, 0x3faaa5aa5df25984), (0x3feca4b31f026aa0, 0x3fbc5e53aa362eb4),
    (0x3feb2036576afce6, 0x3fc526e57720db08), (0x3fe9c2d163a1aa2d, 0x3fcbc2860d224770),
    (0x3fe886e6037841ed, 0x3fd1058bc8a07ee1), (0x3fe767dcf5534862, 0x3fd4043057b6ee09),
];
/// `ln2` (logf_data.c:29): 0x1.62e42fefa39efp-1
const LOGF_LN2: f64 = d(0x3fe62e42fefa39ef);
/// `poly` of logf_data.c:31-33.
const LOGF_POLY: [f64; 3] = [d(0xbfd00ea348b88334), d(0x3fd5575b0be00b6a), d(0xbfdffffef20a4123)];

/// `logf` (logf.c:28-76). glibc's `__logf_fma` fuses `z * invc - 1`,
/// `k * Ln2 + logc` and the three products of the polynomial; `y0 + r`
/// stays a plain add.
#[inline(never)]
pub(crate) fn logf(x: f32) -> f32 {
    let mut ix = x.to_bits();
    if ix == 0x3f80_0000 {
        return 0.0;
    }
    if ix.wrapping_sub(0x0080_0000) >= 0x7f80_0000 - 0x0080_0000 {
        if ix.wrapping_mul(2) == 0 {
            return divzerof(true);
        }
        if ix == 0x7f80_0000 {
            return x;
        }
        if ix & 0x8000_0000 != 0 || ix.wrapping_mul(2) >= 0xff00_0000 {
            return invalidf(x);
        }
        ix = mul32(x, f32::from_bits(0x4b00_0000)).to_bits(); /* 0x1p23f */
        ix = ix.wrapping_sub(23 << 23);
    }
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> 19) % 16) as usize;
    let k = (tmp as i32) >> 23;
    let iz = ix.wrapping_sub(tmp & 0xff80_0000);
    let (invc, logc) = (d(LOGF_TAB[i].0), d(LOGF_TAB[i].1));
    let z = f64::from(f32::from_bits(iz));
    let r = fma(z, invc, -1.0);
    let y0 = fma(f64::from(k), LOGF_LN2, logc);
    let a = &LOGF_POLY;
    let r2 = r * r;
    let y = fma(a[1], r, a[2]);
    let y = fma(a[0], r2, y);
    fma(y, r2, y0 + r) as f32
}

/* ---- powf.c, powf_common.h ---- */

/// `log2_inline` (powf.c:30-62, POWF_SCALE_BITS 0).
fn powf_log2(ix: u32) -> f64 {
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> 19) % 16) as usize;
    let top = tmp & 0xff80_0000;
    let iz = ix.wrapping_sub(top);
    let k = (top as i32) >> 23;
    let (invc, logc) = (d(LOG2F_TAB[i].0), d(LOG2F_TAB[i].1));
    let z = f64::from(f32::from_bits(iz));
    let r = fma(z, invc, -1.0);
    let y0 = logc + f64::from(k);
    let a = &POWF_LOG2_POLY;
    let r2 = r * r;
    let y = fma(a[0], r, a[1]);
    let p = fma(a[2], r, a[3]);
    let r4 = r2 * r2;
    let q = fma(a[4], r, y0);
    let q = fma(p, r2, q);
    fma(y, r4, q)
}

/// `checkint` (powf_common.h:15-28): 0 not an integer, 1 odd, 2 even.
fn checkint(iy: u32) -> u32 {
    let e = (iy >> 23) & 0xff;
    if e < 0x7f {
        return 0;
    }
    if e > 0x7f + 23 {
        return 2;
    }
    if iy & ((1 << (0x7f + 23 - e)) - 1) != 0 {
        return 0;
    }
    if iy & (1 << (0x7f + 23 - e)) != 0 {
        return 1;
    }
    2
}

/// `zeroinfnan` (powf_common.h:31-35).
fn zeroinfnan(ix: u32) -> bool {
    ix.wrapping_mul(2).wrapping_sub(1) >= 2 * 0x7f80_0000 - 1
}

/// `issignalingf_inline` (math_config.h:254-261, IEEE_754_2008_SNAN 1).
fn issignalingf(x: f32) -> bool {
    let ix = x.to_bits();
    2u32.wrapping_mul(ix ^ 0x0040_0000) > 2 * 0x7fc0_0000
}

/// `powf` (powf.c:107-202).
#[inline(never)]
pub(crate) fn powf(x: f32, y: f32) -> f32 {
    const SIGN_BIAS: u64 = 1 << (5 + 11);
    let mut sign_bias = 0u64;
    let mut ix = x.to_bits();
    let iy = y.to_bits();
    if ix.wrapping_sub(0x0080_0000) >= 0x7f80_0000 - 0x0080_0000 || zeroinfnan(iy) {
        if zeroinfnan(iy) {
            if iy.wrapping_mul(2) == 0 {
                return if issignalingf(x) { add32(x, y) } else { 1.0 };
            }
            if ix == 0x3f80_0000 {
                return if issignalingf(y) { add32(x, y) } else { 1.0 };
            }
            if ix.wrapping_mul(2) > 2 * 0x7f80_0000 || iy.wrapping_mul(2) > 2 * 0x7f80_0000 {
                return add32(x, y);
            }
            if ix.wrapping_mul(2) == 2 * 0x3f80_0000 {
                return 1.0;
            }
            if (ix.wrapping_mul(2) < 2 * 0x3f80_0000) == (iy & 0x8000_0000 == 0) {
                return 0.0;
            }
            return mul32(y, y);
        }
        if zeroinfnan(ix) {
            let mut x2 = mul32(x, x);
            if ix & 0x8000_0000 != 0 && checkint(iy) == 1 {
                x2 = -x2;
                sign_bias = 1;
            }
            if ix.wrapping_mul(2) == 0 && iy & 0x8000_0000 != 0 {
                return divzerof(sign_bias != 0);
            }
            return if iy & 0x8000_0000 != 0 { div32(1.0, x2) } else { x2 };
        }
        if ix & 0x8000_0000 != 0 {
            let yint = checkint(iy);
            if yint == 0 {
                return invalidf(x);
            }
            if yint == 1 {
                sign_bias = SIGN_BIAS;
            }
            ix &= 0x7fff_ffff;
        }
        if ix < 0x0080_0000 {
            ix = mul32(x, f32::from_bits(0x4b00_0000)).to_bits(); /* 0x1p23f */
            ix &= 0x7fff_ffff;
            ix = ix.wrapping_sub(23 << 23);
        }
    }
    let ylogx = f64::from(y) * powf_log2(ix);
    if (ylogx.to_bits() >> 47) & 0xffff >= 126.0f64.to_bits() >> 47 {
        if ylogx <= -150.0 {
            return uflowf(sign_bias != 0);
        }
        if ylogx < -149.0 {
            return may_uflowf(sign_bias != 0);
        }
        if ylogx > d(0x405fffffffa3aae2) {
            /* 0x1.fffffffa3aae2p+6 */
            if ylogx > d(0x405fffffffd1d571) {
                /* 0x1.fffffffd1d571p+6: |x^y| > 0x1.ffffffp127 */
                return oflowf(sign_bias != 0);
            }
            /* |x^y| > 0x1.fffffep127: does the rounding mode round away
             * from 0? (in round to nearest it does not) */
            if ylogx != d(0x405fffffffa3aae3) {
                /* 0x1.fffffffa3aae3p+6 */
                let x = f32::from_bits(0x3300_0000); /* 0x1p-25f */
                if (sign_bias == 0 && add32(1.0, x) != 1.0) || (sign_bias != 0 && sub32(-1.0, x) != -1.0) {
                    return oflowf(sign_bias != 0);
                }
            }
            return if sign_bias != 0 { f32::from_bits(0xff7f_ffff) } else { f32::from_bits(0x7f7f_ffff) };
        }
    }
    exp2_core(ylogx, sign_bias) as f32
}

/* ---- sinf.c, cosf.c, sincosf.h, sincosf_data.c ---- */

/// `sincos_t` (sincosf.h:18-25).
struct SinCos {
    sign: [f64; 4],
    hpi_inv: f64,
    hpi: f64,
    c: [f64; 5],
    s: [f64; 3],
}

/// `__sincosf_table` (sincosf_data.c:15-51, TOINT_INTRINSICS 0).
const SINCOSF_TABLE: [SinCos; 2] = [
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: d(0x41645f306dc9c883),
        hpi: d(0x3ff921fb54442d18),
        c: [1.0, d(0xbfdffffffd0c621c), d(0x3fa55553e1068f19), d(0xbf56c087e89a359d), d(0x3ef99343027bf8c3)],
        s: [d(0xbfc555545995a603), d(0x3f81107605230bc4), d(0xbf2994eb3774cf24)],
    },
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: d(0x41645f306dc9c883),
        hpi: d(0x3ff921fb54442d18),
        c: [-1.0, d(0x3fdffffffd0c621c), d(0xbfa55553e1068f19), d(0x3f56c087e89a359d), d(0xbef99343027bf8c3)],
        s: [d(0xbfc555545995a603), d(0x3f81107605230bc4), d(0xbf2994eb3774cf24)],
    },
];

/// `__inv_pio4` (sincosf_data.c:55-63).
#[rustfmt::skip]
const INV_PIO4: [u32; 24] = [
    0xa2, 0xa2f9, 0xa2f983, 0xa2f9836e, 0xf9836e4e, 0x836e4e44, 0x6e4e4415, 0x4e441529, 0x441529fc, 0x1529fc27,
    0x29fc2757, 0xfc2757d1, 0x2757d1f5, 0x57d1f534, 0xd1f534dd, 0xf534ddc0, 0x34ddc0db, 0xddc0db62, 0xc0db6295,
    0xdb629599, 0x6295993c, 0x95993c43, 0x993c4390, 0x3c439041,
];

/// `pi63` (sincosf.h:13): 2pi * 2^-64
const PI63: f64 = d(0x3c1921fb54442d18);
/// `pio4f` (sincosf.h:15): pi / 4 as a float
const PIO4: u32 = 0x3f49_0fdb;

/// `abstop12` (sincosf.h:31-35).
fn abstop12(x: f32) -> u32 {
    (x.to_bits() >> 20) & 0x7ff
}

/// `reduce_fast` (sincosf.h:102-120, TOINT_INTRINSICS 0).
fn reduce_fast(x: f64, p: &SinCos) -> (f64, i32) {
    let r = x * p.hpi_inv;
    /* (int32_t) r: cvttsd2si, r is in range for |x| < 120 */
    let n = ((r as i32).wrapping_add(0x80_0000)) >> 24;
    (fma(-f64::from(n), p.hpi, x), n)
}

/// `reduce_large` (sincosf.h:129-150).
fn reduce_large(xi: u32) -> (f64, i32) {
    let k = ((xi >> 26) & 15) as usize;
    let shift = (xi >> 23) & 7;
    let xi = ((xi & 0xff_ffff) | 0x80_0000) << shift;
    let mut res0 = u64::from(xi.wrapping_mul(INV_PIO4[k]));
    let res1 = u64::from(xi) * u64::from(INV_PIO4[k + 4]);
    let res2 = u64::from(xi) * u64::from(INV_PIO4[k + 8]);
    res0 = (res2 >> 32) | (res0 << 32);
    res0 = res0.wrapping_add(res1);
    let n = res0.wrapping_add(1 << 61) >> 62;
    res0 = res0.wrapping_sub(n << 62);
    let x = res0 as i64 as f64;
    (x * PI63, n as i32)
}

/// `sinf_poly` (sincosf.h:69-95).
fn sinf_poly(x: f64, x2: f64, p: &SinCos, n: i32) -> f32 {
    if n & 1 == 0 {
        let x3 = x * x2;
        let s1 = fma(x2, p.s[2], p.s[1]);
        let x7 = x3 * x2;
        let s = fma(x3, p.s[0], x);
        fma(x7, s1, s) as f32
    } else {
        let x4 = x2 * x2;
        let c2 = fma(x2, p.c[4], p.c[3]);
        let c1 = fma(x2, p.c[1], p.c[0]);
        let x6 = x4 * x2;
        let c = fma(x4, p.c[2], c1);
        fma(x6, c2, c) as f32
    }
}

/// The body of `sinf` (sinf.c:18-69) with `quad` 0 and of `cosf`
/// (cosf.c:19-65) with `quad` 1: the two differ only in what `|y| <
/// 0x1p-12` returns and in the quadrant they pass to `sinf_poly` (`n` and
/// `n ^ 1`). sinf's `force_eval_float` for tiny `y` raises a flag only.
#[inline(never)]
fn sincosf(y: f32, quad: i32) -> f32 {
    let x = f64::from(y);
    let t = &SINCOSF_TABLE;
    if abstop12(y) < abstop12(f32::from_bits(PIO4)) {
        let x2 = x * x;
        if abstop12(y) < abstop12(f32::from_bits(0x3980_0000)) {
            /* 0x1p-12f */
            return if quad == 0 { y } else { 1.0 };
        }
        return sinf_poly(x, x2, &t[0], quad);
    }
    if abstop12(y) < abstop12(120.0) {
        let (x, n) = reduce_fast(x, &t[0]);
        let s = t[0].sign[(n & 3) as usize];
        let p = if n & 2 != 0 { &t[1] } else { &t[0] };
        return sinf_poly(x * s, x * x, p, n ^ quad);
    }
    if abstop12(y) < abstop12(f32::INFINITY) {
        let xi = y.to_bits();
        let sign = (xi >> 31) as i32;
        let (x, n) = reduce_large(xi);
        let s = t[0].sign[((n + sign) & 3) as usize];
        let p = if (n + sign) & 2 != 0 { &t[1] } else { &t[0] };
        return sinf_poly(x * s, x * x, p, n ^ quad);
    }
    invalidf(y)
}

/// `sinf` (sinf.c:18-69).
pub(crate) fn sinf(y: f32) -> f32 {
    sincosf(y, 0)
}

/// `cosf` (cosf.c:19-65).
pub(crate) fn cosf(y: f32) -> f32 {
    sincosf(y, 1)
}

/* ---- CORE-MATH's asinf (MIT): glibc's e_asinf.c, s_asincosf_data.c ---- */

#[rustfmt::skip]
const ASINCOSF_C0: [f64; 12] = [
    d(0x3fc555555555529c), d(0x3fb333333337e0dd), d(0x3fa6db6db3b4465e),
    d(0x3f9f1c72e13ac306), d(0x3f96e89cebe06bc4), d(0x3f91c6dcf5289094),
    d(0x3f8c6dbbcc7c6315), d(0x3f88f8dc2615e996), d(0x3f7a5833b7bf15e8),
    d(0x3f943f44ace1665c), d(0xbf90fb17df881c73), d(0x3fa07520c026b2d6),
];
#[rustfmt::skip]
const ASINCOSF_C1: [f64; 12] = [
    d(0x3ff6a09e667f3bcb), d(0x3fbe2b7dddff2db9), d(0x3f9b27247ab42dbc),
    d(0x3f802995cc4e0744), d(0x3f65ffb0276ec8ea), d(0x3f5033885a928dec),
    d(0x3f3911f2be23f8c7), d(0x3f24c3c55d2437fd), d(0x3f0af477e1d7b461),
    d(0x3f0abd6bdff67dcb), d(0xbef1717e86d0fa28), d(0x3ef6ff526de46023),
];
#[rustfmt::skip]
const ASINF_B: [f64; 16] = [
    d(0x3ff0000000000005), d(0x3fc55557aeca105d), d(0x3fb3314ec3db7d12),
    d(0x3fa775738a5a6f92), d(0x3f75d5f7ce1c8538), d(0x3fd605c6d58740f0),
    d(0xc005728b732d73c6), d(0x402f152170f151eb), d(0xc04f962ea3ca992e),
    d(0x40671971e17375a0), d(0xc07860512b4ba230), d(0x40826a3b8d4bdb14),
    d(0xc0836f2ea5698b51), d(0x407b3d722aebfa2e), d(0xc066cf89703b1289),
    d(0x4041518af6a65e2d),
];

/// `poly12` (e_asinf.c:44-60, e_acosf.c:53-68), each `a + b * c` fused as
/// libm.so.6's code of it has them (asinf's out-of-line copy, acosf's
/// inlined one).
fn poly12(z: f64, c: &[f64; 12]) -> f64 {
    let z2 = z * z;
    let z4 = z2 * z2;
    let c0 = fma(z, c[1], c[0]);
    let c2 = fma(z, c[3], c[2]);
    let c4 = fma(z, c[5], c[4]);
    let c6 = fma(z, c[7], c[6]);
    let c8 = fma(z, c[9], c[8]);
    let c10 = fma(z, c[11], c[10]);
    let c0 = fma(c2, z2, c0);
    let c4 = fma(c6, z2, c4);
    let c8 = fma(z2, c10, c8);
    fma(z4, fma(z4, c8, c4), c0)
}

/// CORE-MATH's correctly rounded arc-sine (src/binary32/asin/asinf.c,
/// revision bc385c2), in the copy glibc 2.44 carries with its MIT text
/// (sysdeps/ieee754/flt-32/e_asinf.c:61-119): any exact evaluation gives its bits, so the
/// products and sums here are the source's, unfused (but [`poly12`]'s).
#[inline(never)]
pub(crate) fn asinf(x: f32) -> f32 {
    const PI2: f64 = d(0x3ff921fb54442d18);
    let xs = f64::from(x);
    let ax = x.to_bits() << 1;
    let sign = x.to_bits() & 0x8000_0000;
    if ax > 0x7f << 24 {
        if ax > 0xff << 24 {
            return add32(x, x); /* NaN */
        }
        return invalidf(0.0);
    }
    if ax < 0x7ec2_9000 {
        if ax < 115 << 24 {
            /* fmaf(x, 0x1p-25f, x): the double sum of these two is exact */
            return (xs * d(0x3e60000000000000) + xs) as f32;
        }
        let b = &ASINF_B;
        let z = xs;
        let z2 = z * z;
        let z4 = z2 * z2;
        let z8 = z4 * z4;
        let z16 = z8 * z8;
        let r = z
            * ((((b[0] + z2 * b[1]) + z4 * (b[2] + z2 * b[3])) + z8 * ((b[4] + z2 * b[5]) + z4 * (b[6] + z2 * b[7])))
                + z16
                    * (((b[8] + z2 * b[9]) + z4 * (b[10] + z2 * b[11]))
                        + z8 * ((b[12] + z2 * b[13]) + z4 * (b[14] + z2 * b[15]))));
        let ub = r as f32;
        let lb = (r - z * f64::from(f32::from_bits(0x3077_d476))) as f32; /* 0x1.efa8ebp-31f */
        if ub == lb {
            return ub;
        }
    }
    let r = if ax < 0x7e << 24 {
        let z = xs;
        let z2 = z * z;
        z + (z * z2) * poly12(z2, &ASINCOSF_C0)
    } else {
        if ax == 0x7e55_688a {
            return add32(
                f32::from_bits(0x3f3a_dc51 | sign), /* copysignf(0x1.75b8a2p-1f, x) */
                f32::from_bits(0x3280_0000 | sign), /* copysignf(0x1p-26f, x) */
            );
        }
        if ax == 0x7e10_7434 {
            return add32(
                f32::from_bits(0x3f0f_a5b2 | sign), /* 0x1.1f4b64p-1f */
                f32::from_bits(0x3280_0000 | sign),
            );
        }
        let z = 1.0 - f64::from(f32::from_bits(x.to_bits() & 0x7fff_ffff));
        let s = sqrt64(z);
        let r = PI2 - s * poly12(z, &ASINCOSF_C1);
        f64::from_bits(r.to_bits() & !(1 << 63) | u64::from(sign) << 32)
    };
    r as f32
}

/* ---- CORE-MATH's acosf (MIT): glibc's e_acosf.c ---- */

#[rustfmt::skip]
const ACOSF_B: [f64; 16] = [
    d(0x3fefffffffd9ccb8), d(0x3fc5555c94838007), d(0x3fb32ded4b7c20fa),
    d(0x3fa8566df703309e), d(0xbf9980c959bec9a3), d(0x3fe56fbb04998344),
    d(0xc01403d8e4c49f52), d(0x403b06c3e9f311ea), d(0xc059ea97c4e2c21f),
    d(0x407200b8261cc61b), d(0xc082274c2799a5c7), d(0x408a558a59cc19d3),
    d(0xc08aca4b6a529ff0), d(0x408228744703f813), d(0xc06d7dbb0b322228),
    d(0x4045c2018c0c0105),
];

/// CORE-MATH's correctly rounded arc-cosine (src/binary32/acos/acosf.c,
/// revision 56dd347), in the copy glibc 2.44 carries with its MIT text
/// (sysdeps/ieee754/flt-32/e_acosf.c:37-51 `as_special`, :70-131). Every `a + b * c` is
/// fused as libm.so.6's code has it, `pi/2 - z * p` of the fast path too.
#[inline(never)]
pub(crate) fn acosf(x: f32) -> f32 {
    const PI2: f64 = d(0x3ff921fb54442d18);
    let xs = f64::from(x);
    let t = x.to_bits();
    let ax = t << 1;
    if ax >= 0x7f << 24 {
        if t == 0x3f80_0000 {
            return 0.0; /* x = 1 */
        }
        if t == 0xbf80_0000 {
            /* x = -1: 0x1.921fb6p+1f + -0x1p-24f */
            return add32(f32::from_bits(0x4049_0fdb), f32::from_bits(0xb380_0000));
        }
        if ax > 0xff << 24 {
            return add32(x, x); /* NaN */
        }
        return invalidf(0.0);
    }
    if ax < 0x7ec2_a1dc {
        /* |x| < 0x1.c2a1dcp-1 */
        if ax <= 0x4000_0000 {
            return PI2 as f32; /* |x| < 2^-63 */
        }
        let b = &ACOSF_B;
        let z = xs;
        let z2 = z * z;
        let z4 = z2 * z2;
        let z8 = z4 * z4;
        let z16 = z8 * z8;
        let lo = fma(
            z8,
            fma(z4, fma(z2, b[7], b[6]), fma(z2, b[5], b[4])),
            fma(z4, fma(z2, b[3], b[2]), fma(z2, b[1], b[0])),
        );
        let hi = fma(
            z8,
            fma(z4, fma(z2, b[15], b[14]), fma(z2, b[13], b[12])),
            fma(z4, fma(z2, b[11], b[10]), fma(z2, b[9], b[8])),
        );
        let p = fma(z16, hi, lo);
        let ub = fma(-z, p, d(0x3ff921fb54574191)) as f32; /* 0x1.921fb54574191p+0 */
        let lb = fma(-z, p, d(0x3ff921fb543118a0)) as f32; /* 0x1.921fb543118ap+0 */
        if ub == lb {
            return ub;
        }
    }
    /* the accurate path */
    let r = if ax < 0x7e << 24 {
        if t == 0x3288_85a3 {
            /* 0x1.921fb6p+0f + 0x1p-25f */
            return add32(f32::from_bits(0x3fc9_0fdb), f32::from_bits(0x3300_0000));
        }
        if t == 0x3982_6222 {
            /* 0x1.920f6ap+0f + 0x1p-25f */
            return add32(f32::from_bits(0x3fc9_07b5), f32::from_bits(0x3300_0000));
        }
        let x2 = xs * xs;
        fma(-(xs * x2), poly12(x2, &ASINCOSF_C0), PI2 - xs)
    } else {
        let z = 1.0 - xs.abs();
        /* copysign (sqrt (z), xs) */
        let s = f64::from_bits(sqrt64(z).to_bits() | u64::from(t >> 31) << 63);
        let o = if t >> 31 != 0 { d(0x400921fb54442d18) } else { 0.0 };
        fma(s, poly12(z, &ASINCOSF_C1), o)
    };
    r as f32
}

/* ---- CORE-MATH's atanf (MIT): glibc's s_atanf.c ---- */

#[rustfmt::skip]
const ATANF_CN: [f64; 7] = [
    d(0x3fd51eccde075d67), d(0x3fea76bb5637f2f2), d(0x3fe81e0eed20de88), d(0x3fd376c8ca67d11d),
    d(0x3faaec7b69202ac6), d(0x3f69561899acc73e), d(0x3efbf9fa5b67e600),
];
#[rustfmt::skip]
const ATANF_CD: [f64; 7] = [
    d(0x3fd51eccde075d66), d(0x3fedfbdd7b392d28), d(0x3ff0000000000000), d(0x3fdfd22bf0e89b54),
    d(0x3fbd91ff8b576282), d(0x3f8653ea99fc9bb0), d(0x3f31e7fcc202340a),
];

/// The numerator or denominator of s_atanf.c:83-97 (and e_atan2f.c:181-194):
/// `c[0] + z2 c[1] + z4 (c[2] + z2 c[3]) + z8 (c[4] + z2 c[5] + z4 c[6])`,
/// each `a + b * c` fused as libm.so.6's code has it.
fn atan_poly(c: &[f64; 7], z2: f64, z4: f64, z8: f64) -> f64 {
    let c0 = fma(z2, c[1], c[0]);
    let c2 = fma(z2, c[3], c[2]);
    let c4 = fma(z2, c[5], c[4]);
    let c0 = fma(z4, c2, c0);
    let c4 = fma(z4, c[6], c4);
    fma(z8, c4, c0)
}

/// CORE-MATH's correctly rounded arc-tangent (src/binary32/atan/atanf.c,
/// revision a8066a5), in the copy glibc 2.44 carries with its MIT text
/// (sysdeps/ieee754/flt-32/s_atanf.c:32-112).
#[inline(never)]
pub(crate) fn atanf(x: f32) -> f32 {
    const PI2: f64 = d(0x3ff921fb54442d18);
    let t = x.to_bits();
    let e = (t >> 23) & 0xff;
    let gt = e >= 127;
    let ta = t & 0x7fff_ffff;
    let sign = u64::from(t >> 31) << 63;
    if ta >= 0x4c70_0518 {
        /* |x| > 0x1.e00a3p+25 */
        if ta > 0x7f80_0000 {
            return add32(x, x); /* NaN */
        }
        return f64::from_bits(PI2.to_bits() | sign) as f32;
    }
    if e < 127 - 13 {
        if e < 127 - 25 {
            if t << 1 == 0 {
                return x;
            }
            return fma32(-x, f32::from_bits(ta), x);
        }
        /* fmaf (-0x1.5555555555555p-2f * x, x * x, x) */
        return fma32(mul32(f32::from_bits(0xbeaa_aaab), x), mul32(x, x), x);
    }
    let z = if gt { 1.0 / f64::from(x) } else { f64::from(x) };
    let z2 = z * z;
    let z4 = z2 * z2;
    let z8 = z4 * z4;
    let r = atan_poly(&ATANF_CN, z2, z4, z8) * z / atan_poly(&ATANF_CD, z2, z4, z8);
    if !gt {
        return r as f32;
    }
    /* copysign (PI_OVER2_L, z) - r + copysign (PI_OVER2_H, z) */
    let r = (f64::from_bits(d(0x3f80fdaa22168c23).to_bits() | sign) - r)
        + f64::from_bits(d(0x3ff9000000000000).to_bits() | sign);
    r as f32
}

/* ---- CORE-MATH's atan2f (MIT): glibc's e_atan2f.c ---- */

#[rustfmt::skip]
const ATAN2F_CN: [f64; 7] = [
    d(0x3ff0000000000000), d(0x40040e0698f94c35), d(0x400248c5da347f0d), d(0x3fed873386572976),
    d(0x3fc46fa40b20f1d0), d(0x3f833f5e041eed0f), d(0x3f1546bbf28667c5),
];
#[rustfmt::skip]
const ATAN2F_CD: [f64; 7] = [
    d(0x3ff0000000000000), d(0x4006b8b143a3f6da), d(0x4008421201d18ed5), d(0x3ff8221d086914eb),
    d(0x3fd670657e3a07ba), d(0x3fa0f4951fd1e72d), d(0x3f4b3874b8798286),
];
/// `c[32][2]` of the accurate path (e_atan2f.c:220-254), high and low parts.
#[rustfmt::skip]
const ATAN2F_C: [[f64; 2]; 32] = [
    [d(0x3ff0000000000000), d(0xba88c1dac5492248)],
    [d(0xbfd5555555555555), d(0xbc755553bf3a2abe)],
    [d(0x3fc999999999999a), d(0xbc699deed1ec9071)],
    [d(0xbfc2492492492492), d(0xbc5fd99c8d18269a)],
    [d(0x3fbc71c71c71c717), d(0xbc2651eee4c4d9d0)],
    [d(0xbfb745d1745d1649), d(0xbc5632683d6c44a6)],
    [d(0x3fb3b13b13b11c63), d(0x3c5bf69c1f8af41d)],
    [d(0xbfb11111110e6338), d(0x3c23c3e431e8bb68)],
    [d(0x3fae1e1e1dc45c4a), d(0xbc4be2db05c77bbf)],
    [d(0xbfaaf286b8164b4f), d(0x3c2a4673491f0942)],
    [d(0x3fa86185e9ad4846), d(0x3c4e12e32d79fcee)],
    [d(0xbfa642c6d5161fae), d(0x3c43ce76c1ca03f0)],
    [d(0x3fa47ad6f277e5bf), d(0xbc3abd8d85bdb714)],
    [d(0xbfa2f64a2ee8896d), d(0x3c2ef87d4b615323)],
    [d(0x3fa1a6a2b31741b5), d(0x3c1a5d9d973547ee)],
    [d(0xbfa07fbdad65e0a6), d(0xbc265ac07f5d35f4)],
    [d(0x3f9ee9932a9a5f8b), d(0x3c2f8b9623f6f55a)],
    [d(0xbf9ce8b5b9584dc6), d(0x3c2fe5af96e8ea2d)],
    [d(0x3f9ac9cb288087b7), d(0xbc3450cdfceaf5ca)],
    [d(0xbf984b025351f3e6), d(0x3c2579561b0d73da)],
    [d(0x3f952f5b8ecdd52b), d(0x3c3036bd2c6fba47)],
    [d(0xbf9163a8c44909dc), d(0x3c318f735ffb9f16)],
    [d(0x3f8a400dce3eea6f), d(0xbc2c90569c0c1b5c)],
    [d(0xbf81caa78ae6db3a), d(0xbc24c60f8161ea09)],
    [d(0x3f752672453c0731), d(0x3c1834efb598c338)],
    [d(0xbf65850c5be137cf), d(0xbc0445fc150ca7f5)],
    [d(0x3f523eb98d22e1ca), d(0xbbf388fbaf1d7830)],
    [d(0xbf38f4e974a40741), d(0x3bd271198a97da34)],
    [d(0x3f1a5cf2e9cf76e5), d(0xbbb887eb4a63b665)],
    [d(0xbef420c270719e32), d(0x3b8efd595b27888b)],
    [d(0x3ec3ba2d69b51677), d(0xbb64fb06829cdfc7)],
    [d(0xbe829b7e6f676385), d(0xbb2a783b6de718fb)],
];
const ATAN2F_PI: f64 = d(0x400921fb54442d18);
const ATAN2F_PI2: f64 = d(0x3ff921fb54442d18);
const ATAN2F_PI2L: f64 = d(0x3c91a62633145c07);
const ATAN2F_OFF: [f64; 8] = [0.0, ATAN2F_PI2, ATAN2F_PI, ATAN2F_PI2, -0.0, -ATAN2F_PI2, -ATAN2F_PI, -ATAN2F_PI2];
#[rustfmt::skip]
const ATAN2F_OFFL: [f64; 8] = [
    0.0, ATAN2F_PI2L, 2.0 * ATAN2F_PI2L, ATAN2F_PI2L, -0.0, -ATAN2F_PI2L, -2.0 * ATAN2F_PI2L, -ATAN2F_PI2L,
];
const ATAN2F_SGN: [f64; 2] = [1.0, -1.0];

/// `muldd` (e_atan2f.c:35-46): `(xh + xl) * (ch + cl)` as a double-double.
/// libm.so.6 fuses the product `ch * xl` into its sum with `cl * xh`.
fn muldd(xh: f64, xl: f64, ch: f64, cl: f64) -> (f64, f64) {
    let ahhh = ch * xh;
    let ahhl = fma(ch, xh, -ahhh) + fma(ch, xl, cl * xh);
    let h = ahhh + ahhl;
    (h, (ahhh - h) + ahhl)
}

/// `muldd (zh, zl, zh, zl, ..)`: libm.so.6 sums the two equal cross
/// products as `2 * (zh * zl)`, exact, so the source's rounding holds.
fn muldd_square(zh: f64, zl: f64) -> (f64, f64) {
    let ahhh = zh * zh;
    let ahhl = fma(zh, zh, -ahhh) + 2.0 * (zh * zl);
    let h = ahhh + ahhl;
    (h, (ahhh - h) + ahhl)
}

/// `polydd` (e_atan2f.c:48-64) of [`ATAN2F_C`].
fn polydd(xh: f64, xl: f64) -> (f64, f64) {
    let c = &ATAN2F_C;
    let (mut ch, mut cl) = (c[31][0], c[31][1]);
    for i in (0..31).rev() {
        let (h, l) = muldd(xh, xl, ch, cl);
        let th = h + c[i][0];
        let tl = (c[i][0] - th) + h;
        ch = th;
        cl = l + (tl + c[i][1]);
    }
    (ch, cl)
}

/// `cr_atan2f_tiny` (e_atan2f.c:67-95), for `|y / x| < 2^-25`.
fn atan2f_tiny(y: f32, x: f32) -> f32 {
    let dy = f64::from(y);
    let dx = f64::from(x);
    let z = dy / dx;
    let mut t = z.to_bits();
    if t & 0xfff_ffff == 0 {
        /* the boundary case; libm.so.6 fuses `e / dx + cz * zz` */
        let e = fma(-z, dx, dy);
        let cz = d(0xbfd5555555555555) * z;
        let zz = z * z;
        let e = fma(cz, zz, e / dx);
        if z * e > 0.0 {
            t += 1;
        } else {
            t -= 1;
        }
    }
    let rf = f64::from_bits(t) as f32;
    if rf == 0.0 {
        return uflowf(t >> 63 != 0);
    }
    rf
}

/// CORE-MATH's correctly rounded arc-tangent of `y / x`
/// (src/binary32/atan2/atan2f.c, revision 9b28a4a), in the copy glibc 2.44
/// carries with its MIT text (sysdeps/ieee754/flt-32/e_atan2f.c:97-282). Each `a + b * c`
/// of the fast path is fused as libm.so.6's code has it; the accurate
/// path's fusions are those of [`muldd`], [`muldd_square`] and
/// [`atan2f_tiny`].
#[inline(never)]
pub(crate) fn atan2f(y: f32, x: f32) -> f32 {
    let ux = x.to_bits();
    let uy = y.to_bits();
    let ax = ux & 0x7fff_ffff;
    let ay = uy & 0x7fff_ffff;
    let sy = ATAN2F_SGN[(uy >> 31) as usize];
    if ay >= 0xff << 23 || ax >= 0xff << 23 {
        if ay > 0xff << 23 || ax > 0xff << 23 {
            return add32(x, y); /* NaN */
        }
        let yinf = ay == 0xff << 23;
        let xinf = ax == 0xff << 23;
        if yinf && xinf {
            /* +/-3pi/4, +/-pi/4 */
            let r = if ux >> 31 != 0 { d(0x4002d97c7f3321d2) } else { d(0x3fe921fb54442d18) };
            return (r * sy) as f32;
        }
        if xinf {
            let r = if ux >> 31 != 0 { ATAN2F_PI } else { 0.0 };
            return (r * sy) as f32;
        }
        if yinf {
            return (ATAN2F_PI2 * sy) as f32;
        }
    }
    if ay == 0 {
        if ax == 0 {
            let i = ((uy >> 31) * 4 + (ux >> 31) * 2) as usize;
            let r = if ux >> 31 != 0 { ATAN2F_OFF[i] + ATAN2F_OFFL[i] } else { ATAN2F_OFF[i] };
            return r as f32;
        }
        if ux >> 31 == 0 {
            return (0.0 * sy) as f32;
        }
    }
    let gt = ay > ax;
    let i = ((uy >> 31) * 4 + (ux >> 31) * 2 + u32::from(gt)) as usize;
    let zx = f64::from(x);
    let zy = f64::from(y);
    /* x / y if |y| > |x|, and y / x otherwise (the source's m[] of 0 and
     * 1 makes both sums exact) */
    let z = if gt { zx / zy } else { zy / zx };
    let dd = ax as i32 - ay as i32;
    let r = if dd < 27 << 23 && dd > -(27 << 23) {
        let z2 = z * z;
        let z4 = z2 * z2;
        let z8 = z4 * z4;
        atan_poly(&ATAN2F_CN, z2, z4, z8) / atan_poly(&ATAN2F_CD, z2, z4, z8)
    } else {
        1.0
    };
    let sg = ATAN2F_SGN[usize::from(gt)];
    let mut r = fma(z * sg, r, ATAN2F_OFF[i]);
    if r.to_bits().wrapping_add(8) & 0xfff_ffff <= 16 {
        if ay < ax && (ax - ay) >> 23 >= 25 {
            return atan2f_tiny(y, x);
        }
        let (zh, zl) = if gt {
            let zh = zx / zy;
            (zh, fma(zh, -zy, zx) / zy)
        } else {
            let zh = zy / zx;
            (zh, fma(zh, -zx, zy) / zx)
        };
        let (z2h, z2l) = muldd_square(zh, zl);
        let (ph, pl) = polydd(z2h, z2l);
        let (ph, pl) = muldd(zh * sg, zl * sg, ph, pl);
        let sh = ph + ATAN2F_OFF[i];
        let sl = ((ATAN2F_OFF[i] - sh) + ph) + pl + ATAN2F_OFFL[i];
        let th = f64::from(sh as f32);
        let dh = sh - th;
        let mut tm = dh + sl;
        if th + th * d(0x3c30000000000000) == th - th * d(0x3c30000000000000) {
            /* 0x1p-60 */
            let tth = (th.to_bits() & 0x7ff << 52).wrapping_sub(24 << 52);
            if tm.abs() > f64::from_bits(tth) {
                tm *= 1.25;
            } else {
                tm *= 0.75;
            }
        }
        r = th + tm;
    }
    let rf = r as f32;
    if rf == 0.0 {
        return uflowf(rf.to_bits() >> 1 != 0);
    }
    rf
}
