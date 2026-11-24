// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2017-2026 Arm Limited
// SPDX-FileCopyrightText: 2023-2024 Alexei Sibidanov
//
// Ports of glibc 2.44's sinf, cosf, exp2f, log2f, powf, expf and logf
// (sysdeps/ieee754/flt-32, from Arm's optimized-routines, MIT OR Apache-2.0
// WITH LLVM-exception, used under MIT; LICENSES/MIT.txt) and asinf (from
// CORE-MATH, MIT). NOTICE, entry 15.
//
//! glibc's binary32 `sinf`, `cosf`, `exp2f`, `log2f` and `powf`, which Mesa's
//! constant folds of `fsin`, `fcos`, `fexp2`, `flog2` and `fpow` call
//! (fold_helpers.rs), and `expf`, `logf` and `asinf`, which GLSL IR's folds
//! of `exp`, `log` and `asin` call (read by the varyings scan,
//! varying_use.rs). All but `asinf` are not correctly rounded, so the folds
//! must run glibc's own algorithm to give its bits.
//!
//! On x86-64 glibc picks the variants built with `-mfma -mavx2` when the CPU
//! has FMA and AVX2 (sysdeps/x86_64/fpu/multiarch/*-fma.c), the reference
//! host's case: GCC contracts each `a * b + c` of these files into one fused
//! multiply-add, which rounds once. Each `fma` below is one of those
//! (checked against the disassembly of libm.so.6's `__sinf_fma`,
//! `__exp2f_fma`, `__log2f_fma`, `__powf_fma`, `__expf_fma` and
//! `__logf_fma`); every other operation is a plain double one. The tables
//! are glibc's, as bit patterns.

use super::fold_helpers::{add32, div32, fma64, mul32, sqrt64, sub32};

fn fma(a: f64, b: f64, c: f64) -> f64 {
    fma64(a, b, c)
}

const fn d(bits: u64) -> f64 {
    f64::from_bits(bits)
}

/* ---- math_errf.c (WANT_ERRNO; the errno itself is not modelled) ---- */

/// `__math_invalidf`: (x - x) / (x - x).
fn invalidf(x: f32) -> f32 {
    let y = sub32(x, x);
    div32(y, y)
}

/// `xflowf`: (sign ? -y : y) * y.
fn xflowf(sign: bool, y: f32) -> f32 {
    mul32(if sign { -y } else { y }, y)
}

fn oflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x7000_0000)) /* 0x1p97f */
}

fn uflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x1000_0000)) /* 0x1p-95f */
}

fn may_uflowf(sign: bool) -> f32 {
    xflowf(sign, f32::from_bits(0x1a20_0000)) /* 0x1.4p-75f */
}

fn divzerof(sign: bool) -> f32 {
    div32(if sign { -1.0 } else { 1.0 }, 0.0)
}

/* ---- e_exp2f.c, e_exp2f_data.c ---- */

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
/// 0x1.c6af84b912394p-5, 0x1.ebfce50fac4f3p-3, 0x1.62e42ff0c52d6p-1
const EXP2F_POLY: [f64; 3] = [d(0x3fac6af84b912394), d(0x3fcebfce50fac4f3), d(0x3fe62e42ff0c52d6)];
/// 0x1.8p+52 / 32
const EXP2F_SHIFT_SCALED: f64 = d(0x42e8000000000000);

/// `exp2_inline` of e_powf.c and the core of e_exp2f.c: 2^xd * 2^sign_bias
/// (the sign bias flips the result's sign).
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

fn top12(x: f32) -> u32 {
    x.to_bits() >> 20
}

/// glibc 2.44 `exp2f` (sysdeps/ieee754/flt-32/e_exp2f.c:44-87).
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

/* ---- e_log2f.c, e_log2f_data.c, e_powf_log2_data.c ---- */

/// (invc, logc); the same in e_log2f_data.c and e_powf_log2_data.c
/// (POWF_SCALE is 1 without TOINT_INTRINSICS).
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
const LOG2F_POLY: [f64; 4] =
    [d(0xbfd712b6f70a7e4d), d(0x3fdecabf496832e0), d(0xbfe715479ffae3de), d(0x3ff715475f35c8b8)];
const POWF_LOG2_POLY: [f64; 5] =
    [d(0x3fd27616c9496e0b), d(0xbfd71969a075c67a), d(0x3fdec70a6ca7badd), d(0xbfe7154748bef6c8), d(0x3ff71547652ab82b)];
const OFF: u32 = 0x3f33_0000;

/// glibc 2.44 `log2f` (sysdeps/ieee754/flt-32/e_log2f.c:37-89).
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

/* ---- e_expf.c (with e_exp2f_data.c's tables) ---- */

/// `invln2_scaled`: 0x1.71547652b82fep+0 * 32
const EXPF_INVLN2_SCALED: f64 = d(0x40471547652b82fe);
/// `poly_scaled`: e_exp2f_data.c's poly divided by 32^3, 32^2 and 32
const EXPF_POLY_SCALED: [f64; 3] = [d(0x3ebc6af84b912394), d(0x3f2ebfce50fac4f3), d(0x3f962e42ff0c52d6)];
/// `shift`: 0x1.8p+52
const EXPF_SHIFT: f64 = d(0x4338000000000000);

/// glibc 2.44 `expf` (sysdeps/ieee754/flt-32/e_expf.c:52-105). `__expf_fma`
/// fuses both products of `z = InvLn2N * xd` into their two users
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

/* ---- e_logf.c, e_logf_data.c ---- */

