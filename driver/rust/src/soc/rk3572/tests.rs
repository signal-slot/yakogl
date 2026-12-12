// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The RK3572 GPU power and clock sequence over a model of the PMU, the
//! CRU, SYS_GRF, the QoS block and the BL31's SCMI channel. The pinned
//! sequences are every write the code makes and every SMC, in order.

use super::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ev {
    W(usize, u32),
    Smc(u32),
    Delay(u32),
}
use Ev::{Delay, Smc, W};

const P: usize = PMU_BASE;
const G: usize = SYS_GRF_BASE;
const S: usize = SCMI_SHMEM_BASE;
const GATE84: usize = CRU_BASE + 0x950;
const PWR: usize = P + 0x214;
const REQ: usize = P + 0x114;
const ACK: usize = P + 0x124;
const IDLE: usize = P + 0x134;
const UNGATE: usize = P + 0x154;
const MEM_STATUS: usize = P + 0x264;
const CHAIN: usize = P + 0x254;
const MEM_PWR: usize = P + 0x304;
const REPAIR: usize = P + 0x570;
const FW: usize = G + 0x140;

/// The SoC's blocks and the BL31's SCMI clock server. Writes by the code
/// under test are logged; the model's own reactions are not.
#[derive(Default)]
pub(crate) struct Soc {
    regs: RefCell<BTreeMap<usize, u32>>,
    log: RefCell<Vec<Ev>>,
    /// The repair status never follows the power write.
    pub(crate) power_stuck: bool,
    /// The firmware shift status never reads ready.
    pub(crate) fw_never: bool,
    /// The SCMI message id answered with DENIED.
    pub(crate) deny: Option<u8>,
    /// What CLOCK_RATE_GET answers instead of the rate set.
    pub(crate) rate_reply: Option<u64>,
    /// x0 of the SMC.
    pub(crate) smc_x0: u64,
    /// The firmware leaves the channel busy.
    leave_busy: bool,
    /// The reply's length word, instead of the real one.
    bad_len: Option<u32>,
    /// The reply's header, instead of the echo.
    bad_echo: Option<u32>,
    pub(crate) rate: Cell<u64>,
    pub(crate) enabled: Cell<bool>,
}

impl Soc {
    /// PD_GPU off, idle requested and acknowledged, its memory off; the
    /// GPU gates closed (with other bits of CLKGATE_CON(84) set beside
    /// them); the SCMI channel free; the QoS words at values the restore
    /// must not touch.
    pub(crate) fn cold() -> Soc {
        let s = Soc::default();
        for (a, v) in [
            (PWR, 0x0000_0004),
            (REQ, 0x0000_0008),
            (ACK, 0x0000_0008),
            (IDLE, 0x0000_0008),
            (MEM_STATUS, 0x0000_0004),
            (CHAIN, 0x0000_0004),
            (REPAIR, 0x0000_4000),
            (FW, 0),
            (GATE84, 0x0000_01ea),
            (S + smt::CHANNEL_STATUS, smt::STATUS_FREE),
        ] {
            s.set(a, v);
        }
        s
    }

    pub(crate) fn get(&self, a: usize) -> u32 {
        *self.regs.borrow().get(&a).unwrap_or(&0)
    }

    pub(crate) fn set(&self, a: usize, v: u32) {
        self.regs.borrow_mut().insert(a, v);
    }

    fn bit(&self, a: usize, bit: u32, on: bool) {
        let v = self.get(a);
        self.set(a, if on { v | bit } else { v & !bit });
    }

    pub(crate) fn take(&self) -> Vec<Ev> {
        std::mem::take(&mut *self.log.borrow_mut())
    }

