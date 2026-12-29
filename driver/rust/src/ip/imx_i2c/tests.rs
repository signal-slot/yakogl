// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of `ip::imx_i2c` against a scripted model of the controller.
//!
//! The model restates the offsets and bits from NXP's MIMX8MN6_ca53.h, and
//! does not import them from the driver, so a wrong constant in the driver
//! cannot agree with itself. It answers the way the module doc's rules say
//! the block behaves. These accesses fail the test (they panic):
//! - a 32-bit access (the block is driven with byte accesses);
//! - an offset the model does not have;
//! - an I2DR write that is not due: no address cycle pending, a receive in
//!   progress, or no target addressed;
//! - a byte clocked in after the master sent a NACK;
//! - IFDR written while IEN is set (the SDK's init order).
//!
//! The model's own assumptions, which IMX8MNRM was not read to confirm:
//! - IBB follows START and STOP at once (the model has no bus delay);
//! - a block reset (IEN 0 then 1) clears IBB unless the model holds SDA low
//!   (`sda_stuck`).
//!
//! The targets are `model_mp25_i2c`'s [`I2cDevice`]s, so the ADV7535 here is
//! the one that the STM32 controller's tests use.

use super::*;
use crate::env::{Env, Level};
use crate::ip::adv7535::{self, Bridge};
use crate::model_mp25_i2c::{Adv7535Config, Adv7535Handle, I2cDevice};
use std::cell::RefCell;

const BASE: usize = 0x30a3_0000; // I2C2 (MIMX8MN6_ca53.h I2C2_BASE)

const M_IFDR: usize = 0x04;
const M_I2CR: usize = 0x08;
const M_I2SR: usize = 0x0c;
const M_I2DR: usize = 0x10;
const M_IADR: usize = 0x00;

const CR_IEN: u8 = 0x80;
const CR_MSTA: u8 = 0x20;
const CR_MTX: u8 = 0x10;
const CR_TXAK: u8 = 0x08;
const CR_RSTA: u8 = 0x04;

const SR_ICF: u8 = 0x80;
const SR_IBB: u8 = 0x20;
const SR_IAL: u8 = 0x10;
const SR_IIF: u8 = 0x02;
const SR_RXAK: u8 = 0x01;

/// One event on the wires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Start { addr: u8, read: bool, restart: bool },
    Nack(u8),
    Write(u8),
    Read(u8, bool),
    Stop,
    ArbLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// MSTA or RSTA set: the next I2DR write is an address.
    Addr {
        restart: bool,
    },
    /// Addressed for writing.
    Tx,
    /// Addressed for reading; `nacked` is whether the master sent a NACK.
    Rx {
        nacked: bool,
    },
    /// The address got no ACK.
    Nacked,
}

#[derive(Default)]
struct Faults {
    /// Arbitration is lost during the next address byte.
    arb_loss_on_address: bool,
    /// IIF never comes after an I2DR write (a target holds SCL low).
    hold_scl: bool,
    /// SDA held low: IBB stays set whatever the block does.
    sda_stuck: bool,
}

struct St {
    i2cr: u8,
    ifdr: u8,
    sr: u8,
    dr: u8,
    phase: Phase,
    cur: Option<(usize, u8)>,
    devs: Vec<Box<dyn I2cDevice>>,
    ev: Vec<Ev>,
    faults: Faults,
    /// A byte to be read from I2DR has been received.
    rx_ready: bool,
    /// The next I2DR read is the dummy read after a read address.
    rx_dummy: bool,
}

struct Model(RefCell<St>);

impl Model {
    fn new() -> Model {
        Model(RefCell::new(St {
            i2cr: 0,
            ifdr: 0,
            sr: SR_ICF,
            dr: 0,
            phase: Phase::Idle,
            cur: None,
            devs: vec![],
            ev: vec![],
            faults: Faults::default(),
            rx_ready: false,
            rx_dummy: false,
        }))
    }

