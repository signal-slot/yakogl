// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
//! The folds (fold.rs) against Mesa's: every case of
//! tools/mali/testdata/nir_fold_vectors.txt, which tools/mali/nir_fold_vectors.sh
//! makes with Mesa 26.2.1's own `nir_eval_const_opcode`, must give the same
//! destination bits and poison mask; an opcode and bit size in `REFUSED`
//! must give None.

use super::fold::{eval, REFUSED};
use super::opcodes::{NirOp, REACHABLE};

const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata/nir_fold_vectors.txt");

fn hex_list(s: &str, out: &mut [u64; 16]) -> usize {
    let mut n = 0;
    for v in s.split(',') {
        out[n] = u64::from_str_radix(v, 16).unwrap_or_else(|_| panic!("not hex: {s}"));
        n += 1;
    }
    n
}

fn refused(op: NirOp, bit_size: u32) -> bool {
    REFUSED.iter().any(|&(o, b, _)| o == op && b == bit_size)
}

#[test]
fn every_vector_is_mesa_s_bits() {
    let text = std::fs::read_to_string(VECTORS).expect("tools/mali/testdata/nir_fold_vectors.txt");
    let (mut cases, mut skipped, mut wrong) = (0usize, 0usize, Vec::new());
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let w: Vec<&str> = line.split(' ').collect();
        let arrow = w.iter().position(|&x| x == "->").expect(line);
        assert_eq!(w.len(), arrow + 3, "{line}");
        let op = NirOp::from_name(w[0]).unwrap_or_else(|| panic!("no opcode {}", w[0]));
        let bit_size: u32 = w[1].parse().unwrap();
        let comps: usize = w[2].parse().unwrap();
        let mut src = [[0u64; 16]; 16];
        for (j, s) in w[3..arrow].iter().enumerate() {
            hex_list(s, &mut src[j]);
        }
        let mut want = [0u64; 16];
        let n = hex_list(w[arrow + 1], &mut want);
        let want_poison = u16::from_str_radix(w[arrow + 2], 16).unwrap();
        let mut dst = [0u64; 16];
        let got = eval(op, comps, bit_size, &src[..arrow - 3], &mut dst);
        if refused(op, bit_size) {
            assert_eq!(got, None, "{line}: in REFUSED but folded");
            skipped += 1;
            continue;
        }
        cases += 1;
        if got != Some(want_poison) || dst[..n] != want[..n] {
            wrong.push(format!("{line}  ours: {:x?} poison {:x?}", &dst[..n], got));
        }
    }
    for w in wrong.iter().take(40) {
        eprintln!("{w}");
    }
    eprintln!("nir_fold_vectors: {cases} cases folded, {skipped} refused, {} differ", wrong.len());
    assert!(cases > 60_000, "only {cases} cases");
    assert!(wrong.is_empty(), "{} of {cases} cases differ from Mesa's", wrong.len());
}

/// What is refused is named, and no reachable opcode is refused at 16 or
/// 32 bits (the bit sizes a GLES shader on the Mali-G610 has).
#[test]
fn refusals_are_outside_the_reachable_set() {
    for &(op, bits, why) in REFUSED.iter() {
        assert!(!why.is_empty());
        if REACHABLE.contains(&op) {
            assert_eq!(bits, 64, "{} at {bits} bits: {why}", op.name());
        }
    }
    let mut dst = [0u64; 16];
    let one = [[0x3f80_0000u64; 16]; 2];
    assert_eq!(eval(NirOp::Fadd, 1, 32, &one, &mut dst), Some(0));
    assert_eq!(dst[0], 0x4000_0000);
    assert_eq!(eval(NirOp::Fsin, 1, 64, &one, &mut dst), None);
    assert_eq!(eval(NirOp::Fadd, 1, 8, &one, &mut dst), None);
}