    fn delay(&self) -> impl FnMut(u32) + '_ {
        |us| self.log.borrow_mut().push(Delay(us))
    }

    /// The BL31: one SCMI clock command from the channel, answered in it.
    pub(crate) fn smc(&self, fid: u32) -> u64 {
        self.log.borrow_mut().push(Smc(fid));
        if self.smc_x0 != 0 {
            return self.smc_x0;
        }
        let hdr = self.get(S + smt::HEADER);
        let arg = |i: usize| self.get(S + smt::HEADER + 4 * (1 + i));
        let (proto, msg) = ((hdr >> 10) & 0xff, (hdr & 0xff) as u8);
        assert_eq!(proto, scmi::PROTO_CLOCK as u32);
        let mut reply = vec![self.bad_echo.unwrap_or(hdr)];
        if self.deny == Some(msg) {
            reply.push(scmi::STATUS_DENIED as u32);
        } else {
            match msg {
                scmi::CLOCK_RATE_SET => {
                    assert_eq!((arg(0), arg(1)), (0, SCMI_CLK_GPU));
                    self.rate.set(arg(2) as u64 | (arg(3) as u64) << 32);
                    reply.push(0);
                }
                scmi::CLOCK_CONFIG_SET => {
                    assert_eq!(arg(0), SCMI_CLK_GPU);
                    self.enabled.set(arg(1) & 1 != 0);
                    reply.push(0);
                }
                scmi::CLOCK_RATE_GET => {
                    assert_eq!(arg(0), SCMI_CLK_GPU);
                    let r = self.rate_reply.unwrap_or(self.rate.get());
                    reply.extend([0, r as u32, (r >> 32) as u32]);
                }
                m => panic!("message {m:#x}"),
            }
        }
        for (i, w) in reply.iter().enumerate() {
            self.set(S + smt::HEADER + 4 * i, *w);
        }
        self.set(S + smt::LENGTH, self.bad_len.unwrap_or(4 * reply.len() as u32));
        if !self.leave_busy {
            self.set(S + smt::CHANNEL_STATUS, smt::STATUS_FREE);
        }
        0
    }
}

impl Mmio for Soc {
    fn read32(&self, a: usize) -> u32 {
        self.get(a)
    }