    fn with(dev: Box<dyn I2cDevice>) -> Model {
        let m = Model::new();
        m.0.borrow_mut().devs.push(dev);
        m
    }

    fn events(&self) -> Vec<Ev> {
        self.0.borrow().ev.clone()
    }

    fn faults(&self) -> std::cell::RefMut<'_, Faults> {
        std::cell::RefMut::map(self.0.borrow_mut(), |s| &mut s.faults)
    }

    fn ifdr(&self) -> u8 {
        self.0.borrow().ifdr
    }

    fn i2cr(&self) -> u8 {
        self.0.borrow().i2cr
    }
}

impl St {
    fn stop(&mut self) {
        if let Some((d, _)) = self.cur.take() {
            self.devs[d].stop();
        }
        self.phase = Phase::Idle;
        if !self.faults.sda_stuck {
            self.sr &= !SR_IBB;
        }
        self.ev.push(Ev::Stop);
    }

    fn byte_done(&mut self) {
        self.sr |= SR_IIF | SR_ICF;
    }

    /// Clock one byte in from the addressed target, ACKed unless TXAK.
    fn receive(&mut self) {
        let Phase::Rx { nacked } = self.phase else { return };
        assert!(!nacked, "a byte clocked in after the master's NACK");
        let (d, a) = self.cur.expect("receive with no target");
        let b = self.devs[d].read(a);
        let nack = self.i2cr & CR_TXAK != 0;
        self.dr = b;
        self.rx_ready = true;
        self.ev.push(Ev::Read(b, !nack));
        self.phase = Phase::Rx { nacked: nack };
        self.byte_done();
    }

    fn write_cr(&mut self, v: u8) {
        let old = self.i2cr;
        if v & CR_IEN == 0 {
            // Disabled: the block's state goes back to idle.
            self.i2cr = v & !CR_RSTA;
            if old & CR_IEN != 0 {
                if let Some((d, _)) = self.cur.take() {
                    self.devs[d].stop();
                }
                self.phase = Phase::Idle;
                self.sr = SR_ICF | if self.faults.sda_stuck { SR_IBB } else { 0 };
            }
            return;
        }
        let rise = |b: u8| old & b == 0 && v & b != 0;
        let fall = |b: u8| old & b != 0 && v & b == 0;
        self.i2cr = v & !CR_RSTA;
        if old & CR_IEN == 0 {
            return;
        }
        if rise(CR_MSTA) {
            assert!(v & CR_MTX != 0, "START without MTX");
            if self.sr & SR_IBB != 0 {
                // Starting on a busy bus loses arbitration at once.
                self.sr |= SR_IAL | SR_IIF;
                self.i2cr &= !CR_MSTA;
                self.ev.push(Ev::ArbLost);
                return;
            }
            self.sr |= SR_IBB;
            self.phase = Phase::Addr { restart: false };
        } else if fall(CR_MSTA) {
            self.stop();
        } else if v & CR_RSTA != 0 {
            assert!(v & CR_MSTA != 0, "RSTA while not master");
            assert!(v & CR_MTX != 0, "RSTA without MTX");
            self.phase = Phase::Addr { restart: true };
        }
    }

    fn write_dr(&mut self, b: u8) {
        assert!(self.i2cr & CR_MTX != 0, "I2DR written in receive mode");
        if self.faults.hold_scl {
            return;
        }
        match self.phase {
            Phase::Addr { restart } => {
                if self.faults.arb_loss_on_address {
                    self.faults.arb_loss_on_address = false;
                    self.sr |= SR_IAL | SR_IIF;
                    self.i2cr &= !CR_MSTA;
                    self.phase = Phase::Idle;
                    self.ev.push(Ev::ArbLost);
                    return;
                }
                let (addr, read) = (b >> 1, b & 1 != 0);
                self.dr = b;
                match self.devs.iter().position(|d| d.acks(addr)) {
                    Some(d) => {
                        self.devs[d].start(addr, read);
                        self.cur = Some((d, addr));
                        self.sr &= !SR_RXAK;
                        self.phase = if read { Phase::Rx { nacked: false } } else { Phase::Tx };
                        self.rx_dummy = read;
                        self.rx_ready = false;
                        self.ev.push(Ev::Start { addr, read, restart });
                    }
                    None => {
                        self.cur = None;
                        self.sr |= SR_RXAK;
                        self.phase = Phase::Nacked;
                        self.ev.push(Ev::Nack(addr));
                    }
                }
                self.byte_done();
            }
            Phase::Tx => {
                let (d, a) = self.cur.unwrap();
                let ack = self.devs[d].write(a, b);
                if ack {
                    self.sr &= !SR_RXAK;
                } else {
                    self.sr |= SR_RXAK;
                }
                self.ev.push(Ev::Write(b));
                self.byte_done();
            }
            p => panic!("I2DR written with no byte due ({p:?})"),
        }
    }

