// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Allwinner's two-wire interface (`allwinner,sun6i-a31-i2c`: the H616's
//! `r_i2c`) as a polled master that reads a device's 8-bit registers. It can
//! write the register's address and nothing else: there is no entry that
//! gives a device a value. The clock, the reset and the pins are the
//! caller's (`soc::h618`).
//!
//! Facts from Linux v6.18 drivers/i2c/busses/i2c-mv64xxx.c (GPL-2.0: facts
//! and file:line only, nothing transcribed):
//!
//! 1. Registers (:164-172): address 0x00, extended address 0x04, data 0x08,
//!    control 0x0c, status 0x10, clock 0x14, soft reset 0x18. Control
//!    (:33-38): ACK bit 2, IFLG 3, STOP 4, START 5, enable 6, interrupt
//!    enable 7. Clock (:30-31): N in bits 2:0, M in bits 6:3; the bus runs at
//!    the input / (10 (M + 1) 2^N) (:817-824, `clk_n_base_0` for this
//!    compatible, :872-874).
//! 2. The start (:203-226): soft reset, clock, both addresses 0, enable with
//!    STOP.
//! 3. IFLG is set when a step has ended, and the status says how. On this
//!    compatible it is cleared by writing it 1 (`irq_clear_inverted`,
//!    :531-533, :917). The status may follow IFLG by up to 100 ns (:516-525).
//! 4. The statuses of a write of one byte and a read of one (:41-57):
//!    started 0x08, address and write acknowledged 0x18, byte acknowledged
//!    0x28, started again 0x10, address and read acknowledged 0x40, byte read
//!    and not acknowledged 0x58, idle 0xf8.
//!
//! Nothing here waits without an end: a step has [`STEP_WAIT_US`], about ten
//! times what it takes at 100 kHz, and a register read has six of them.

use crate::mmio::Mmio;

pub const ADDR: usize = 0x00;
pub const EXT_ADDR: usize = 0x04;
pub const DATA: usize = 0x08;
pub const CONTROL: usize = 0x0c;
pub const STATUS: usize = 0x10;
pub const CLOCK: usize = 0x14;
pub const SOFT_RESET: usize = 0x18;

pub const CONTROL_IFLG: u32 = 1 << 3;
pub const CONTROL_STOP: u32 = 1 << 4;
pub const CONTROL_START: u32 = 1 << 5;
pub const CONTROL_ENABLE: u32 = 1 << 6;

pub const STARTED: u8 = 0x08;
pub const STARTED_AGAIN: u8 = 0x10;
pub const WRITE_ADDR_ACK: u8 = 0x18;
pub const WRITE_DATA_ACK: u8 = 0x28;
pub const READ_ADDR_ACK: u8 = 0x40;
pub const READ_DATA_NACK: u8 = 0x58;

/// The clock register for 100 kHz from 24 MHz: N = 1, M = 11 (fact 1).
pub const CLOCK_100K_OF_24M: u32 = 11 << 3 | 1;

/// The longest one step may take; a byte and its acknowledge are 90 us at
/// 100 kHz.
pub const STEP_WAIT_US: u32 = 1000;
const POLL_US: u32 = 5;

/// The steps of a register read, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Step {
    Start = 1,
    WriteAddress,
    Register,
    StartAgain,
    ReadAddress,
    Value,
}

/// Where a read stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The step did not end: a line held low, or no clock.
    Timeout(Step),
    /// It ended with this status and not with its own.
    Status(Step, u8),
}

/// The controller at `base` reset and enabled, its bus at 100 kHz from a
/// 24 MHz input.
pub fn init(m: &impl Mmio, base: usize) {
    m.write32(base + SOFT_RESET, 0);
    m.write32(base + CLOCK, CLOCK_100K_OF_24M);
    m.write32(base + ADDR, 0);
    m.write32(base + EXT_ADDR, 0);
    m.write32(base + CONTROL, CONTROL_ENABLE | CONTROL_STOP);
}

/// The controller off: it drives neither line.
pub fn off(m: &impl Mmio, base: usize) {
    m.write32(base + CONTROL, 0);
}

