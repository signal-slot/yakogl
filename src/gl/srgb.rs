// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The sRGB transfer function on the CPU, for the 8-bit sRGB storage class
//! (`GLES_TEXFMT_SRGB8_A8`, `GLES_SURF_SRGB8_A8`): what the GL core computes
//! itself where the GPU does not -- glGenerateMipmap's box filter, which
//! averages in linear space -- and the oracle the host tests hold the GPU
//! paths' expectations to (docs/es3/srgb.md, appendix).
//!
//! The formulas are ES 3.0.6's: decode (3.8.16, eq. 3.26)
//!
//! ```text
//!   c = i / 255;  linear = c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055)^2.4
//! ```
//!
//! and encode (4.1.8, eq. 4.1-4.2), the linear value clamped to [0, 1] first
//! (NaN to 0) and the result rounded to the nearest byte:
//!
//! ```text
//!   s = l < 0.0031308 ? 12.92 * l : 1.055 * l^0.41666 - 0.055;  i = round(255 * s)
//! ```
//!
//! The encode exponent is the specification's printed 0.41666 (Mesa's
//! `util_format_linear_to_srgb_float` uses it too), not 1 / 2.4, so it is not
//! the exact inverse of the decode's 2.4; encode(decode(i)) is still i.
//!
//! Only red, green and blue are converted; alpha is linear. `core` has no
//! `powf`, so both tables are made at compile time in f64: the 256 decoded
//! values with a Newton fifth root (x^2.4 = x^2 * (x^2)^(1/5)), and the 255
//! linear values where the encoded value crosses k + 1/2 with a series `ln`
//! and `exp` (l = t^(1 / 0.41666)). Those make the encode a nearest-byte
//! search with no `powf` and no rounding of its own.

/// x^(1/5) for x in [0, 1], in f64: Newton's iteration from 1, which comes
/// down monotonically onto the root of the convex x^5 - y and stops when a
/// step no longer lowers it (the last bit).
const fn fifth_root(y: f64) -> f64 {
    if y <= 0.0 {
        return 0.0;
    }
    let mut x = 1.0f64;
    let mut i = 0;
    while i < 200 {
        let x4 = x * x * x * x;
        let next = x - (x4 * x - y) / (5.0 * x4);
        if next >= x {
            break;
        }
        x = next;
        i += 1;
    }
    x
}

/// The decode curve at any sRGB value `c` in [0, 1].
const fn decode_f64(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        let t = (c + 0.055) / 1.055;
        let t2 = t * t;
        t2 * fifth_root(t2)
    }
}

/// The exponent of the encode, as ES 3.0.6 eq. 4.1 prints it.
const ENCODE_EXPONENT: f64 = 0.41666;

/// ln(x) for x in (0, 1]: x = m / 2^n with m in [0.75, 1.5), and
/// ln(m) = 2 atanh((m - 1) / (m + 1)) by its series (|z| <= 0.2, so 16 odd
/// terms are past f64's precision).
const fn ln(x: f64) -> f64 {
    let mut m = x;
    let mut n = 0;
    while m < 0.75 {
        m *= 2.0;
        n += 1;
    }
    let z = (m - 1.0) / (m + 1.0);
    let (mut term, mut sum) = (z, 0.0f64);
    let mut k = 0;
    while k < 16 {
        sum += term / (2 * k + 1) as f64;
        term *= z * z;
        k += 1;
    }
    2.0 * sum - n as f64 * core::f64::consts::LN_2
}

/// e^x for x <= 0: x = r - n ln 2 with r in (-ln 2, 0], e^r by its Taylor
/// series (24 terms), halved n times.
const fn exp(x: f64) -> f64 {
    let mut r = x;
    let mut n = 0;
    while r <= -core::f64::consts::LN_2 {
        r += core::f64::consts::LN_2;
        n += 1;
    }
    let (mut term, mut sum) = (1.0f64, 1.0f64);
    let mut k = 1;
    while k < 24 {
        term *= r / k as f64;
        sum += term;
        k += 1;
    }
    while n > 0 {
        sum *= 0.5;
        n -= 1;
    }
    sum
}

/// The linear value whose encoded value is `s`, for `s` in (0, 1): the encode
/// curve solved for l, on the linear segment where that l is below the knee.
const fn encode_inverse(s: f64) -> f64 {
    let low = s / 12.92;
    if low < 0.0031308 {
        low
    } else {
        exp(ln((s + 0.055) / 1.055) / ENCODE_EXPONENT)
    }
}

