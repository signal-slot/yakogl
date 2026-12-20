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

// ---- The steps of docs/notes/rk3572-gpu-power.md not pinned above ----

/// A [`Soc`] seen through a fault: reads of one word pinned, writes to some
/// words (or the n-th write to one) dropped.
struct Faulty<'a> {
    soc: &'a Soc,
    pin: Option<(usize, u32)>,
    deaf: Vec<usize>,
    /// Drop the n-th (1-based) write to the address.
    drop_nth: Option<(usize, usize)>,
    seen: Cell<usize>,
}

impl<'a> Faulty<'a> {
    fn new(soc: &'a Soc) -> Self {
        Faulty { soc, pin: None, deaf: vec![], drop_nth: None, seen: Cell::new(0) }
    }
}

impl Mmio for Faulty<'_> {
    fn read32(&self, a: usize) -> u32 {
        match self.pin {
            Some((p, v)) if p == a => v,
            _ => self.soc.read32(a),
        }
    }
    fn write32(&self, a: usize, v: u32) {
        if let Some((d, n)) = self.drop_nth {
            if d == a {
                self.seen.set(self.seen.get() + 1);
                if self.seen.get() == n {
                    self.soc.log.borrow_mut().push(W(a, v));
                    return;
                }
            }
        }
        if self.deaf.contains(&a) {
            self.soc.log.borrow_mut().push(W(a, v));
            return;
        }
        self.soc.write32(a, v)
    }
    fn read8(&self, _: usize) -> u8 {
        unreachable!()
    }
    fn write8(&self, _: usize, _: u8) {
        unreachable!()
    }
}

fn writes(s: &Soc) -> Vec<Ev> {
    s.take().into_iter().filter(|e| matches!(e, W(..))).collect()
}

/// Powered, out of idle, memory on: PD_GPU as under Linux with the GPU on.
fn warm() -> Soc {
    let s = Soc::cold();
    for (a, v) in [(PWR, 0), (REQ, 0), (ACK, 0), (IDLE, 0), (MEM_STATUS, 0), (CHAIN, 0), (REPAIR, 1 << 15)] {
        s.set(a, v);
    }
    s.set(FW, 1 << 29);
    s
}

/// Note, "The register map": the blocks, the SCMI channel, PD_GPU's row.
#[test]
fn the_notes_register_map_addresses() {
    assert_eq!(
        [CRU_BASE, PMU_BASE, SYS_GRF_BASE, QOS_GPU_BASE, SHAPING_GPU_BASE, GPU_PVTPLL_BASE, GPU_GRF_BASE],
        [0x2609_0000, 0x2655_0000, 0x2601_0000, 0x2780_5000, 0x2780_5088, 0x2611_0000, 0x2601_e000]
    );
    assert_eq!((SCMI_SMC_ID, SCMI_SHMEM_BASE, SCMI_SHMEM_SIZE), (0x8200_0010, 0x4010_f000, 0x100));
    assert_eq!(scmi::PROTO_CLOCK, 0x14);
    assert_eq!([smt::CHANNEL_STATUS, smt::FLAGS, smt::LENGTH, smt::HEADER], [0x04, 0x10, 0x14, 0x18]);
    assert_eq!(
        [
            pmu::REQ,
            pmu::ACK,
            pmu::IDLE,
            pmu::GRF_FW_STATUS,
            pmu::CLK_UNGATE,
            pmu::PWR,
            pmu::VD,
            pmu::STATUS,
            pmu::CHAIN_STATUS,
            pmu::MEM_STATUS,
            pmu::MEM_PWR,
            pmu::REPAIR_STATUS
        ],
        [0x110, 0x120, 0x130, 0x140, 0x150, 0x210, 0x220, 0x230, 0x250, 0x260, 0x300, 0x570]
    );
    // PD_GPU's row: word +4, bit 2 power/memory/chain, bit 15 repair, bit 3
    // idle, ungate and request, firmware shift bit 29.
    assert_eq!(pd_gpu::WORD, 4);
    assert_eq!((pd_gpu::PWR_BIT, pd_gpu::MEM_BIT), (1 << 2, 1 << 2));
    assert_eq!(pd_gpu::REPAIR_BIT, 1 << 15);
    assert_eq!((pd_gpu::REQ_BIT, pd_gpu::IDLE_BIT, pd_gpu::UNGATE_BIT), (8, 8, 8));
    assert_eq!(pd_gpu::FW_BIT, 1 << 29);
    assert_eq!(QOS_WORDS, [0x08, 0x0c, 0x10, 0x14, 0x18]);
    assert_eq!(pmu::WAIT_US, 10_000, "Linux's 10 ms bound");
    assert_eq!(pmu::MEM_SETTLE_US, 60);
    // CRU: CLKSEL_CON 0x300 + 4x, CLKGATE_CON 0x800 + 4x; the GPU's mux and
    // dividers.
    assert_eq!((clkgate_con(0), clksel_con(0)), (0x800, 0x300));
    assert_eq!((gpu_clk::SEL_CON, gpu_clk::STACKS_SEL_CON, gpu_clk::GATE_CON), (202, 203, 84));
    assert_eq!((gpu_clk::SRC_MUX_MASK, gpu_clk::SRC_DIV_MASK), (0xe0, 0x1f));
    assert_eq!((gpu_clk::COREGROUP_DIV_MASK, gpu_clk::STACKS_DIV_MASK), (0x1f << 9, 0x1f));
    assert_eq!(gpu_clk::PCLK_MUX_MASK, 0x3 << 5);
    assert_eq!(gpu_clk::CLK_GPU_SRC, 461);
    // OPP: 300 MHz at 712500 uV ... 1000 MHz 825000, 1050 MHz 850000.
    assert_eq!(
        GPU_OPP[GPU_OPP.len() - 3..],
        [(900_000_000, 712_500), (1_000_000_000, 825_000), (1_050_000_000, 850_000)]
    );
}

