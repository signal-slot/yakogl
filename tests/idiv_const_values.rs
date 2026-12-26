// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! The forms of an integer division or remainder by a constant
//! (`shaderc::online::idiv_const`, issue #31114) give the reference value
//! for every operand tried, both signs: each form is run on plain integers
//! through an [`Emit`] that computes each operation it is asked for.
//!
//! Every form is tried in both styles (Mesa's words, which the shader NIR's
//! pass asks for, and the shortest, which the PowerVR's selection asks
//! for) and with the multiply-highs a target may lack. At 8 bits every
//! operand by every divisor; at 16 bits every operand by the divisors
//! below and a spread of others; at 32 bits a dense set of operands (the
//! ends of the range, every value near 0, near the divisor's multiples and
//! a pseudo-random spread) by the divisors below, every divisor in
//! -1100..=1100 and the powers of two of both signs.
//!
//! The reference is truncation toward zero for `/` and the dividend's sign
//! for `irem` (GLSL ES 3.00, 5.9, where it defines them; the IR's `Idiv`
//! and `Imod`), the divisor's sign for `imod` (NIR's). `INT_MIN / -1` is
//! `INT_MIN`, as the general sequences compute it. A divisor of 0 builds
//! nothing (`None`): each caller keeps its own answer for it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test idiv_const_values
//! ```

#![cfg(all(feature = "host-test", feature = "shaderc-online"))]

use yakogl::shaderc::online::idiv_const::{self, int_min, sign_extend, uint_max, Emit, Op};

/// A value: its bits (masked) and its size; a boolean is 0 or 1 of size 1.
#[derive(Clone, Copy, Debug)]
struct V(u64, u32);

/// The plain-integer [`Emit`]: computes, and counts the operations (a
/// subtraction two).
struct Calc {
    mesa: bool,
    umul_high: bool,
    imul_high: bool,
    uadd_sat: bool,
    ops: usize,
}

impl Calc {
    fn new(mesa: bool, umul_high: bool, imul_high: bool, uadd_sat: bool) -> Calc {
        Calc { mesa, umul_high, imul_high, uadd_sat, ops: 0 }
    }
}

fn s(v: V) -> i64 {
    sign_extend(v.0, v.1)
}

fn int(x: u64, bits: u32) -> V {
    V(x & uint_max(bits), bits)
}

fn boolean(b: bool) -> V {
    V(u64::from(b), 1)
}

impl Emit for Calc {
    type V = V;
    type E = ();

    fn bits(&self, x: V) -> u32 {
        x.1
    }

    fn imm(&mut self, bits: u32, v: u64) -> Result<V, ()> {
        assert_eq!(v & uint_max(bits), v, "an unmasked constant");
        Ok(V(v, bits))
    }

    fn op(&mut self, op: Op, a: &[V]) -> Result<V, ()> {
        /* a subtraction is a negation and an addition, as on the PowerVR,
         * the target the shortest forms are measured for */
        self.ops += if op == Op::Isub { 2 } else { 1 };
        let bits = a[0].1;
        let same = |k: usize| assert_eq!(a[k].1, bits, "{op:?} of mixed sizes: {a:?}");
        let shift = || {
            assert_eq!(a[1].1, 32, "a shift count is 32-bit");
            assert!(a[1].0 < u64::from(bits), "{op:?} by {} at {bits} bits", a[1].0);
            a[1].0 as u32
        };
        Ok(match op {
            Op::Ushr => V(a[0].0 >> shift(), bits),
            Op::Ishr => int((s(a[0]) >> shift()) as u64, bits),
            Op::Ishl => int(a[0].0 << shift(), bits),
            Op::Iand | Op::Ior | Op::Iadd | Op::Isub | Op::Imul | Op::Ieq | Op::Ilt | Op::Ige | Op::Ult | Op::Uge => {
                same(1);
                let (x, y) = (a[0].0, a[1].0);
                match op {
                    Op::Iand => V(x & y, bits),
                    Op::Ior => V(x | y, bits),
                    Op::Iadd => int(x.wrapping_add(y), bits),
                    Op::Isub => int(x.wrapping_sub(y), bits),
                    Op::Imul => int(x.wrapping_mul(y), bits),
                    Op::Ieq => boolean(x == y),
                    Op::Ilt => boolean(s(a[0]) < s(a[1])),
                    Op::Ige => boolean(s(a[0]) >= s(a[1])),
                    Op::Ult => boolean(x < y),
                    _ => boolean(x >= y),
                }
            }
            Op::Ineg => int(a[0].0.wrapping_neg(), bits),
            Op::Iabs => int(s(a[0]).unsigned_abs(), bits),
            Op::Inot => {
                assert_eq!(bits, 1, "inot here is of a boolean");
                V(a[0].0 ^ 1, 1)
            }
            Op::Bcsel => {
                assert_eq!(bits, 1, "a select's condition is a boolean");
                assert_eq!(a[1].1, a[2].1);
                if a[0].0 != 0 {
                    a[1]
                } else {
                    a[2]
                }
            }
            Op::B2i(b) => {
                assert_eq!(bits, 1);
                V(a[0].0, u32::from(b))
            }
            Op::UaddSat => {
                assert!(self.uadd_sat, "uadd_sat on a target without it");
                same(1);
                V((a[0].0 + a[1].0).min(uint_max(bits)), bits)
            }
            Op::UmulHigh => {
                assert!(self.umul_high, "umul_high on a target without it");
                same(1);
                V(((u128::from(a[0].0) * u128::from(a[1].0)) >> bits) as u64, bits)
            }
            Op::ImulHigh => {
                assert!(self.imul_high, "imul_high on a target without it");
                same(1);
                int(((i128::from(s(a[0])) * i128::from(s(a[1]))) >> bits) as u64, bits)
            }
        })
    }