/// The 256 decoded values, f32.
static DECODE: [f32; 256] = {
    let mut t = [0.0f32; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = decode_f64(i as f64 / 255.0) as f32;
        i += 1;
    }
    t
};

/// Where the encoded byte steps from k to k + 1: the linear value whose
/// encoded value is (k + 1/2) / 255 -- the encode is monotone, so a linear
/// value encodes to the number of these it reaches (round half up).
static STEP: [f64; 255] = {
    let mut t = [0.0f64; 255];
    let mut k = 0;
    while k < 255 {
        t[k] = encode_inverse((k as f64 + 0.5) / 255.0);
        k += 1;
    }
    t
};

/// The linear value of an sRGB-encoded byte.
pub fn decode(i: u8) -> f32 {
    DECODE[i as usize]
}

/// The sRGB-encoded byte of a linear value: clamped to [0, 1] (NaN to 0),
/// then the nearest byte on the curve.
pub fn encode(linear: f32) -> u8 {
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(linear > 0.0) {
        return 0;
    }
    let l = linear as f64;
    /* the number of steps at or below l: a binary search over 255 */
    let (mut lo, mut hi) = (0usize, STEP.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        if STEP[mid] <= l {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ES 3.0 formulas in f64 with std's `powf`, the reference.
    fn decode_ref(i: u8) -> f64 {
        let c = i as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn encode_ref(l: f64) -> u8 {
        let l = if l.is_nan() { 0.0 } else { l.clamp(0.0, 1.0) };
        let s = if l < 0.0031308 { 12.92 * l } else { 1.055 * l.powf(0.41666) - 0.055 };
        (s * 255.0 + 0.5).floor() as u8
    }

    #[test]
    fn every_byte_decodes_as_the_es3_formula_says() {
        for i in 0..=255u8 {
            let want = decode_ref(i);
            let got = decode(i) as f64;
            assert!((got - want).abs() <= want * 1e-6 + 1e-9, "{i}: {got} vs {want}");
        }
        assert_eq!(decode(0), 0.0);
        assert_eq!(decode(255), 1.0);
        /* the knee: 10 / 255 is on the linear segment, 11 / 255 past it */
        assert!((decode(10) as f64 - 10.0 / 255.0 / 12.92).abs() < 1e-9);
        assert!((decode(188) - 0.5029).abs() < 1e-4, "188 is about half: {}", decode(188));
    }

    #[test]
    fn decoding_is_strictly_monotone_and_encoding_inverts_it() {
        for i in 1..=255u8 {
            assert!(decode(i) > decode(i - 1), "{i}");
        }
        for i in 0..=255u8 {
            assert_eq!(encode(decode(i)), i, "encode(decode({i}))");
        }
    }

    #[test]
    fn encoding_steps_where_the_es3_formula_crosses_each_half() {
        /* the f32 values on both sides of every threshold, which a sweep of
         * even spacing does not come near */
        for k in 0..255u8 {
            let s = (k as f64 + 0.5) / 255.0;
            let l = if s / 12.92 < 0.0031308 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(1.0 / 0.41666) };
            assert!((STEP[k as usize] - l).abs() <= l * 1e-13, "step {k}: {} vs {l}", STEP[k as usize]);
            let at = (l as f32).to_bits();
            for bits in at - 2..=at + 2 {
                let v = f32::from_bits(bits);
                assert_eq!(encode(v), encode_ref(v as f64), "encode({v})");
            }
        }
    }

    #[test]
    fn encoding_matches_the_es3_formula_over_a_dense_sweep() {
        /* 2^20 values across [0, 1], the ends and beyond, NaN */
        let n = 1u32 << 20;
        let mut last = 0u8;
        for k in 0..=n {
            let l = k as f32 / n as f32;
            let got = encode(l);
            assert_eq!(got, encode_ref(l as f64), "encode({l})");
            assert!(got >= last, "monotone at {l}");
            last = got;
        }
        assert_eq!(encode(-0.5), 0);
        assert_eq!(encode(2.0), 255);
        assert_eq!(encode(f32::INFINITY), 255);
        assert_eq!(encode(f32::NEG_INFINITY), 0);
        assert_eq!(encode(f32::NAN), 0);
        /* docs/es3/srgb.md B1: 0.2 linear is byte 124, 0.4 is 170 */
        assert_eq!((encode(0.2), encode(0.4)), (124, 170));
    }
}