fn step(
    m: &impl Mmio,
    base: usize,
    s: Step,
    control: u32,
    want: u8,
    delay_us: &mut impl FnMut(u32),
) -> Result<(), Refusal> {
    m.write32(base + CONTROL, CONTROL_ENABLE | CONTROL_IFLG | control);
    let mut t = 0;
    while m.read32(base + CONTROL) & CONTROL_IFLG == 0 {
        if t >= STEP_WAIT_US {
            return Err(Refusal::Timeout(s));
        }
        delay_us(POLL_US);
        t += POLL_US;
    }
    delay_us(1);
    match m.read32(base + STATUS) as u8 {
        got if got == want => Ok(()),
        got => Err(Refusal::Status(s, got)),
    }
}

/// Register `reg` of the device at the 7-bit address `device`: the register's
/// address written, a second start, one byte read and not acknowledged, and
/// the bus released whatever happened.
pub fn read_reg(
    m: &impl Mmio,
    base: usize,
    device: u8,
    reg: u8,
    delay_us: &mut impl FnMut(u32),
) -> Result<u8, Refusal> {
    let mut run = || {
        step(m, base, Step::Start, CONTROL_START, STARTED, delay_us)?;
        m.write32(base + DATA, u32::from(device) << 1);
        step(m, base, Step::WriteAddress, 0, WRITE_ADDR_ACK, delay_us)?;
        m.write32(base + DATA, u32::from(reg));
        step(m, base, Step::Register, 0, WRITE_DATA_ACK, delay_us)?;
        step(m, base, Step::StartAgain, CONTROL_START, STARTED_AGAIN, delay_us)?;
        m.write32(base + DATA, u32::from(device) << 1 | 1);
        step(m, base, Step::ReadAddress, 0, READ_ADDR_ACK, delay_us)?;
        step(m, base, Step::Value, 0, READ_DATA_NACK, delay_us)?;
        Ok(m.read32(base + DATA) as u8)
    };
    let r = run();
    m.write32(base + CONTROL, CONTROL_ENABLE | CONTROL_IFLG | CONTROL_STOP);
    let mut t = 0;
    while m.read32(base + CONTROL) & CONTROL_STOP != 0 && t < STEP_WAIT_US {
        delay_us(POLL_US);
        t += POLL_US;
    }
    r
}

/// A controller with one device of 256 registers behind it, for the tests
/// here and of the callers. It has the protocol's state, so a step out of
/// order gets the status the wire would give.
#[cfg(test)]
pub(crate) mod model {
    use super::*;
    use std::cell::RefCell;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Bus {
        Idle,
        Started,
        Written,
        Reading,
    }

    pub struct Twi {
        pub base: usize,
        pub device: u8,
        pub regs: [u8; 256],
        /// SDA held low: no start ever ends.
        pub stuck: bool,
        s: RefCell<State>,
    }

    struct State {
        bus: Bus,
        iflg: bool,
        status: u8,
        data: u8,
        index: u8,
        /// The bytes that went to the device after its address.
        written: Vec<u8>,
        clock: u32,
        on: bool,
        left: u32,
    }

    impl Twi {
        pub fn new(base: usize, device: u8, regs: &[(u8, u8)]) -> Twi {
            let mut r = [0; 256];
            for &(k, v) in regs {
                r[usize::from(k)] = v;
            }
            let s = State {
                bus: Bus::Idle,
                iflg: false,
                status: 0xf8,
                data: 0,
                index: 0,
                written: vec![],
                clock: 0,
                on: false,
                left: 0,
            };
            Twi { base, device, regs: r, stuck: false, s: RefCell::new(s) }
        }

        /// What the device was given, its registers' addresses.
        pub fn written(&self) -> Vec<u8> {
            self.s.borrow().written.clone()
        }

        /// The bus released and the controller off.
        pub fn released(&self) -> bool {
            let s = self.s.borrow();
            s.bus == Bus::Idle && !s.on
        }

        pub fn holds(&self, a: usize) -> bool {
            (self.base..self.base + 0x20).contains(&a)
        }
    }

