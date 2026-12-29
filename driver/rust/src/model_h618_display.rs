// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The H618's display registers for the host tests of soc::h618_display_chain:
//! they hold what is written, an access to a block whose gate is closed, whose
//! reset is asserted or whose clock does not run panics (on the board it can
//! stop the bus), and the parts the chain waits for behave: the PLLs lock, the
//! HDMI controller's I2C master writes the PHY, the PHY locks when it is
//! powered, programmed and clocked, and the TCON counts lines as time passes.
//!
//! The gate rules are written out here again and not taken from
//! `soc::h618_display::Guard`, which they check.

use crate::mmio::Mmio;
use crate::soc::h618_display_chain::Host;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

const CCU: usize = 0x0300_1000;
const HDMI: usize = 0x0600_0000;

/// What does not work.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fault {
    #[default]
    None,
    /// The PLL at this CCU offset never locks.
    PllNoLock(usize),
    /// Writes to this CCU offset are lost.
    CcuStuck(usize),
    /// `design_id` reads this.
    DesignId(u8),
    /// The PHY does not acknowledge register n.
    PhyNack(u8),
    /// The PHY's I2C master never finishes.
    PhyI2cHangs,
    PhyNoLock,
    /// The PHY's lock bit stays set after its power is off.
    PhyLockStuck,
    /// The TCON's line counter stands still.
    ScanStands,
}

/// One write, in order: address, value, bytes.
pub type Written = (usize, u32, u32);

#[derive(Default)]
pub struct DisplayModel {
    r: RefCell<HashMap<usize, u32>>,
    b: RefCell<HashMap<usize, u8>>,
    /// The PHY's registers.
    pub phy: RefCell<HashMap<u8, u16>>,
    pub writes: RefCell<Vec<Written>>,
    /// The first access of each 4 KiB page, in order.
    pub pages: RefCell<Vec<usize>>,
    pub now_us: Cell<u64>,
    /// The frame the TCON was in when its blanking flag was last cleared.
    cleared_in: Cell<u64>,
    pub fault: Cell<Fault>,
}

impl DisplayModel {
    /// As U-Boot leaves it: everything closed, the PLLs at the manual's
    /// defaults, SRAM C with the CPU.
    pub fn cold() -> DisplayModel {
        let m = DisplayModel::default();
        for (a, v) in [(CCU + 0x40, 0x0800_6203), (CCU + 0x60, 0x0800_2301), (0x0300_0004, 1 << 24)] {
            m.r.borrow_mut().insert(a, v);
        }
        // fc_packet_tx_en's reset value, which nobody writes
        m.b.borrow_mut().insert(HDMI + 0x10e3, 0x1f);
        m
    }

    fn word(&self, a: usize) -> u32 {
        self.r.borrow().get(&a).copied().unwrap_or(0)
    }
    fn byte(&self, off: usize) -> u8 {
        self.b.borrow().get(&(HDMI + off)).copied().unwrap_or(0)
    }
    fn ccu(&self, off: usize, bits: u32) -> bool {
        self.word(CCU + off) & bits == bits
    }
    fn pll(&self, off: usize) -> bool {
        self.ccu(off, 1 << 31 | 1 << 29 | 1 << 27) && self.fault.get() != Fault::PllNoLock(off)
    }