    fn read_dr(&mut self) -> u8 {
        let v = self.dr;
        if let Phase::Rx { .. } = self.phase {
            if self.i2cr & CR_MTX == 0 {
                if self.rx_dummy {
                    self.rx_dummy = false;
                } else {
                    assert!(self.rx_ready, "I2DR read with no byte received");
                }
                self.rx_ready = false;
                if self.i2cr & CR_MSTA != 0 {
                    self.receive();
                }
            }
        }
        v
    }
}

impl Mmio for Model {
    fn read32(&self, a: usize) -> u32 {
        panic!("32-bit read at {a:#x}")
    }
    fn write32(&self, a: usize, _v: u32) {
        panic!("32-bit write at {a:#x}")
    }
    fn read8(&self, a: usize) -> u8 {
        let mut s = self.0.borrow_mut();
        match a - BASE {
            M_IADR => 0,
            M_IFDR => s.ifdr,
            M_I2CR => s.i2cr,
            M_I2SR => s.sr,
            M_I2DR => s.read_dr(),
            o => panic!("read of offset {o:#x}"),
        }
    }
    fn write8(&self, a: usize, v: u8) {
        let mut s = self.0.borrow_mut();
        match a - BASE {
            M_IADR => {}
            M_IFDR => {
                assert!(s.i2cr & CR_IEN == 0, "IFDR written with IEN set");
                s.ifdr = v & 0x3f;
            }
            M_I2CR => s.write_cr(v),
            // IIF and IAL clear on a written 0; the rest is read-only.
            M_I2SR => {
                let w0c = SR_IIF | SR_IAL;
                s.sr &= !w0c | v;
            }
            M_I2DR => s.write_dr(v),
            o => panic!("write of offset {o:#x}"),
        }
    }
}

/// A register file at one address: the first written byte is the pointer.
struct Regs {
    addr: u8,
    regs: [u8; 256],
    ptr: u8,
    first: bool,
}

impl Regs {
    fn new(addr: u8) -> Regs {
        let mut regs = [0; 256];
        for (i, r) in regs.iter_mut().enumerate() {
            *r = i as u8 ^ 0xa5;
        }
        Regs { addr, regs, ptr: 0, first: false }
    }
}

impl I2cDevice for Regs {
    fn acks(&self, addr: u8) -> bool {
        addr == self.addr
    }
    fn start(&mut self, _addr: u8, read: bool) {
        self.first = !read;
    }
    fn write(&mut self, _addr: u8, byte: u8) -> bool {
        if self.first {
            self.ptr = byte;
            self.first = false;
        } else {
            self.regs[self.ptr as usize] = byte;
            self.ptr = self.ptr.wrapping_add(1);
        }
        true
    }
    fn read(&mut self, _addr: u8) -> u8 {
        let v = self.regs[self.ptr as usize];
        self.ptr = self.ptr.wrapping_add(1);
        v
    }
    fn stop(&mut self) {}
}

fn up(m: &Model) -> ImxI2c<'_, Model> {
    let i2c = ImxI2c::with_poll_limit(m, BASE, 64);
    i2c.init(24_000_000, 400_000).unwrap();
    i2c
}