/// (invc, logc); invc is log2f's, logc the natural logarithm of c.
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
/// 0x1.62e42fefa39efp-1
const LOGF_LN2: f64 = d(0x3fe62e42fefa39ef);
const LOGF_POLY: [f64; 3] = [d(0xbfd00ea348b88334), d(0x3fd5575b0be00b6a), d(0xbfdffffef20a4123)];

/// glibc 2.44 `logf` (sysdeps/ieee754/flt-32/e_logf.c:39-87). `__logf_fma`
/// fuses `z * invc - 1`, `k * Ln2 + logc` and the three products of the
/// polynomial; `y0 + r` stays a plain add.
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

/* ---- e_powf.c ---- */

/// `log2_inline` (e_powf.c:43-74).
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

/// `checkint` (e_powf.c:118-132): 0 not an integer, 1 odd, 2 even.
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

fn zeroinfnan(ix: u32) -> bool {
    ix.wrapping_mul(2).wrapping_sub(1) >= 2 * 0x7f80_0000 - 1
}

fn is_signaling32(x: f32) -> bool {
    x.is_nan() && x.to_bits() & 0x0040_0000 == 0
}

/// glibc 2.44 `powf` (sysdeps/ieee754/flt-32/e_powf.c:140-232).
#[inline(never)]
pub(crate) fn powf(x: f32, y: f32) -> f32 {
    const SIGN_BIAS: u64 = 1 << (5 + 11);
    let mut sign_bias = 0u64;
    let mut ix = x.to_bits();
    let iy = y.to_bits();
    if ix.wrapping_sub(0x0080_0000) >= 0x7f80_0000 - 0x0080_0000 || zeroinfnan(iy) {
        if zeroinfnan(iy) {
            if iy.wrapping_mul(2) == 0 {
                return if is_signaling32(x) { add32(x, y) } else { 1.0 };
            }
            if ix == 0x3f80_0000 {
                return if is_signaling32(y) { add32(x, y) } else { 1.0 };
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
                return oflowf(sign_bias != 0);
            }
            /* rounding to nearest: 1.0f + 0x1p-25f is 1.0f, no overflow */
            return if sign_bias != 0 { f32::from_bits(0xff7f_ffff) } else { f32::from_bits(0x7f7f_ffff) };
        }
    }
    exp2_core(ylogx, sign_bias) as f32
}

/* ---- s_sinf.c, s_cosf.c, s_sincosf.h, sincosf_poly.h, s_sincosf_data.c ---- */

struct SinCos {
    sign: [f64; 4],
    hpi_inv: f64,
    hpi: f64,
    c: [f64; 5],
    s: [f64; 3],
}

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

#[rustfmt::skip]
const INV_PIO4: [u32; 24] = [
    0xa2, 0xa2f9, 0xa2f983, 0xa2f9836e, 0xf9836e4e, 0x836e4e44, 0x6e4e4415, 0x4e441529, 0x441529fc, 0x1529fc27,
    0x29fc2757, 0xfc2757d1, 0x2757d1f5, 0x57d1f534, 0xd1f534dd, 0xf534ddc0, 0x34ddc0db, 0xddc0db62, 0xc0db6295,
    0xdb629599, 0x6295993c, 0x95993c43, 0x993c4390, 0x3c439041,
];

/// 2pi * 2^-64
const PI63: f64 = d(0x3c1921fb54442d18);
/// pi / 4 as a float
const PIO4: u32 = 0x3f49_0fdb;

fn abstop12(x: f32) -> u32 {
    (x.to_bits() >> 20) & 0x7ff
}

/// `reduce_fast` without TOINT_INTRINSICS (s_sincosf.h:46-63).
fn reduce_fast(x: f64, p: &SinCos) -> (f64, i32) {
    let r = x * p.hpi_inv;
    /* (int32_t) r: cvttsd2si, r is in range for |x| < 120 */
    let n = ((r as i32).wrapping_add(0x80_0000)) >> 24;
    (fma(-f64::from(n), p.hpi, x), n)
}

/// `reduce_large` (s_sincosf.h:72-92).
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

/// `sinf_poly` (sincosf_poly.h:69-96).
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

/// The shared body of sinf and cosf: `quad` is 0 for sin, 1 for cos.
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

/// glibc 2.44 `sinf` (sysdeps/ieee754/flt-32/s_sinf.c:40-92).
pub(crate) fn sinf(y: f32) -> f32 {
    sincosf(y, 0)
}

/// glibc 2.44 `cosf` (sysdeps/ieee754/flt-32/s_cosf.c:40-87).
pub(crate) fn cosf(y: f32) -> f32 {
    sincosf(y, 1)
}

/* ---- e_asinf.c, s_asincosf_data.c (CORE-MATH, MIT) ---- */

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

/// `poly12` (e_asinf.c:44-59).
fn poly12(z: f64, c: &[f64; 12]) -> f64 {
    let z2 = z * z;
    let z4 = z2 * z2;
    let mut c0 = c[0] + z * c[1];
    let c2 = c[2] + z * c[3];
    let mut c4 = c[4] + z * c[5];
    let c6 = c[6] + z * c[7];
    let mut c8 = c[8] + z * c[9];
    let c10 = c[10] + z * c[11];
    c0 += c2 * z2;
    c4 += c6 * z2;
    c8 += z2 * c10;
    c0 + z4 * (c4 + z4 * c8)
}

/// glibc 2.44 `asinf` (sysdeps/ieee754/flt-32/e_asinf.c:61-119), CORE-MATH's
/// correctly rounded arc-sine: any exact evaluation gives its bits, so the
/// products and sums here are the source's, unfused.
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
