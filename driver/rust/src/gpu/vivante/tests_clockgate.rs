// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the module clock-gating workaround `hw::init_with` applies
//! on model 0x7000 revisions 0x6202 and 0x6203 as Linux's etnaviv does
//! (`etnaviv_gpu.c`, v6.12 :645-655), and not on 0x6204.

use super::regs::*;
use super::*;
use crate::model::{Model, TestEnv, GC};

const TX: u32 = 0x80;
const SE_RA: u32 = 0x60;

/// PM_POWER_CONTROLS and PM_MODULE_CONTROLS as `init_with` leaves them.
fn init_regs(rev: u32) -> (u32, u32) {
    let m = Model::new();
    m.poke(GC, 0x20, 0x7000);
    m.poke(GC, 0x24, rev);
    let regs = m.base(GC);
    let opts = hw::HwOptions { clock_gate_part: Some(hw::part_of(&m, regs)), ..Default::default() };
    hw::init_with(&m, regs, &TestEnv::default(), opts);
    (m.peek(GC, VIVS_PM_POWER_CONTROLS), m.peek(GC, VIVS_PM_MODULE_CONTROLS))
}

#[test]
fn rev_6203_disables_tx_gating_and_keeps_module_gating_on() {
    let (ppc, pmc) = init_regs(0x6203);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc & TX, TX);
    assert_eq!(pmc & SE_RA, 0);
    assert_eq!(pmc & 0x3_0000, 0x3_0000);
}

#[test]
fn rev_6202_disables_tx_se_and_ra_gating() {
    let (ppc, pmc) = init_regs(0x6202);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc & (TX | SE_RA), TX | SE_RA);
}

#[test]
fn rev_6204_gets_no_workaround() {
    let (ppc, pmc) = init_regs(0x6204);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc, 0x3_0000);
}