    /// Why the block of `a` cannot be accessed now.
    pub fn closed(&self, a: usize) -> Option<&'static str> {
        let de = || {
            if !self.ccu(0x60c, 0x1_0001) || !self.ccu(0x600, 1 << 31) {
                Some("the display engine is closed")
            } else if !self.pll(0x60) {
                Some("PLL_DE is off")
            } else {
                None
            }
        };
        match a {
            0x0300_0000..=0x0300_1fff => None,
            0x0100_8000..=0x0100_80ff => de(),
            0x0100_8100..=0x0100_81ff | 0x0110_0000..=0x012f_ffff => {
                de().or(match [0, 4, 8].iter().all(|o| self.word(0x0100_8000 + o) & 1 == 1) {
                    true => None,
                    false => Some("mixer 0 is closed"),
                })
            }
            0x0651_0000..=0x0651_0fff if !self.ccu(0xb5c, 0x1_0001) => Some("the TCON TOP is closed"),
            0x0651_0000..=0x0651_0fff => None,
            0x0651_5000..=0x0651_5fff if !self.ccu(0xb9c, 0x1_0001) => Some("the TCON is closed"),
            0x0651_5000..=0x0651_5fff if !self.ccu(0xb80, 1 << 31) || !self.pll(0x40) => Some("the TCON has no clock"),
            0x0651_5000..=0x0651_5fff => None,
            0x0600_0000..=0x0600_7fff | 0x0601_0000..=0x0601_0fff => {
                if !self.ccu(0xb1c, 0x3_0001) {
                    Some("the HDMI is closed")
                } else if !self.ccu(0xb00, 1 << 31) || !self.ccu(0xb04, 1 << 31) || !self.pll(0x40) {
                    Some("the HDMI has no clock")
                } else {
                    None
                }
            }
            _ => Some("not a display register"),
        }
    }

    fn access(&self, a: usize) {
        if let Some(why) = self.closed(a) {
            panic!("access to {a:#010x}: {why}");
        }
        let page = a & !0xfff;
        let mut p = self.pages.borrow_mut();
        if !p.contains(&page) {
            p.push(page);
        }
    }

    /// The frames the TCON has begun, each with its blanking, and the line it
    /// is at.
    pub fn scan(&self) -> (u64, u32) {
        let t = |o: usize| self.word(0x0651_5000 + o);
        if t(0) >> 31 == 0 || t(0x90) >> 31 == 0 || self.fault.get() == Fault::ScanStands {
            return (0, 0);
        }
        let hz = 297_000_000 / u64::from((self.word(CCU + 0xb80) & 0xf) + 1);
        let (htotal, vtotal) = (u64::from(t(0xa0) >> 16) + 1, u64::from(t(0xa4) >> 16) / 2);
        let lines = self.now_us.get() * hz / 1_000_000 / htotal;
        (lines / vtotal, (lines % vtotal) as u32)
    }

    fn phy_locked(&self) -> bool {
        let c = self.byte(0x3000);
        let phy = self.phy.borrow();
        // the first row whose clock is not below the pixel clock's
        let want = match self.word(CCU + 0xb00) & 0xf {
            3 => (0x72, 0x13),
            1 => (0x51, 0x19),
            _ => (0, 0),
        };
        let programmed = phy.len() == 9 && (phy.get(&0x06), phy.get(&0x10)) == (Some(&want.0), Some(&want.1));
        // TXPWRON and SVSRET on, PDDQ and SELDIPIF off, the reset released
        let powered = c & 0x39 == 0x28 && self.byte(0x4005) == 0;
        let routed = self.word(0x0651_0020) == 0x1010_0000;
        match self.fault.get() {
            Fault::PhyNoLock => false,
            Fault::PhyLockStuck => true,
            _ => programmed && powered && routed,
        }
    }

    /// A register's value with no access made.
    pub fn peek(&self, a: usize, width: usize) -> u32 {
        if width == 1 {
            return u32::from(self.peek8(a - HDMI));
        }
        let v = self.word(a);
        match a - (a & 0xfff) {
            CCU if matches!(a & 0xfff, 0x40 | 0x60) && v >> 31 == 1 && v >> 29 & 1 == 1 => {
                v | if self.fault.get() == Fault::PllNoLock(a & 0xfff) { 0 } else { 1 << 28 }
            }
            0x0651_5000 if a & 0xfff == 0xfc => self.scan().1 | 1 << 30,
            // the blanking's and the line's flags, as the golden dump has them
            0x0651_5000 if a & 0xfff == 4 && self.scan().0 > self.cleared_in.get() => v | 0x5000,
            _ => v,
        }
    }

    fn peek8(&self, off: usize) -> u8 {
        match off {
            0 => match self.fault.get() {
                Fault::DesignId(v) => v,
                _ => 0x21,
            },
            1..=6 => [0x2a, 0xa0, 0xc1, 0x9f, 0x62, 0xf3][off - 1],
            // lock, hot plug and four receivers, sensed when enabled
            0x3004 => u8::from(self.phy_locked()) | if self.byte(0x3000) & 4 != 0 { 0xf2 } else { 0 },
            // requests that take themselves back
            0x4002 => 0xdf,
            // the clocks present: pixel, TMDS (and prep, as the board has it)
            0x4006 if self.byte(0x4001) & 3 == 0 && self.phy_locked() => 0x71,
            // written 1 by Linux, too, and read 0 on the board
            0x4007 => 0,
            _ => self.byte(off),
        }
    }

    /// The controller's I2C master, told to write.
    fn phy_write(&self) {
        let f = self.fault.get();
        if f == Fault::PhyI2cHangs {
            return;
        }
        let reg = self.byte(0x3021);
        let answers = self.byte(0x3020) == 0x69 && self.byte(0x3001) & 0x20 == 0 && self.byte(0x4005) == 0;
        let ok = answers && f != Fault::PhyNack(reg);
        if ok {
            let v = u16::from(self.byte(0x3022)) << 8 | u16::from(self.byte(0x3023));
            self.phy.borrow_mut().insert(reg, v);
        }
        self.b.borrow_mut().insert(HDMI + 0x0108, if ok { 2 } else { 1 });
    }

    /// The values written to one register, in order.
    pub fn written(&self, a: usize) -> Vec<u32> {
        self.writes.borrow().iter().filter(|w| w.0 == a).map(|w| w.1).collect()
    }
}