/// Note, "The words under the factory Linux": PD_GPU's polarity as read.
#[test]
fn the_boards_off_and_on_words_decode_as_the_note_says() {
    let b = Bases::PHYS;
    // Off (GPU runtime-suspended under Linux): switch, memory, chain bit 2 =
    // 1; idle requested; repair bit 15 clear.
    let off = Soc::default();
    for (a, v) in [
        (PWR, 6),
        (MEM_STATUS, 6),
        (CHAIN, 6),
        (REQ, 0xc),
        (ACK, 0x0002_000c),
        (IDLE, 0xc),
        (REPAIR, 0x3c2f),
        (UNGATE, 0),
        (FW, 0x77e0_01d3),
    ] {
        off.set(a, v);
    }
    let r = PdGpuRegs::read(&off, &b);
    assert!(!r.powered() && !r.usable());
    // Bit 29 of the firmware word reads 1 with the domain off too.
    assert_eq!(r.fw_status & (1 << 29), 1 << 29);
    // On: switch 1 bit clear, bit 15 set, idle bit 3 clear.
    let on = Soc::default();
    for (a, v) in [
        (PWR, 2),
        (MEM_STATUS, 2),
        (CHAIN, 2),
        (REQ, 4),
        (ACK, 0x0002_0004),
        (IDLE, 4),
        (REPAIR, 0xbc2f),
        (UNGATE, 0),
        (FW, 0x77e0_01d3),
    ] {
        on.set(a, v);
    }
    let r = PdGpuRegs::read(&on, &b);
    assert!(r.powered() && r.usable());
    // The U-Boot hand-over: off, REQ 0, ACK 0x2000c, IDLE 0xc: the idle bit
    // alone makes it unusable once powered.
    let ho = Soc::default();
    ho.set(REPAIR, 0xbfff);
    ho.set(ACK, 0x0002_000c);
    assert!(PdGpuRegs::read(&ho, &b).powered() && !PdGpuRegs::read(&ho, &b).usable());
    // Each of request, acknowledge, idle state alone blocks `usable`.
    for a in [REQ, ACK, IDLE] {
        let s = warm();
        s.set(a, 8);
        assert!(!PdGpuRegs::read(&s, &b).usable(), "{a:#x}");
    }
}