    impl Mmio for Twi {
        fn read32(&self, a: usize) -> u32 {
            let mut s = self.s.borrow_mut();
            match a - self.base {
                /* a step takes a few looks */
                CONTROL => {
                    s.left = s.left.saturating_sub(1);
                    let ended = s.iflg && s.left == 0;
                    (CONTROL_ENABLE * u32::from(s.on)) | (CONTROL_IFLG * u32::from(ended))
                }
                STATUS => u32::from(s.status),
                DATA => u32::from(s.data),
                _ => 0,
            }
        }

        fn write32(&self, a: usize, v: u32) {
            let mut s = self.s.borrow_mut();
            match a - self.base {
                DATA => s.data = v as u8,
                CLOCK => s.clock = v,
                CONTROL => {
                    s.on = v & CONTROL_ENABLE != 0;
                    if v & CONTROL_STOP != 0 || !s.on {
                        (s.bus, s.iflg, s.status) = (Bus::Idle, false, 0xf8);
                        return;
                    }
                    assert_eq!(s.clock, CLOCK_100K_OF_24M);
                    if v & CONTROL_IFLG == 0 {
                        return;
                    }
                    s.iflg = !self.stuck;
                    s.left = 4;
                    let (bus, status) = match (v & CONTROL_START != 0, s.bus) {
                        (true, Bus::Idle) => (Bus::Started, STARTED),
                        (true, _) => (Bus::Started, STARTED_AGAIN),
                        (false, Bus::Started) if s.data >> 1 != self.device => {
                            (Bus::Started, if s.data & 1 != 0 { 0x48 } else { 0x20 })
                        }
                        (false, Bus::Started) if s.data & 1 != 0 => (Bus::Reading, READ_ADDR_ACK),
                        (false, Bus::Started) => (Bus::Written, WRITE_ADDR_ACK),
                        (false, Bus::Written) => {
                            s.index = s.data;
                            let b = s.data;
                            s.written.push(b);
                            (Bus::Written, WRITE_DATA_ACK)
                        }
                        (false, Bus::Reading) => {
                            s.data = self.regs[usize::from(s.index)];
                            (Bus::Reading, READ_DATA_NACK)
                        }
                        (false, Bus::Idle) => (Bus::Idle, 0),
                    };
                    (s.bus, s.status) = (bus, status);
                }
                _ => {}
            }
        }

        fn read8(&self, _: usize) -> u8 {
            unreachable!()
        }
        fn write8(&self, _: usize, _: u8) {
            unreachable!()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::model::Twi;
    use super::*;

    const BASE: usize = 0x0708_1400;

    #[test]
    fn a_register_is_read_and_only_its_address_written() {
        let t = Twi::new(BASE, 0x36, &[(0x13, 0x28), (0x03, 0x4b)]);
        init(&t, BASE);
        let mut us = 0;
        assert_eq!(read_reg(&t, BASE, 0x36, 0x13, &mut |d| us += d), Ok(0x28));
        assert_eq!(read_reg(&t, BASE, 0x36, 0x03, &mut |d| us += d), Ok(0x4b));
        assert_eq!(t.written(), [0x13, 0x03]);
        assert!(!t.released());
        off(&t, BASE);
        assert!(t.released());
    }

    #[test]
    fn a_device_that_is_not_there_is_named_and_the_bus_released() {
        let t = Twi::new(BASE, 0x36, &[]);
        init(&t, BASE);
        assert_eq!(read_reg(&t, BASE, 0x34, 0x13, &mut |_| {}), Err(Refusal::Status(Step::WriteAddress, 0x20)));
        assert!(t.written().is_empty());
        off(&t, BASE);
        assert!(t.released());
    }

    #[test]
    fn a_line_held_low_ends_in_a_bounded_time() {
        let mut t = Twi::new(BASE, 0x36, &[]);
        t.stuck = true;
        init(&t, BASE);
        let mut us = 0;
        assert_eq!(read_reg(&t, BASE, 0x36, 0x13, &mut |d| us += d), Err(Refusal::Timeout(Step::Start)));
        assert!(us <= 2 * STEP_WAIT_US, "{us}");
    }
}