impl Mmio for &DisplayModel {
    fn read32(&self, a: usize) -> u32 {
        self.access(a);
        assert!(!(HDMI..HDMI + 0x8000).contains(&a), "a word read of the byte registers at {a:#x}");
        self.peek(a, 4)
    }
    fn write32(&self, a: usize, v: u32) {
        self.access(a);
        assert!(!(HDMI..HDMI + 0x8000).contains(&a), "a word write to the byte registers at {a:#x}");
        self.writes.borrow_mut().push((a, v, 4));
        if a == 0x0651_5004 {
            self.cleared_in.set(self.scan().0);
        }
        if self.fault.get() != Fault::CcuStuck(a.wrapping_sub(CCU)) {
            // a PLL's lock bit is read only
            let pll = a == CCU + 0x40 || a == CCU + 0x60;
            self.r.borrow_mut().insert(a, if pll { v & !(1 << 28) } else { v });
        }
    }
    fn read8(&self, a: usize) -> u8 {
        self.access(a);
        self.peek8(a - HDMI)
    }
    fn write8(&self, a: usize, v: u8) {
        self.access(a);
        self.writes.borrow_mut().push((a, u32::from(v), 1));
        match a - HDMI {
            // write one to clear
            0x0108 => {
                let left = self.byte(0x0108) & !v;
                self.b.borrow_mut().insert(a, left);
            }
            0x3026 if v == 0x10 => self.phy_write(),
            off => {
                self.b.borrow_mut().insert(a, v);
                if off == 0x4005 && v & 1 == 1 {
                    self.phy.borrow_mut().clear();
                }
            }
        }
    }
}

/// The image: its stages and lines kept, its delays the model's time.
pub struct TestHost<'a> {
    pub m: &'a DisplayModel,
    pub stages: Vec<u32>,
    pub lines: Vec<String>,
}

impl<'a> TestHost<'a> {
    pub fn new(m: &'a DisplayModel) -> TestHost<'a> {
        TestHost { m, stages: vec![], lines: vec![] }
    }
}

impl Host for TestHost<'_> {
    fn stage(&mut self, stage: u32) {
        self.stages.push(stage);
    }
    fn line(&mut self, line: &str) {
        self.lines.push(line.to_string());
    }
    fn delay_us(&mut self, us: u32) {
        self.m.now_us.set(self.m.now_us.get() + u64::from(us));
    }
}