    fn write32(&self, a: usize, v: u32) {
        self.log.borrow_mut().push(W(a, v));
        if [GATE84, PWR, REQ, UNGATE, MEM_PWR].contains(&a) {
            let mask = v >> 16;
            self.set(a, (self.get(a) & !mask) | (v & mask));
        } else {
            self.set(a, v);
        }
        let powered = self.get(REPAIR) & (1 << 15) != 0;
        match a {
            PWR => {
                let on = self.get(PWR) & 4 == 0;
                if !self.power_stuck {
                    self.bit(REPAIR, 1 << 15, on);
                }
                self.bit(CHAIN, 4, !on);
                if !on {
                    self.bit(MEM_STATUS, 4, true);
                }
            }
            REQ => {
                let req = self.get(REQ) & 8 != 0;
                self.bit(ACK, 8, req);
                self.bit(IDLE, 8, req);
                self.bit(FW, 1 << 29, powered && !req && !self.fw_never);
            }
            MEM_PWR => self.bit(MEM_STATUS, 4, self.get(MEM_PWR) & 4 != 0),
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

fn client(s: &Soc) -> scmi::Client<SmcShmem<'_, Soc, impl FnMut(u32) -> u64 + '_>> {
    scmi::Client::new(SmcShmem::new(s, S, move |fid| s.smc(fid)))
}

/// The writes and the SMC of one SCMI clock command with `token`.
fn scmi_msg(msg: u8, token: u16, payload: &[u32]) -> Vec<Ev> {
    let mut v = vec![W(S + smt::FLAGS, 0), W(S + smt::LENGTH, 4 + 4 * payload.len() as u32)];
    v.push(W(S + smt::HEADER, scmi::header(scmi::PROTO_CLOCK, msg, token)));
    for (i, w) in payload.iter().enumerate() {
        v.push(W(S + smt::HEADER + 4 * (1 + i), *w));
    }
    v.push(W(S + smt::CHANNEL_STATUS, 0));
    v.push(Smc(SCMI_SMC_ID));
    v
}

/// The clock part of a power-on: rate set, enable, rate get.
pub(crate) fn clock_on_msgs(first_token: u16) -> Vec<Ev> {
    let mut v = scmi_msg(scmi::CLOCK_RATE_SET, first_token, &[0, 462, 300_000_000, 0]);
    v.extend(scmi_msg(scmi::CLOCK_CONFIG_SET, first_token + 1, &[462, 1]));
    v.extend(scmi_msg(scmi::CLOCK_RATE_GET, first_token + 2, &[462]));
    v
}

#[test]
fn the_register_map_is_the_cited_one() {
    assert_eq!(clkgate_con(84), 0x950);
    assert_eq!(clksel_con(202), 0x628);
    assert_eq!(clksel_con(203), 0x62c);
    // The live tree's GPU clocks (pre-study 1.2): SCMI 0x1ce, CRU 0x1cf,
    // 0x1d0, 0x1ce.
    assert_eq!(SCMI_CLK_GPU, 0x1ce);
    assert_eq!(gpu_clk::CLK_GPU, 0x1ce);
    assert_eq!(gpu_clk::CLK_GPU_COREGROUP, 0x1cf);
    assert_eq!(gpu_clk::CLK_GPU_STACKS, 0x1d0);
    assert_eq!(gpu_clk::PCLK_GPU_ROOT, 0x1d1);
    assert_eq!(gpu_clk::GATES.map(|g| (g.con, g.bit)), [(84, 1), (84, 3), (84, 5), (84, 6), (84, 7)]);
    assert_eq!(pd_gpu::ID, 1);
    assert_eq!(
        [PWR, REQ, ACK, IDLE, UNGATE, MEM_STATUS, CHAIN, MEM_PWR, REPAIR, FW],
        [
            0x2655_0214,
            0x2655_0114,
            0x2655_0124,
            0x2655_0134,
            0x2655_0154,
            0x2655_0264,
            0x2655_0254,
            0x2655_0304,
            0x2655_0570,
            0x2601_0140
        ]
    );
    assert!(GPU_OPP.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(GPU_OPP[0], (DEFAULT_RATE_HZ, 712_500));
}

/// The power-on from the state the boot leaves, pinned: PMU ungate, power,
/// idle release, ungate off; the five CRU gates; the three SCMI messages.
#[test]
fn power_on_from_cold_is_pinned() {
    let s = Soc::cold();
    let up = gpu_up(&s, &Bases::PHYS, &mut client(&s), None, &mut s.delay()).unwrap();
    let mut want = vec![
        W(UNGATE, 0x0008_0008),
        W(PWR, 0x0004_0000),
        W(REQ, 0x0008_0000),
        W(UNGATE, 0x0008_0000),
        W(GATE84, 0x0002_0000),
        W(GATE84, 0x0008_0000),
        W(GATE84, 0x0020_0000),
        W(GATE84, 0x0040_0000),
        W(GATE84, 0x0080_0000),
    ];
    want.extend(clock_on_msgs(0));
    assert_eq!(s.take(), want);

    assert!(!up.pd_before.powered());
    assert_eq!(up.pd, PdSwitch::default());
    assert_eq!(up.opened, 0xea);
    assert_eq!(up.cru_before.gate84, 0x1ea);
    assert_eq!(up.cru_after.gate84, 0x100); // the gate beside them untouched
    assert_eq!(up.clock, GpuClock { asked_hz: 300_000_000, rate_hz: 300_000_000 });
    assert!((s.rate.get(), s.enabled.get()) == (300_000_000, true));
    let now = PdGpuRegs::read(&s, &Bases::PHYS);
    assert!(now.usable());
    assert_eq!(now.ungate & 8, 0);
    assert_eq!(now.fw_status & (1 << 29), 1 << 29);
}

/// The power-off pinned, and the next power-on writing back the QoS words
/// it saved: five QoS words in Linux's order, then the shaping word, after
/// the firmware shift and before the PMU ungate goes off.
#[test]
fn power_off_saves_the_qos_and_the_next_power_on_restores_it() {
    let s = Soc::cold();
    let b = Bases::PHYS;
    let mut c = client(&s);
    gpu_up(&s, &b, &mut c, None, &mut s.delay()).unwrap();
    let q = [0x8000_0101, 3, 0x12d, 0x40, 0x5];
    for (o, v) in QOS_WORDS.iter().zip(q) {
        s.set(QOS_GPU_BASE + o, v);
    }
    s.set(SHAPING_GPU_BASE, 0x77);
    s.take();

    let off = gpu_down(&s, &b, &mut c, &mut s.delay()).unwrap();
    let mut want = scmi_msg(scmi::CLOCK_CONFIG_SET, 3, &[462, 0]);
    want.extend([W(UNGATE, 0x0008_0008), W(REQ, 0x0008_0008), W(PWR, 0x0004_0004), W(UNGATE, 0x0008_0000)]);
    assert_eq!(s.take(), want);
    let saved = off.saved.unwrap();
    assert_eq!(saved, QosSave { words: q, shaping: 0x77 });
    assert!(!s.enabled.get());
    assert!(!PdGpuRegs::read(&s, &b).powered());

    // The domain lost the words; the next power-on writes them back.
    for o in QOS_WORDS {
        s.set(QOS_GPU_BASE + o, 0);
    }
    s.set(SHAPING_GPU_BASE, 0);
    let up = gpu_up(&s, &b, &mut c, Some(&saved), &mut s.delay()).unwrap();
    let mut want = vec![W(UNGATE, 0x0008_0008), W(PWR, 0x0004_0000), W(REQ, 0x0008_0000)];
    want.extend(QOS_WORDS.iter().zip(q).map(|(o, v)| W(QOS_GPU_BASE + o, v)));
    want.extend([W(SHAPING_GPU_BASE, 0x77), W(UNGATE, 0x0008_0000)]);
    want.extend(clock_on_msgs(4));
    assert_eq!(s.take(), want);
    assert_eq!(up.opened, 0, "the gates were left open");
}

/// A domain whose memory reads on while the domain is off gets Linux's
/// memory reset between the power write and the power wait.
#[test]
fn power_on_with_the_memory_on_runs_the_memory_reset() {
    let s = Soc::cold();
    s.set(MEM_STATUS, 0);
    let on = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap();
    assert!(on.mem_reset);
    assert_eq!(
        s.take(),
        vec![
            W(UNGATE, 0x0008_0008),
            W(PWR, 0x0004_0000),
            Delay(60),
            W(MEM_PWR, 0x0004_0004),
            W(MEM_PWR, 0x0004_0000),
            W(REQ, 0x0008_0000),
            W(UNGATE, 0x0008_0000),
        ]
    );
}

#[test]
fn a_usable_domain_is_not_written() {
    let s = Soc::cold();
    pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap();
    s.take();
    let on = pd_gpu_on(&s, &Bases::PHYS, Some(&QosSave::default()), &mut s.delay()).unwrap();
    assert!(on.was_there);
    assert!(s.take().is_empty());
}

/// Powered with its idle request still set: the request is released, the
/// memory is not reset even though it reads on.
#[test]
fn a_powered_domain_still_idle_is_released_without_a_memory_reset() {
    let s = Soc::cold();
    s.set(PWR, 0);
    s.set(REPAIR, 1 << 15);
    s.set(MEM_STATUS, 0);
    let on = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap();
    assert!(!on.mem_reset && !on.was_there);
    assert_eq!(
        s.take(),
        vec![W(UNGATE, 0x0008_0008), W(PWR, 0x0004_0000), W(REQ, 0x0008_0000), W(UNGATE, 0x0008_0000)]
    );
}

#[test]
fn an_off_domain_is_not_written_on_power_off() {
    let s = Soc::cold();
    let off = pd_gpu_off(&s, &Bases::PHYS, &mut s.delay()).unwrap();
    assert!(off.was_there && off.saved.is_none());
    assert!(s.take().is_empty());
}

#[test]
fn a_power_that_never_comes_is_a_timeout_after_linuxs_bound() {
    let s = Soc { power_stuck: true, ..Soc::cold() };
    let e = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap_err();
    assert_eq!(e, PdError { why: PdRefusal::PowerTimeout, read: 0x4000 });
    let log = s.take();
    assert_eq!(log.iter().filter(|e| **e == Delay(1)).count(), pmu::WAIT_US as usize + 1);
    // nothing after the power write: no idle release, the ungate left on
    assert_eq!(log.iter().filter(|e| matches!(e, W(..))).count(), 2);
}

#[test]
fn a_firmware_shift_that_never_comes_stops_before_the_qos() {
    let s = Soc { fw_never: true, ..Soc::cold() };
    let e = pd_gpu_on(&s, &Bases::PHYS, Some(&QosSave::default()), &mut s.delay()).unwrap_err();
    assert_eq!(e.why, PdRefusal::FwShiftTimeout);
    let w: Vec<Ev> = s.take().into_iter().filter(|e| matches!(e, W(..))).collect();
    assert_eq!(w, vec![W(UNGATE, 0x0008_0008), W(PWR, 0x0004_0000), W(REQ, 0x0008_0000)]);
}

#[test]
fn a_denied_enable_stops_the_clock_after_the_rate() {
    let s = Soc { deny: Some(scmi::CLOCK_CONFIG_SET), ..Soc::cold() };
    let e = gpu_up(&s, &Bases::PHYS, &mut client(&s), None, &mut s.delay()).unwrap_err();
    assert_eq!(e, UpError::Clock(ClockError::Scmi(ClockStep::Enable, scmi::Error::Status(scmi::STATUS_DENIED))));
    assert_eq!(s.log.borrow().iter().filter(|e| matches!(e, Smc(_))).count(), 2, "no rate read after it");
}

#[test]
fn only_the_measured_rate_is_accepted() {
    assert_eq!(MEASURED_RATE_HZ, Some(DEFAULT_RATE_HZ), "the board's answer to the rate asked for");
    // 786431952 Hz is what the BL31 held at hand-over on the board
    for (got, ok) in [
        (0, false),
        (1, false),
        (250_000_000, false),
        (300_000_000, true),
        (786_431_952, false),
        (1_050_000_001, false),
    ] {
        assert_eq!(rate_accepted(got), ok, "{got}");
        let s = Soc { rate_reply: Some(got), ..Soc::cold() };
        let r = gpu_clock_on(&mut client(&s), DEFAULT_RATE_HZ);
        if ok {
            assert_eq!(r.unwrap().rate_hz, got);
        } else {
            assert_eq!(r.unwrap_err(), ClockError::Rate(got));
        }
    }
}

#[test]
fn the_smc_channel_refuses_what_it_cannot_trust() {
    let rate_set = |s: &Soc| gpu_clock_on(&mut client(s), DEFAULT_RATE_HZ).unwrap_err();
    let tr = |code| ClockError::Scmi(ClockStep::RateSet, scmi::Error::Transport(code));

    // a channel still busy: nothing written, no SMC
    let s = Soc::cold();
    s.set(S + smt::CHANNEL_STATUS, 0);
    assert_eq!(rate_set(&s), tr(smt::ERR_BUSY));
    assert!(s.take().is_empty());

    // SMCCC NOT_SUPPORTED in x0
    let s = Soc { smc_x0: u64::MAX, ..Soc::cold() };
    assert_eq!(rate_set(&s), tr(smt::ERR_SMC));

    // the firmware returned without freeing the channel
    let s = Soc { leave_busy: true, ..Soc::cold() };
    assert_eq!(rate_set(&s), tr(smt::ERR_NOT_FREED));

    // the firmware flagged a channel error
    let s = Soc::cold();
    let mut t = SmcShmem::new(&s, S, |fid| {
        let x0 = s.smc(fid);
        s.set(S + smt::CHANNEL_STATUS, smt::STATUS_FREE | smt::STATUS_ERROR);
        x0
    });
    let mut tx = [0u8; 8];
    tx[..4].copy_from_slice(&scmi::header(scmi::PROTO_CLOCK, scmi::CLOCK_RATE_GET, 0).to_le_bytes());
    tx[4..].copy_from_slice(&SCMI_CLK_GPU.to_le_bytes());
    assert_eq!(t.transfer(&tx, &mut [0; 128]), Err(smt::ERR_CHANNEL));

    // a reply longer than the channel
    let s = Soc { bad_len: Some(0x200), ..Soc::cold() };
    assert_eq!(rate_set(&s), tr(smt::ERR_LENGTH));

    // a reply that answers another command
    let s = Soc { bad_echo: Some(0xdead), ..Soc::cold() };
    assert_eq!(rate_set(&s), ClockError::Scmi(ClockStep::RateSet, scmi::Error::Malformed));
}

#[test]
fn the_cru_words_decode() {
    let c = GpuCru { sel202: (1 << 5) | 4, sel203: 0, gate84: 0 };
    assert_eq!((c.src_mux(), c.src_div()), (1, 5));
}

#[test]
fn a_gate_that_stays_gated_is_named() {
    struct Stuck(Soc);
    impl Mmio for Stuck {
        fn read32(&self, a: usize) -> u32 {
            self.0.read32(a)
        }
        fn write32(&self, a: usize, v: u32) {
            if a != GATE84 {
                self.0.write32(a, v);
            }
        }
        fn read8(&self, _: usize) -> u8 {
            unreachable!()
        }
        fn write8(&self, _: usize, _: u8) {
            unreachable!()
        }
    }
    let s = Stuck(Soc::cold());
    assert_eq!(gpu_gates_open(&s, CRU_BASE), Err((gpu_clk::SRC, 0x1ea)));
}