/// Steps 1-3 and 6: the order is ungate, power write, idle release; the
/// first write is never the power write, and the request is a hiword write
/// of bit 3 alone.
#[test]
fn power_on_orders_ungate_before_power_and_power_before_idle() {
    let s = Soc::cold();
    pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap();
    let w = writes(&s);
    let at = |ev: Ev| w.iter().position(|e| *e == ev).unwrap();
    assert!(at(W(UNGATE, 0x0008_0008)) < at(W(PWR, 0x0004_0000)));
    assert!(at(W(PWR, 0x0004_0000)) < at(W(REQ, 0x0008_0000)));
    assert!(at(W(REQ, 0x0008_0000)) < at(W(UNGATE, 0x0008_0000)));
    // PMU words write only their own bit (write-enable twin in 31:16).
    for e in &w {
        let W(_, v) = e else { unreachable!() };
        assert!((v >> 16).count_ones() == 1 && (v & 0xffff) & !(v >> 16) == 0, "{e:?}");
    }
}

/// Step 2 and 4: the memory read is taken before the power write; a memory
/// that reads off gets no reset, one that reads on does, and the reset's
/// waits come before the repair wait (a repair that never comes is reported
/// after the memory pulse).
#[test]
fn the_memory_read_decides_the_reset_before_the_power_write() {
    let s = Soc::cold();
    assert!(!pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap().mem_reset);
    assert!(s.take().iter().all(|e| !matches!(e, W(MEM_PWR, _) | Delay(60))));

    let s = Soc { power_stuck: true, ..Soc::cold() };
    s.set(MEM_STATUS, 0);
    let e = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap_err();
    assert_eq!(e.why, PdRefusal::PowerTimeout);
    let w = writes(&s);
    assert_eq!(w, vec![W(UNGATE, 0x0008_0008), W(PWR, 0x0004_0000), W(MEM_PWR, 0x0004_0004), W(MEM_PWR, 0x0004_0000)]);
}

/// Step 4's three waits, each with Linux's bound, and where each stops.
#[test]
fn the_memory_reset_waits_are_bounded_and_stop_the_sequence() {
    let bound = pmu::WAIT_US as usize + 1;
    let ticks = |s: &Soc| s.take().iter().filter(|e| **e == Delay(1)).count();
    let b = Bases::PHYS;

    // the chain never reads on: no memory pulse, no pause
    let s = Soc::cold();
    s.set(MEM_STATUS, 0);
    let f = Faulty { deaf: vec![PWR], ..Faulty::new(&s) };
    let e = pd_gpu_on(&f, &b, None, &mut s.delay()).unwrap_err();
    assert_eq!(e, PdError { why: PdRefusal::MemChainTimeout, read: 4 });
    let log = s.take();
    assert_eq!(log.iter().filter(|e| **e == Delay(1)).count(), bound);
    assert!(!log.contains(&Delay(60)) && !log.iter().any(|e| matches!(e, W(MEM_PWR, _))));

    // the memory never reads off after the power-off pulse
    let s = Soc::cold();
    s.set(MEM_STATUS, 0);
    let f = Faulty { deaf: vec![MEM_PWR], ..Faulty::new(&s) };
    let e = pd_gpu_on(&f, &b, None, &mut s.delay()).unwrap_err();
    assert_eq!(e, PdError { why: PdRefusal::MemOffTimeout, read: 0 });
    assert_eq!(ticks(&s), bound);

    // the memory never reads on again after the second write
    let s = Soc::cold();
    s.set(MEM_STATUS, 0);
    let f = Faulty { drop_nth: Some((MEM_PWR, 2)), ..Faulty::new(&s) };
    let e = pd_gpu_on(&f, &b, None, &mut s.delay()).unwrap_err();
    assert_eq!(e, PdError { why: PdRefusal::MemOnTimeout, read: 4 });
    assert_eq!(ticks(&s), bound);
}

/// Step 6: after the REQ release, the acknowledge is waited for before the
/// idle state, each bounded; a refusal leaves the ungate on and writes no
/// QoS words.
#[test]
fn the_idle_release_waits_for_ack_then_idle_and_stops_there() {
    let b = Bases::PHYS;
    let bound = pmu::WAIT_US as usize + 1;
    for (pin, why) in [(ACK, PdRefusal::IdleAckTimeout), (IDLE, PdRefusal::IdleTimeout)] {
        let s = Soc::cold();
        let f = Faulty { pin: Some((pin, 8)), ..Faulty::new(&s) };
        let e = pd_gpu_on(&f, &b, Some(&QosSave::default()), &mut s.delay()).unwrap_err();
        assert_eq!(e, PdError { why, read: 8 });
        let log = s.take();
        assert_eq!(
            log.iter().filter(|e| matches!(e, W(..))).copied().collect::<Vec<_>>(),
            vec![W(UNGATE, 0x0008_0008), W(PWR, 0x0004_0000), W(REQ, 0x0008_0000)]
        );
        // The stuck idle state is polled only after the acknowledge came.
        let ticks = log.iter().filter(|e| **e == Delay(1)).count();
        assert_eq!(ticks, bound, "{why:?}");
    }
}