// ------------------------------------------------------------- divider

#[test]
fn divider_table_is_the_sdks() {
    // S:108-112, spot checks of each row.
    assert_eq!((DIVIDERS[0x00], DIVIDERS[0x0f], DIVIDERS[0x1f]), (30, 240, 3840));
    assert_eq!((DIVIDERS[0x20], DIVIDERS[0x2f], DIVIDERS[0x3f]), (22, 128, 2048));
}

#[test]
fn divider_24mhz_exact() {
    // 24 MHz / 240 = 100 kHz exactly (IC 0x0f); / 60 = 400 kHz (IC 0x06).
    assert_eq!(divider(24_000_000, 100_000), Ok(Divider { ic: 0x0f, div: 240 }));
    assert_eq!(divider(24_000_000, 400_000), Ok(Divider { ic: 0x06, div: 60 }));
}

#[test]
fn divider_never_rounds_above_the_rate() {
    // 25 MHz: 250 and 62.5 are not in the table; the next larger dividers
    // are 256 (IC 0x33) and 64 (IC 0x2a), both under the rate.
    let d = divider(25_000_000, 100_000).unwrap();
    assert_eq!(d, Divider { ic: 0x33, div: 256 });
    assert!(d.rate_hz(25_000_000) <= 100_000);
    let d = divider(25_000_000, 400_000).unwrap();
    assert_eq!(d, Divider { ic: 0x2a, div: 64 });
    assert!(d.rate_hz(25_000_000) <= 400_000);
    // A divider in the table twice: the lower IC (32 is at 0x01 and 0x24).
    assert_eq!(divider(3_200_000, 100_000), Ok(Divider { ic: 0x01, div: 32 }));
    // Every rate from a range of root clocks stays at or below the request,
    // and the next smaller divider would exceed it.
    for clk in (8_000_000..=200_000_000).step_by(7_777_777) {
        for speed in [100_000, 400_000] {
            let d = divider(clk, speed).unwrap();
            assert!(d.rate_hz(clk) <= speed, "{clk} {speed}");
            for &x in DIVIDERS.iter().filter(|&&x| x < d.div) {
                assert!(u64::from(x) * u64::from(speed) < u64::from(clk), "{clk} {speed} {x}");
            }
        }
    }
}

#[test]
fn divider_rejects() {
    assert_eq!(divider(0, 100_000), Err(-errno::EINVAL));
    assert_eq!(divider(24_000_000, 0), Err(-errno::EINVAL));
    assert_eq!(divider(24_000_000, 1_000_000), Err(-errno::EINVAL));
    // 3840 is the largest divider: 400 MHz cannot reach 100 kHz.
    assert_eq!(divider(400_000_000, 100_000), Err(-errno::EINVAL));
}

#[test]
fn init_disables_then_programs_then_enables() {
    let m = Model::new();
    let i2c = ImxI2c::new(&m, BASE);
    assert_eq!(i2c.init(24_000_000, 100_000), Ok(Divider { ic: 0x0f, div: 240 }));
    assert_eq!(m.ifdr(), 0x0f);
    assert_eq!(m.i2cr(), CR_IEN);
}

// ----------------------------------------------------------- transfers

#[test]
fn write_message() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    i2c.write(0x50, &[0x10, 0xaa, 0xbb]).unwrap();
    assert_eq!(
        m.events(),
        [
            Ev::Start { addr: 0x50, read: false, restart: false },
            Ev::Write(0x10),
            Ev::Write(0xaa),
            Ev::Write(0xbb),
            Ev::Stop
        ]
    );
    assert_eq!(m.i2cr(), CR_IEN);
}