/// fold_libm's `expf` and `logf`, which no NIR opcode folds (GLSL IR's
/// `exp` and `log`): arguments of every path, with the bits glibc 2.44's
/// `__expf_fma` and `__logf_fma` give on the reference host.
#[test]
fn expf_and_logf_are_glibc_s_bits() {
    use super::fold_libm::{expf, logf};
    #[rustfmt::skip]
    let exp: [(u32, u32); 11] = [
        (0x3f80_0000, 0x402d_f854), // 1
        (0xbf80_0000, 0x3ebc_5ab2), // -1
        (0x3e99_999a, 0x3fac_c82d), // 0.3
        (0x4120_0000, 0x46ac_14ee), // 10
        (0x42b1_0000, 0x7f4c_dcc4), // 88.5: past 88, still finite
        (0xc2c8_0000, 0x0000_001b), // -100: a subnormal result
        (0xc2cf_0000, 0x0000_0001), // -103.5: the may-underflow range
        (0x42b2_0000, 0x7f80_0000), // 89: overflow
        (0xc2d0_0000, 0x0000_0000), // -104: underflow
        (0xff80_0000, 0x0000_0000), // -inf
        (0x7fc0_0000, 0x7fc0_0000), // NaN
    ];
    #[rustfmt::skip]
    let log: [(u32, u32); 10] = [
        (0x3f80_0000, 0x0000_0000), // 1
        (0x4040_0000, 0x3f8c_9f54), // 3
        (0x3e99_999a, 0xbf9a_1bc8), // 0.3
        (0x4b00_0001, 0x417f_1403), // 2^23 + 1
        (0x0000_0001, 0xc2ce_8ed0), // the least subnormal
        (0x0040_0000, 0xc2b0_0f34), // a subnormal
        (0x0000_0000, 0xff80_0000), // 0: -inf
        (0x7f80_0000, 0x7f80_0000), // inf
        (0xbf80_0000, 0xffc0_0000), // -1: the default NaN
        (0x3f7f_ffff, 0xb380_0000), // just below 1
    ];
    for (x, want) in exp {
        assert_eq!(expf(f32::from_bits(x)).to_bits(), want, "expf({x:#010x})");
    }
    for (x, want) in log {
        assert_eq!(logf(f32::from_bits(x)).to_bits(), want, "logf({x:#010x})");
    }
}

/// fold_libm's `asinf` (GLSL IR's `asin`), CORE-MATH's correctly rounded
/// arc-sine: arguments of every path (the tiny one, the fast polynomial,
/// both slow ones, the two exceptions, out of range, NaN), with the bits of
/// glibc 2.44 on the reference host.
#[test]
fn asinf_is_glibc_s_bits() {
    use super::fold_libm::asinf;
    #[rustfmt::skip]
    let asin: [(u32, u32); 10] = [
        (0x3f40_0000, 0x3f59_1a99), // 0.75
        (0xbf40_0000, 0xbf59_1a99), // -0.75
        (0x3f80_0000, 0x3fc9_0fdb), // 1
        (0x3e80_0000, 0x3e81_5f4e), // 0.25
        (0x3200_0000, 0x3200_0000), // 2^-27: x + x * 2^-25
        (0x3f7f_ffff, 0x3fc9_048a), // just below 1
        (0x3f2a_b445, 0x3f3a_dc51), // the first exception of e_asinf.c
        (0xbf08_3a1a, 0xbf0f_a5b2), // the second, negative
        (0x3f80_0001, 0xffc0_0000), // past 1: the default NaN
        (0x7fc0_0000, 0x7fc0_0000), // NaN
    ];
    for (x, want) in asin {
        assert_eq!(asinf(f32::from_bits(x)).to_bits(), want, "asinf({x:#010x})");
    }
}