/// Step 7: the firmware shift wait is last before the QoS write and reads
/// SYS_GRF 0x140 bit 29, not a PMU word.
#[test]
fn the_firmware_shift_is_read_from_sys_grf_after_the_idle_release() {
    let s = Soc::cold();
    // already reads 1 with the domain off (the board's words): the wait
    // passes at once, and the sequence still writes everything.
    s.set(FW, 1 << 29);
    let on = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap();
    assert_eq!(on.waited_us[3], 0);
    assert_eq!(writes(&s).len(), 4);
    // a PMU word at the same offset does not stand in for it
    let s = Soc { fw_never: true, ..Soc::cold() };
    s.set(P + 0x140, 1 << 29);
    let e = pd_gpu_on(&s, &Bases::PHYS, None, &mut s.delay()).unwrap_err();
    assert_eq!(e.why, PdRefusal::FwShiftTimeout);
    assert_eq!(e.read & (1 << 29), 0);
}

/// Step 8: a first power-on (no saved words) writes no QoS word and no
/// shaping word; the restore goes to the block at 0x27805000.
#[test]
fn a_first_power_on_writes_no_qos_word() {
    let s = Soc::cold();
    gpu_up(&s, &Bases::PHYS, &mut client(&s), None, &mut s.delay()).unwrap();
    assert!(writes(&s).iter().all(|e| {
        let W(a, _) = e else { return false };
        !(QOS_GPU_BASE..QOS_GPU_BASE + 0x20).contains(a) && *a != SHAPING_GPU_BASE
    }));
    // the restore itself: five words at +0x08..+0x18, then the shaping word
    let s = Soc::cold();
    QosSave { words: [1, 2, 3, 4, 5], shaping: 6 }.restore(&s, &Bases::PHYS);
    assert_eq!(
        s.take(),
        vec![
            W(0x2780_5008, 1),
            W(0x2780_500c, 2),
            W(0x2780_5010, 3),
            W(0x2780_5014, 4),
            W(0x2780_5018, 5),
            W(0x2780_5088, 6)
        ]
    );
}

/// Step 10 on the board's states: the hand-over has every gate open (nothing
/// written); under Linux with the GPU on only bit 7 is gated; the gate
/// written is the hiword write of its own bit, in the note's order.
#[test]
fn the_gates_open_only_what_is_gated_in_the_notes_order() {
    // U-Boot hand-over: CLKGATE_CON(84) = 0
    let s = Soc::cold();
    s.set(GATE84, 0);
    assert_eq!(gpu_gates_open(&s, CRU_BASE), Ok(0));
    assert!(s.take().is_empty());
    // Linux's "on" word: bit 7 alone gated
    s.set(GATE84, 0x80);
    assert_eq!(gpu_gates_open(&s, CRU_BASE), Ok(0x80));
    assert_eq!(s.take(), vec![W(GATE84, 0x0080_0000)]);
    // Linux's "off" word 0xea: bits 1, 3, 5, 6, 7 in increasing order
    s.set(GATE84, 0xea);
    assert_eq!(gpu_gates_open(&s, CRU_BASE), Ok(0xea));
    assert_eq!(s.take(), [1, 3, 5, 6, 7].map(|b| W(GATE84, 0x10000 << b)).to_vec());
    assert_eq!(s.get(GATE84), 0);
    // bit 2, 4 and the rest are not the GPU's
    s.set(GATE84, 0xffff);
    gpu_gates_open(&s, CRU_BASE).unwrap();
    assert_eq!(s.get(GATE84), 0x0000_ff15);
    // a gate that stays gated names the first one, and the later ones are
    // not tried
    let f = Soc::cold();
    f.set(GATE84, 0x1ea);
    let dead = Faulty { deaf: vec![GATE84], ..Faulty::new(&f) };
    assert_eq!(gpu_gates_open(&dead, CRU_BASE), Err((gpu_clk::SRC, 0x1ea)));
    assert_eq!(f.take(), vec![W(GATE84, 0x0002_0000)]);
}