#[test]
fn repeated_start_read() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    i2c.write(0x50, &[0x20, 0x11, 0x22, 0x33]).unwrap();
    let mut buf = [0u8; 3];
    i2c.write_read(0x50, &[0x20], &mut buf).unwrap();
    assert_eq!(buf, [0x11, 0x22, 0x33]);
    let ev = m.events();
    assert_eq!(
        ev[6..],
        [
            Ev::Start { addr: 0x50, read: false, restart: false },
            Ev::Write(0x20),
            Ev::Start { addr: 0x50, read: true, restart: true },
            Ev::Read(0x11, true),
            Ev::Read(0x22, true),
            Ev::Read(0x33, false),
            Ev::Stop
        ]
    );
}

#[test]
fn one_byte_read_is_nacked() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    let mut b = [0u8; 1];
    i2c.write_read(0x50, &[0x07], &mut b).unwrap();
    assert_eq!(b, [0x07 ^ 0xa5]);
    assert_eq!(m.events()[3..], [Ev::Read(0x07 ^ 0xa5, false), Ev::Stop]);
    // A plain read too.
    let mut b = [0u8; 2];
    i2c.read(0x50, &mut b).unwrap();
    assert_eq!(b, [0x08 ^ 0xa5, 0x09 ^ 0xa5]);
}

#[test]
fn address_nack_is_enodev_and_stops() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    assert_eq!(i2c.write(0x51, &[0x00]), Err(-errno::ENODEV));
    assert_eq!(m.events(), [Ev::Nack(0x51), Ev::Stop]);
    let mut b = [0u8; 1];
    assert_eq!(i2c.write_read(0x51, &[0], &mut b), Err(-errno::ENODEV));
    // The bus is usable afterwards.
    i2c.write(0x50, &[0x00]).unwrap();
    assert_eq!(m.i2cr(), CR_IEN);
}

#[test]
fn data_nack_is_eio() {
    struct NackData;
    impl I2cDevice for NackData {
        fn acks(&self, a: u8) -> bool {
            a == 0x22
        }
        fn start(&mut self, _: u8, _: bool) {}
        fn write(&mut self, _: u8, _: u8) -> bool {
            false
        }
        fn read(&mut self, _: u8) -> u8 {
            0
        }
        fn stop(&mut self) {}
    }
    let m = Model::with(Box::new(NackData));
    let i2c = up(&m);
    assert_eq!(i2c.write(0x22, &[1, 2]), Err(-errno::EIO));
    assert_eq!(m.events(), [Ev::Start { addr: 0x22, read: false, restart: false }, Ev::Write(1), Ev::Stop]);
}

#[test]
fn arbitration_loss_is_eagain_and_resets_the_block() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    m.faults().arb_loss_on_address = true;
    assert_eq!(i2c.write(0x50, &[0x00]), Err(-errno::EAGAIN));
    assert_eq!(m.events(), [Ev::ArbLost]);
    // IAL cleared by the reset, the block enabled and idle again.
    assert_eq!(m.i2cr(), CR_IEN);
    assert_eq!(m.0.borrow().sr & (SR_IAL | SR_IIF | SR_IBB), 0);
    i2c.write(0x50, &[0x00]).unwrap();
}

#[test]
fn timeout_is_etimedout() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    m.faults().hold_scl = true;
    assert_eq!(i2c.write(0x50, &[0x00]), Err(-errno::ETIMEDOUT));
    // The STOP was tried and the block reset.
    assert_eq!(m.events(), [Ev::Stop]);
    assert_eq!(m.i2cr(), CR_IEN);
    m.faults().hold_scl = false;
    i2c.write(0x50, &[0x00]).unwrap();
}

#[test]
fn busy_bus_is_ebusy_and_recovery() {
    let m = Model::with(Box::new(Regs::new(0x50)));
    let i2c = up(&m);
    m.faults().sda_stuck = true;
    m.0.borrow_mut().sr |= SR_IBB;
    assert_eq!(i2c.write(0x50, &[0x00]), Err(-errno::EBUSY));
    assert!(m.events().is_empty());
    // SDA held: the block reset does not free the bus.
    assert_eq!(i2c.recover(), Err(-errno::EBUSY));
    // Released (the caller pulsed SCL): the reset clears the state.
    m.faults().sda_stuck = false;
    assert_eq!(i2c.recover(), Ok(()));
    i2c.write(0x50, &[0x00]).unwrap();
}

