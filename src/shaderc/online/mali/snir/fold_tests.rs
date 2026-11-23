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