/// Steps 9-11 in `gpu_up`: nothing of the CRU or the SCMI clock is touched
/// when the domain refuses, and no SMC when a gate refuses.
#[test]
fn gpu_up_stops_at_the_first_refusal_and_goes_no_further() {
    let b = Bases::PHYS;
    // the domain refuses: no CRU write, no SMC
    let s = Soc { power_stuck: true, ..Soc::cold() };
    let e = gpu_up(&s, &b, &mut client(&s), None, &mut s.delay()).unwrap_err();
    assert!(matches!(e, UpError::Domain(PdError { why: PdRefusal::PowerTimeout, .. })));
    let log = s.take();
    assert!(log.iter().all(|e| !matches!(e, W(GATE84, _) | Smc(_))));
    // a gate refuses: the domain is up, the ungate off, no SMC
    let s = Soc::cold();
    let f = Faulty { deaf: vec![GATE84], ..Faulty::new(&s) };
    let e = gpu_up(&f, &b, &mut client(&s), None, &mut s.delay()).unwrap_err();
    assert_eq!(e, UpError::Gate { gate: gpu_clk::SRC, read: 0x1ea });
    let log = s.take();
    assert!(!log.iter().any(|e| matches!(e, Smc(_))));
    assert_eq!(log.iter().position(|e| *e == W(UNGATE, 0x0008_0000)).unwrap(), 3);
    // a refused rate set: no enable follows it
    let s = Soc { deny: Some(scmi::CLOCK_RATE_SET), ..Soc::cold() };
    let e = gpu_up(&s, &b, &mut client(&s), None, &mut s.delay()).unwrap_err();
    assert_eq!(e, UpError::Clock(ClockError::Scmi(ClockStep::RateSet, scmi::Error::Status(scmi::STATUS_DENIED))));
    assert_eq!(s.log.borrow().iter().filter(|e| matches!(e, Smc(_))).count(), 1);
    assert!(!s.enabled.get());
}

/// Step 11: the rate set goes before the enable, the rate is a 64-bit pair
/// (low word first), the channel is the clock protocol's, and a refused read
/// is reported as RateGet after the enable.
#[test]
fn the_scmi_clock_is_rate_then_enable_then_read() {
    let s = Soc::cold();
    let got = gpu_clock_on(&mut client(&s), 300_000_000).unwrap();
    assert_eq!(got, GpuClock { asked_hz: 300_000_000, rate_hz: 300_000_000 });
    assert_eq!(s.take(), clock_on_msgs(0));
    // a rate above 32 bits is split low word first
    let s = Soc::cold();
    let _ = gpu_clock_on(&mut client(&s), 0x1_0000_0001);
    assert_eq!(s.take()[..7], scmi_msg(scmi::CLOCK_RATE_SET, 0, &[0, 462, 1, 1])[..7]);
    // the read refused
    let s = Soc { deny: Some(scmi::CLOCK_RATE_GET), ..Soc::cold() };
    let e = gpu_clock_on(&mut client(&s), DEFAULT_RATE_HZ).unwrap_err();
    assert_eq!(e, ClockError::Scmi(ClockStep::RateGet, scmi::Error::Status(scmi::STATUS_DENIED)));
    assert!(s.enabled.get());
}

