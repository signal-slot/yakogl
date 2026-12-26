// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The chain against the golden dumps: after soc::h618_display_chain ran for a
//! mode on the register model, every register the running board's Linux had for
//! that mode reads the same, or is in [`NOT_REPRODUCED`] with the reason.

use crate::model_h618_display::{DisplayModel, TestHost};
use crate::soc::h618_display::{Guard, DUMP};
use crate::soc::h618_display_chain::{bring_up, dump, stage, Config, Show};
use crate::video::{VideoMode, FHD1080_60, HD720_60};

const DUMP_720P: &str = include_str!("../../../docs/orangepi-zero2w-display-dump-linux-1280x720.txt");
const DUMP_1080P: &str = include_str!("../../../docs/orangepi-zero2w-display-dump-linux-1920x1080.txt");

/// One register of a dump: address, width, name, value.
fn registers(text: &str) -> Vec<(usize, usize, String, u32)> {
    let mut out = vec![];
    for l in text.lines().filter(|l| l.starts_with("0x")) {
        let f: Vec<&str> = l.split_whitespace().collect();
        let addr = usize::from_str_radix(&f[0][2..], 16).unwrap();
        let width: usize = f[1].parse().unwrap();
        for (i, v) in f[3..].iter().enumerate() {
            out.push((addr + i * width, width, f[2].to_string(), u32::from_str_radix(v, 16).unwrap()));
        }
    }
    assert!(text.lines().any(|l| l == "gates_open True"));
    out
}

/// The words of the dump's row that starts at `addr`.
pub fn words(text: &str, addr: usize) -> Vec<u32> {
    let name = registers(text).into_iter().find(|r| r.0 == addr).unwrap().2;
    registers(text).into_iter().filter(|r| r.2 == name).map(|r| r.3).collect()
}

/// The framebuffer of the test: not where Linux had its own.
const FB: u32 = 0x6300_0000;

/// The dumped registers the chain does not make equal, each with why.
const NOT_REPRODUCED: [(usize, &str); 15] = [
    (0x0300_1048, "PLL_VIDEO1: not in this chain; off, at Linux's probe value"),
    (0x0300_1050, "PLL_VIDEO2: not in this chain; off, at Linux's probe value"),
    (0x0300_1b10, "the CEC clock: CEC is not used"),
    (0x0100_8000, "the DE's resets: Linux also releases mixer 1, unused here"),
    (0x0100_8004, "the DE's module clocks: Linux also opens mixer 1's"),
    (0x0100_8104, "mixer 0's STATUS: read only (sun8i_mixer.h:20), it changes with the scan"),
    (0x0128_109c, "a blend mode word past the mixer's three planes: nobody writes it, its reset value"),
    (0x0128_10a0, "the same"),
    (0x0128_10a4, "the same"),
    (0x011c_1010, "the framebuffer's address: Linux's own memory"),
    (0x0651_5004, "TV_GINT0: status flags (bit 14 vertical blanking, bit 12 line)"),
    (0x0651_50fc, "TV_DEBUG: status, the line being scanned"),
    (0x0651_5338, "TV_DATA_IO_TRI0: nobody writes it, its reset value"),
    (0x0651_533c, "TV_DATA_IO_TRI1: nobody writes it, its reset value"),
    (0x0601_0014, "the PHY wrapper's 0x14: nobody writes it on this SoC, its reset value"),
];

fn after(mode: VideoMode) -> DisplayModel {
    let m = DisplayModel::cold();
    let cfg = Config { mode, show: Show::Layer(FB), stop_after: stage::LAST };
    let mut h = TestHost::new(&m);
    let r = bring_up(&Guard::new(&m), &cfg, &mut h);
    assert!(r.is_ok(), "{r:?} {:#?}", h.lines);
    m
}

#[test]
fn the_registers_are_the_golden_dump_s() {
    let mut differ = std::collections::BTreeSet::new();
    for (mode, text) in [(HD720_60, DUMP_720P), (FHD1080_60, DUMP_1080P)] {
        let m = after(mode);
        for (addr, width, name, golden) in registers(text) {
            let ours = m.peek(addr, width);
            if ours == golden {
                continue;
            }
            assert!(
                NOT_REPRODUCED.iter().any(|n| n.0 == addr),
                "{}p: {addr:#010x} ({name}): {ours:#x}, golden {golden:#x}",
                mode.vactive
            );
            differ.insert(addr);
        }
    }
    let listed: std::collections::BTreeSet<usize> = NOT_REPRODUCED.iter().map(|n| n.0).collect();
    assert_eq!(listed, differ, "a listed register that is equal in every mode does not belong in the list");
}

/// The images print the same ranges in the same format, so that a run's log
/// compares with the dumps line by line.
#[test]
fn a_dump_of_the_chain_has_the_golden_dump_s_rows() {
    let m = after(HD720_60);
    let mut h = TestHost::new(&m);
    dump(&Guard::new(&m), &mut h);
    let head = |l: &str| l.splitn(4, ' ').take(3).collect::<Vec<_>>().join(" ");
    let golden: Vec<&str> = DUMP_720P.lines().filter(|l| l.starts_with("0x")).collect();
    assert_eq!(h.lines.len(), DUMP.len());
    assert_eq!(h.lines.iter().map(|l| head(l)).collect::<Vec<_>>(), golden.iter().map(|l| head(l)).collect::<Vec<_>>());
    for (ours, golden) in h.lines.iter().zip(&golden) {
        assert_eq!(ours.len(), golden.len(), "{golden}");
    }
}