#[test]
fn ten_bit_address_is_rejected() {
    let m = Model::new();
    let i2c = up(&m);
    assert_eq!(i2c.write(0x80, &[]), Err(-errno::EINVAL));
    assert!(m.events().is_empty());
}

// ------------------------------------------------ ip::adv7535 over it

struct Os;

impl Env for Os {
    fn busy_wait_us(&self, _: u32) {}
    fn sleep_ms(&self, _: u32) {}
    fn log_str(&self, _: Level, _: &str) {}
    fn i2c_write(&self, _: u32, _: &[u8]) -> Result<(), i32> {
        panic!("the OS bus is not used")
    }
    fn i2c_write_read(&self, _: u32, _: &[u8], _: &mut [u8]) -> Result<(), i32> {
        panic!("the OS bus is not used")
    }
    fn gpio_set(&self, _: u32, _: bool) -> Result<(), i32> {
        Ok(())
    }
}

#[test]
fn adv7535_addresses_match_the_evk_devicetree() {
    assert_eq!(adv7535_addr(adv7535::BUS_MAIN), Ok(0x3d));
    // adi,addr-cec = <0x3b> (NXP imx8mn-evk.dtsi:284)
    assert_eq!(adv7535_addr(adv7535::BUS_DSI_CEC), Ok(0x3b));
    assert_eq!(adv7535_addr(adv7535::BUS_EDID), Ok(0x3f));
    assert_eq!(adv7535_addr(adv7535::BUS_PACKET), Ok(0x38));
    assert_eq!(adv7535_addr(4), Err(-errno::EINVAL));
}

#[test]
fn adv7535_bridge_init_over_imx_i2c() {
    let adv = Adv7535Handle::new(Adv7535Config::default());
    let m = Model::with(Box::new(adv.clone()));
    let bus = Adv7535Bus { i2c: up(&m), os: &Os };
    let found = Bridge::new(&bus).init(&adv7535::Config::as_wired(4)).unwrap();
    assert_eq!(found.revision, 0x14);
    let ev = m.events();
    // The revision first: pointer 0x00 written, a repeated START, one byte
    // read and NACKed, STOP.
    assert_eq!(
        ev[..6],
        [
            Ev::Start { addr: 0x3d, read: false, restart: false },
            Ev::Write(0x00),
            Ev::Start { addr: 0x3d, read: true, restart: true },
            Ev::Read(0x14, false),
            Ev::Stop,
            Ev::Start { addr: 0x3d, read: false, restart: false },
        ]
    );
    // The secondary addresses reached the chip, and the CEC-map patch went
    // to 0x3b, where 0xe1 = 0x76 moved the map.
    assert_eq!((adv.reg(0x43), adv.reg(0x45), adv.reg(0xe1)), (0x7e, 0x70, 0x76));
    assert_eq!(adv.cec(0x15), 0xd0);
    assert!(ev.contains(&Ev::Start { addr: 0x3b, read: false, restart: false }));
    assert!(!ev.contains(&Ev::Start { addr: 0x3c, read: false, restart: false }));
    // Nothing was left NACKed and the bus ended idle.
    assert!(!ev.iter().any(|e| matches!(e, Ev::Nack(_) | Ev::ArbLost)));
    assert_eq!(m.i2cr(), CR_IEN);
}

#[test]
fn adv7535_absent_is_an_init_error() {
    let adv = Adv7535Handle::new(Adv7535Config { in_reset: true, ..Adv7535Config::default() });
    let m = Model::with(Box::new(adv));
    let bus = Adv7535Bus { i2c: up(&m), os: &Os };
    assert_eq!(Bridge::new(&bus).init(&adv7535::Config::new(4)).map(|f| f.revision), Err(-errno::EIO));
    assert_eq!(m.events(), [Ev::Nack(0x3d), Ev::Stop]);
}