/// "Power-off": the clock is disabled first and a refusal there leaves the
/// domain alone; the idle waits and the repair wait of the off direction are
/// bounded too, and the PMU ungate stays on when they refuse.
#[test]
fn power_off_stops_where_a_wait_fails() {
    let b = Bases::PHYS;
    // the disable is refused: no PMU write
    let s = Soc { deny: Some(scmi::CLOCK_CONFIG_SET), ..warm() };
    let e = gpu_down(&s, &b, &mut client(&s), &mut s.delay()).unwrap_err();
    assert_eq!(e, UpError::Clock(ClockError::Scmi(ClockStep::Disable, scmi::Error::Status(scmi::STATUS_DENIED))));
    assert!(s.take().iter().all(|e| !matches!(e, W(a, _) if (P..P + 0x1000).contains(a))));

    // idle never acknowledged / never idle / repair never clears
    let bound = pmu::WAIT_US as usize + 1;
    for (pin, why, read, writes_before) in [
        (ACK, PdRefusal::IdleAckTimeout, 0, 2),
        (IDLE, PdRefusal::IdleTimeout, 0, 2),
        (REPAIR, PdRefusal::PowerTimeout, 1 << 15, 3),
    ] {
        let s = warm();
        let f = Faulty { pin: Some((pin, read)), ..Faulty::new(&s) };
        let e = pd_gpu_off(&f, &b, &mut s.delay()).unwrap_err();
        assert_eq!(e, PdError { why, read }, "{why:?}");
        let log = s.take();
        assert_eq!(log.iter().filter(|e| **e == Delay(1)).count(), bound);
        let w: Vec<Ev> = log.into_iter().filter(|e| matches!(e, W(..))).collect();
        assert_eq!(w.len(), writes_before, "{why:?}");
        assert_eq!(w[0], W(UNGATE, 0x0008_0008));
        assert!(!w.contains(&W(UNGATE, 0x0008_0000)), "the ungate stays on");
    }
}

/// "Power-off": the QoS words are read once the ungate is on and before the
/// idle request (the model changes them with the request, as a domain that
/// goes idle may), and the words saved are the ones before it.
#[test]
fn power_off_saves_the_qos_before_the_idle_request() {
    struct Order<'a>(&'a Soc);
    impl Mmio for Order<'_> {
        fn read32(&self, a: usize) -> u32 {
            self.0.read32(a)
        }
        fn write32(&self, a: usize, v: u32) {
            self.0.write32(a, v);
            if a == REQ {
                // going idle clobbers the block
                for o in QOS_WORDS {
                    self.0.set(QOS_GPU_BASE + o, 0xdead);
                }
                self.0.set(SHAPING_GPU_BASE, 0xdead);
            }
        }
        fn read8(&self, _: usize) -> u8 {
            unreachable!()
        }
        fn write8(&self, _: usize, _: u8) {
            unreachable!()
        }
    }
    let s = warm();
    for (i, o) in QOS_WORDS.iter().enumerate() {
        s.set(QOS_GPU_BASE + o, 10 + i as u32);
    }
    s.set(SHAPING_GPU_BASE, 99);
    let off = pd_gpu_off(&Order(&s), &Bases::PHYS, &mut s.delay()).unwrap();
    assert_eq!(off.saved, Some(QosSave { words: [10, 11, 12, 13, 14], shaping: 99 }));
}

/// "Power-off ... The CRU gates stay open": no CRU write on the way down.
#[test]
fn power_off_leaves_the_cru_gates_open() {
    let s = Soc::cold();
    let mut c = client(&s);
    gpu_up(&s, &Bases::PHYS, &mut c, None, &mut s.delay()).unwrap();
    s.take();
    gpu_down(&s, &Bases::PHYS, &mut c, &mut s.delay()).unwrap();
    assert!(s.take().iter().all(|e| !matches!(e, W(a, _) if (CRU_BASE..CRU_BASE + 0x1000).contains(a))));
    assert_eq!(s.get(GATE84) & 0xea, 0);
}

/// "The CRU's mux has no PVTPLL input and is not written": the sequence
/// writes nothing to CLKSEL_CON(202) or (203), and decodes the board's words.
#[test]
fn the_cru_select_words_are_read_not_written() {
    let s = Soc::cold();
    gpu_up(&s, &Bases::PHYS, &mut client(&s), None, &mut s.delay()).unwrap();
    let sel = CRU_BASE + clksel_con(202);
    assert!(!s.take().iter().any(|e| matches!(e, W(a, _) if (sel..sel + 8).contains(a))));
    // the board's words (divider = field + 1: 166.67 MHz and 250 MHz from 1 GHz): off 0x5, on 0x3, hand-over 0x40
    for (w, mux, div) in [(0x5, 0, 6), (0x3, 0, 4), (0x40, 2, 1)] {
        let c = GpuCru { sel202: w, sel203: 0, gate84: 0 };
        assert_eq!((c.src_mux(), c.src_div()), (mux, div), "{w:#x}");
    }
}