    fn mesa(&self) -> bool {
        self.mesa
    }

    fn has(&self, op: Op) -> bool {
        match op {
            Op::UmulHigh => self.umul_high,
            Op::ImulHigh => self.imul_high,
            Op::UaddSat => self.uadd_sat,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Udiv,
    Umod,
    Idiv,
    Irem,
    Imod,
}

const KINDS: [Kind; 5] = [Kind::Udiv, Kind::Umod, Kind::Idiv, Kind::Irem, Kind::Imod];

/// The value the GLSL (or NIR, for `imod`) defines, `bits` bits.
fn reference(k: Kind, n: u64, d: u64, bits: u32) -> u64 {
    let (sn, sd) = (sign_extend(n, bits), sign_extend(d, bits));
    let v = match k {
        Kind::Udiv => n / d,
        Kind::Umod => n % d,
        Kind::Idiv if sn == int_min(bits) && sd == -1 => sn as u64,
        Kind::Idiv => (sn / sd) as u64,
        Kind::Irem if sd == -1 => 0,
        Kind::Irem => (sn % sd) as u64,
        Kind::Imod if sd == -1 => 0,
        Kind::Imod => {
            let r = sn % sd;
            (if r != 0 && (r < 0) != (sd < 0) { r + sd } else { r }) as u64
        }
    };
    v & uint_max(bits)
}

fn build(e: &mut Calc, k: Kind, n: V, d: u64) -> Option<V> {
    match k {
        Kind::Udiv => idiv_const::udiv(e, n, d),
        Kind::Umod => idiv_const::umod(e, n, d),
        Kind::Idiv => idiv_const::idiv(e, n, d as i64),
        Kind::Irem => idiv_const::irem(e, n, d as i64),
        Kind::Imod => idiv_const::imod(e, n, d as i64),
    }
    .unwrap()
}

/// The targets: Mesa's words with every operation (the shader NIR); the
/// shortest with an unsigned multiply-high only (the PowerVR); the shortest
/// with both and `uadd_sat`; the shortest with no multiply-high.
fn targets() -> [Calc; 4] {
    [
        Calc::new(true, true, true, true),
        Calc::new(false, true, false, false),
        Calc::new(false, true, true, true),
        Calc::new(false, false, false, false),
    ]
}

/// Whether a target with no multiply-high may leave `d` to its general
/// sequence: a divisor whose form needs one.
fn needs_mul_high(k: Kind, d: u64, bits: u32) -> bool {
    let max = uint_max(bits);
    match k {
        Kind::Udiv | Kind::Umod => !d.is_power_of_two() && d <= max / 2,
        _ => {
            let sd = sign_extend(d, bits);
            sd != int_min(bits) && !sd.unsigned_abs().is_power_of_two()
        }
    }
}

/// Checks `k` of each operand in `ns` by `d` on every target.
fn check(k: Kind, ns: &[u64], d: u64, bits: u32) {
    let d = d & uint_max(bits);
    for mut e in targets() {
        for &n in ns {
            let n = n & uint_max(bits);
            let got = build(&mut e, k, int(n, bits), d);
            if d == 0 {
                assert!(got.is_none(), "{k:?} by 0 builds nothing");
                continue;
            }
            let Some(got) = got else {
                assert!(
                    !e.umul_high && needs_mul_high(k, d, bits),
                    "{k:?} by {d:#x} at {bits} bits left to the general sequence (mesa {}, umul_high {})",
                    e.mesa,
                    e.umul_high
                );
                break;
            };
            assert_eq!(got.1, bits, "{k:?} by {d:#x}: the result's size");
            assert_eq!(
                got.0,
                reference(k, n, d, bits),
                "{k:?} {n:#x} by {d:#x} at {bits} bits (mesa {}, umul_high {}, imul_high {})",
                e.mesa,
                e.umul_high,
                e.imul_high
            );
        }
    }
}

/// The divisors the issue names, as signed values.
const NAMED: [i64; 10] = [1, 2, 3, 5, 7, 256, 257, -1, -2, -256];

/// Every 8-bit operand by every 8-bit divisor, every form.
#[test]
fn every_8_bit_operand_by_every_divisor() {
    let ns: Vec<u64> = (0..256).collect();
    for k in KINDS {
        for d in 0..256u64 {
            check(k, &ns, d, 8);
        }
    }
}

/// Every 16-bit operand by the named divisors, the ends of the range and a
/// spread of others.
#[test]
fn every_16_bit_operand_by_a_spread_of_divisors() {
    let ns: Vec<u64> = (0..65536).collect();
    let mut ds: Vec<i64> = NAMED.to_vec();
    ds.extend([0, 6, 9, 10, 11, 12, 13, 100, 641, 1000, 4095, 4097, 32767, -32768, -32767, -3, -5, -7, -257, -1000]);
    ds.extend((1..16).flat_map(|k| [1i64 << k, -(1i64 << k)]));
    for k in KINDS {
        for &d in &ds {
            check(k, &ns, d as u64, 16);
        }
    }
}

/// Dense 32-bit operands: the ends, every value near 0 and near the ends,
/// every value near a multiple of `d`, and a pseudo-random spread.
fn operands_32(d: i64) -> Vec<u64> {
    let mut ns: Vec<u64> = Vec::new();
    for c in [0i64, i32::MIN as i64, i32::MAX as i64, u32::MAX as i64, 1 << 31] {
        for o in -300..=300i64 {
            ns.push((c + o) as u64);
        }
    }
    let a = d.unsigned_abs().max(1);
    for m in [1i64, 2, 3, 1000, 65536, (i32::MAX as i64) / a as i64, (u32::MAX as i64) / a as i64] {
        let base = m.wrapping_mul(a as i64);
        for o in -2..=2 {
            ns.push(base.wrapping_add(o) as u64);
            ns.push(base.wrapping_neg().wrapping_add(o) as u64);
        }
    }
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ d as u64;
    for _ in 0..4000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        ns.push(x);
        ns.push(x >> (x % 31));
    }
    ns
}

/// The named divisors and the extreme ones at 32 bits.
#[test]
fn dense_32_bit_operands_by_the_named_divisors() {
    let mut ds: Vec<i64> = NAMED.to_vec();
    ds.extend([0, i32::MAX as i64, i32::MIN as i64, i32::MIN as i64 + 1, u32::MAX as i64, 1 << 31, (1 << 31) + 1]);
    ds.extend([641, 6700417, 65537, 0x7fff_fffe, 0x4000_0001, -0x4000_0001, -65537]);
    for k in KINDS {
        for &d in &ds {
            check(k, &operands_32(d), d as u64, 32);
        }
    }
}

/// Every divisor in -1100..=1100 and every power of two of both signs at
/// 32 bits.
#[test]
fn dense_32_bit_operands_by_every_small_divisor() {
    let mut ds: Vec<i64> = (-1100..=1100).collect();
    ds.extend((11..32).flat_map(|k| [1i64 << k, -(1i64 << k)]));
    for k in KINDS {
        for &d in &ds {
            let mut ns = operands_32(d);
            ns.truncate(4000);
            check(k, &ns, d as u64, 32);
        }
    }
}

/// What the shortest forms cost, in operations (a subtraction two), against
/// Mesa's on a target with the same multiply-high: never more, and fewer
/// for a signed division by a negative power of two.
#[test]
fn the_shortest_forms_are_no_longer_than_mesa_s() {
    let cost = |e: &mut Calc, k: Kind, d: i64| {
        e.ops = 0;
        build(e, k, int(12345, 32), d as u64).expect("built");
        e.ops
    };
    for k in KINDS {
        for d in [2i64, 3, 5, 7, 256, 257, -2, -3, -256, 1000] {
            let mesa = cost(&mut Calc::new(true, true, true, true), k, d);
            let short = cost(&mut Calc::new(false, true, true, true), k, d);
            assert!(short <= mesa, "{k:?} by {d}: {short} operations, Mesa's {mesa}");
        }
    }
    let mesa = cost(&mut Calc::new(true, true, true, true), Kind::Idiv, -256);
    let short = cost(&mut Calc::new(false, true, true, true), Kind::Idiv, -256);
    assert!(short < mesa, "signed / -256: {short} operations, Mesa's {mesa}");
}