/// fold_libm's `acosf` and `atanf` (GLSL IR's `acos` and `atan`),
/// CORE-MATH's correctly rounded ones: arguments of every path (acosf: the
/// tiny one, the fast polynomial, its accurate fallback below and above
/// 0.5, the two exceptions, past 0x1.c2a1dcp-1, +-1, out of range, NaN;
/// atanf: the two tiny ones, below and above 1, past 0x1.e00a3p+25,
/// infinity, zeros, NaN), with the bits of glibc 2.44 on the reference host.
#[test]
fn acosf_and_atanf_are_glibc_s_bits() {
    use super::fold_libm::{acosf, atanf};
    #[rustfmt::skip]
    let acos: [(u32, u32); 15] = [
        (0x3e99_999a, 0x3fa2_0faf), // 0.3
        (0xbe99_999a, 0x3ff0_1006), // -0.3
        (0x3f40_0000, 0x3f39_051d), // 0.75
        (0xbf40_0000, 0x401a_ce93), // -0.75
        (0x3e80_0040, 0x3fa8_b7f6), // the fast path's bounds differ, below 0.5
        (0x3f00_00ec, 0x3f86_0a0a), // the fast path's bounds differ, above 0.5
        (0x3f73_3333, 0x3ea2_9749), // 0.95
        (0xbf73_3333, 0x4034_bcf1), // -0.95
        (0x3f80_0000, 0x0000_0000), // 1
        (0xbf80_0000, 0x4049_0fdb), // -1
        (0x1c00_0000, 0x3fc9_0fdb), // 2^-71: pi/2
        (0x3288_85a3, 0x3fc9_0fdb), // the first exception of e_acosf.c
        (0x3982_6222, 0x3fc9_07b5), // the second
        (0x3fc0_0000, 0xffc0_0000), // 1.5: the default NaN
        (0x7fc0_0000, 0x7fc0_0000), // NaN
    ];
    #[rustfmt::skip]
    let atan: [(u32, u32); 13] = [
        (0x3080_0000, 0x3080_0000), // 2^-30: x - x * |x|
        (0x3580_0000, 0x3580_0000), // 2^-20: x - x^3 / 3
        (0x3f00_0000, 0x3eed_6338), // 0.5
        (0xbf00_0000, 0xbeed_6338), // -0.5
        (0x3f80_0000, 0x3f49_0fdb), // 1
        (0x4040_0000, 0x3f9f_e0bb), // 3
        (0xc040_0000, 0xbf9f_e0bb), // -3
        (0x4c70_0518, 0x3fc9_0fdb), // past 0x1.e00a3p+25: pi/2
        (0xcc70_0517, 0xbfc9_0fda), // the last argument below it, negative
        (0x7f80_0000, 0x3fc9_0fdb), // inf
        (0x0000_0000, 0x0000_0000), // 0
        (0x8000_0000, 0x8000_0000), // -0
        (0x7fc0_0000, 0x7fc0_0000), // NaN
    ];
    for (x, want) in acos {
        assert_eq!(acosf(f32::from_bits(x)).to_bits(), want, "acosf({x:#010x})");
    }
    for (x, want) in atan {
        assert_eq!(atanf(f32::from_bits(x)).to_bits(), want, "atanf({x:#010x})");
    }
}

/// fold_libm's `atan2f` (GLSL IR's `atan(y, x)`), CORE-MATH's correctly
/// rounded one: `(y, x)` of every path (each quadrant, |y| above and below
/// |x|, the signed zeros, the infinities, the tiny quotient with and
/// without its boundary case, the accurate path, an underflow, NaN), with
/// the bits of glibc 2.44 on the reference host.
#[test]
fn atan2f_is_glibc_s_bits() {
    use super::fold_libm::atan2f;
    #[rustfmt::skip]
    let atan2: [(u32, u32, u32); 18] = [
        (0x3f80_0000, 0xc000_0000, 0x402b_6374), // (1, -2)
        (0xbf80_0000, 0xbf80_0000, 0xc016_cbe4), // (-1, -1): -3pi/4
        (0x4040_0000, 0x3f00_0000, 0x3fb3_ec43), // (3, 0.5)
        (0x3e80_0000, 0x4000_0000, 0x3dfe_add5), // (0.25, 2)
        (0x0000_0000, 0xbf80_0000, 0x4049_0fdb), // (0, -1): pi
        (0x8000_0000, 0xbf80_0000, 0xc049_0fdb), // (-0, -1): -pi
        (0x0000_0000, 0x0000_0000, 0x0000_0000), // (0, 0)
        (0x8000_0000, 0x8000_0000, 0xc049_0fdb), // (-0, -0): -pi
        (0x0000_0000, 0x3f80_0000, 0x0000_0000), // (0, 1)
        (0x3f80_0000, 0x7f80_0000, 0x0000_0000), // (1, inf)
        (0x3f80_0000, 0xff80_0000, 0x4049_0fdb), // (1, -inf)
        (0x7f80_0000, 0xff80_0000, 0x4016_cbe4), // (inf, -inf): 3pi/4
        (0xff80_0000, 0x3f80_0000, 0xbfc9_0fdb), // (-inf, 1)
        (0x3080_0000, 0x3f80_0000, 0x3080_0000), // (2^-30, 1): the tiny boundary case
        (0x3080_0001, 0x3f80_0000, 0x3080_0001), // the tiny quotient, no boundary
        (0x39e8_9769, 0x3f80_0000, 0x39e8_9768), // the accurate path
        (0x0000_0001, 0x7f7f_ffff, 0x0000_0000), // an underflow to 0
        (0x7fc0_0000, 0x3f80_0000, 0x7fc0_0000), // NaN
    ];
    for (y, x, want) in atan2 {
        assert_eq!(atan2f(f32::from_bits(y), f32::from_bits(x)).to_bits(), want, "atan2f({y:#010x}, {x:#010x})");
    }
}
