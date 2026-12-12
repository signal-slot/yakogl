// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The OK3572-C's bring-up end to end on the host: the Zephyr Mali OSAL's
//! `up` ([`Osal::up_on`]) and the probe's firmware boot ([`fw_up_on`]) over
//! [`Rk3572Power`], against soc::rk3572's model of the PMU, the CRU,
//! SYS_GRF and the BL31's SCMI clock, and the Mali-G310 (`mali::mock::G310`'s
//! identity) on the Z4 MCU model (nanopc_t6_submit's). The board here
//! answers a GPU register only while PD_GPU is usable, the GPU's gates are
//! open and the SCMI clock is enabled (an external abort otherwise), and
//! logs, in one order, the progress hook, every SoC write and SMC, the
//! hand-over and every GPU register access.
//! Run: `cargo test -p yakogl-drivers --lib board::ok3572_c_gpu`.

use super::*;
use crate::board::nanopc_t6_fw::tests::{backings, TABLES_PA};
use crate::board::nanopc_t6_fw::{fw_up_on, STEP_GPU, STEP_NONE as FW_STEP_NONE};
use crate::board::nanopc_t6_osal::{Osal, OsalMem, CARVE_VA, HEAP_CHUNK_SIZE, HEAP_CHUNK_VA, HEAP_POOL_VA, QUEUE_VA};
use crate::board::nanopc_t6_submit::tests::{QUEUE, VM_TABLES_PA, Z4};
use crate::board::nanopc_t6_submit::{SubmitUp, HEAP_POOL_SIZE, QUEUE_VM_BYTES, STEP_FW, STEP_NONE};
use crate::gpu::mali::csf::tests::{GPU, MEM};
use crate::gpu::mali::fw::synth;
use crate::gpu::mali::mock::{G310, G310_GPU_ID};
use crate::gpu::mali::pgtable::{Table, ENTRIES};
use crate::gpu::mali::{CMD_SOFT_RESET, GPU_CMD, GPU_ID};
use crate::soc::rk3572::tests::{clock_on_msgs, Ev as SocEv, Soc};
use crate::soc::rk3572::{gpu_clk, pd_gpu, pmu, PdRefusal, DEFAULT_RATE_HZ, SCMI_SHMEM_BASE};
use crate::soc::rk3572::{ClockError, ClockStep};
use std::cell::RefCell;

/// What the board saw, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ev {
    /// The progress hook, before a step.
    Step(Step),
    /// A write to a SoC block, an SMC or a delay (soc::rk3572's model).
    Soc(SocEv),
    /// The hand-over hook.
    Handover,
    /// A read of a GPU register (the offset from the GPU's base).
    R(usize),
    /// A write of a GPU register.
    W(usize, u32),
}

const GPU_LEN: usize = 0x40_0000;

/// The OK3572-C: the SoC's blocks and BL31 in front of the GPU.
struct Board {
    z: Box<Z4>,
    soc: Soc,
    log: RefCell<Vec<Ev>>,
}

impl Board {
    fn new(soc: Soc) -> Board {
        Board::with_ident(soc, &G310)
    }

    /// The board whose GPU reads `ident` (offset, value) for its identity.
    fn with_ident(soc: Soc, ident: &[(usize, u32)]) -> Board {
        let blob = synth::small();
        let mut z = Z4::with_regions(
            blob,
            &[
                (QUEUE_VA, QUEUE_VM_BYTES),
                (HEAP_POOL_VA, HEAP_POOL_SIZE),
                (HEAP_CHUNK_VA, u64::from(HEAP_CHUNK_SIZE)),
                (CARVE_VA, 16 << 20),
            ],
        );
        // the G610's model under a G310's identity, its RK3588 power
        // domain left on: the RK3572's state below is what gates the GPU
        z.t6 = z.t6.pd_gpu_powered();
        z.ident = ident.to_vec();
        Board { z: Box::new(z), soc, log: RefCell::new(vec![]) }
    }

    fn is_gpu(a: usize) -> bool {
        (GPU..GPU + GPU_LEN).contains(&a)
    }

    fn is_mem(a: usize) -> bool {
        a >= MEM
    }

    /// The SoC's writes since the last call, into the one log.
    fn drain(&self) {
        self.log.borrow_mut().extend(self.soc.take().into_iter().map(Ev::Soc));
    }

    /// A GPU register with the domain off, a gate closed or the clock
    /// disabled is an external abort.
    fn check(&self, a: usize) {
        let w = pd_gpu::WORD;
        let usable = self.soc.get(PMU_REPAIR) & pd_gpu::REPAIR_BIT != 0
            && self.soc.get(rk3572::PMU_BASE + pmu::IDLE + w) & pd_gpu::IDLE_BIT == 0;
        let gates = [gpu_clk::SRC, gpu_clk::CORE, gpu_clk::COREGROUP, gpu_clk::STACKS];
        let open = gates.iter().all(|g| self.soc.get(GATE84) & (1 << g.bit) == 0);
        assert!(
            usable && open && self.soc.enabled.get(),
            "GPU register {:#x} with the GPU off (domain usable {usable}, gates open {open}, clock enabled {}): \
             an external abort",
            a - GPU,
            self.soc.enabled.get()
        );
    }

    fn smc(&self) -> impl FnMut(u32) -> u64 + '_ {
        |fid| {
            self.drain();
            let x0 = self.soc.smc(fid);
            self.drain();
            x0
        }
    }

    fn on_step(&self) -> impl FnMut(Step, &PowerUp) + '_ {
        |s, _| {
            self.drain();
            self.log.borrow_mut().push(Ev::Step(s));
        }
    }

    fn power(&self) -> Rk3572Power<impl FnMut(u32) -> u64 + '_, impl FnMut(Step, &PowerUp) + '_> {
        Rk3572Power { b: Bases::PHYS, shmem: SCMI_SHMEM_BASE, smc: self.smc(), on_step: self.on_step() }
    }

    fn log(&self) -> Vec<Ev> {
        self.drain();
        self.log.borrow().clone()
    }
}

const PMU_REPAIR: usize = rk3572::PMU_BASE + pmu::REPAIR_STATUS;
const GATE84: usize = rk3572::CRU_BASE + rk3572::clkgate_con(gpu_clk::GATE_CON);

impl Mmio for Board {
    fn read32(&self, a: usize) -> u32 {
        if Self::is_gpu(a) {
            self.drain();
            self.check(a);
            self.log.borrow_mut().push(Ev::R(a - GPU));
            self.z.read32(a)
        } else if Self::is_mem(a) {
            self.z.read32(a)
        } else {
            self.soc.read32(a)
        }
    }
    fn write32(&self, a: usize, v: u32) {
        if Self::is_gpu(a) {
            self.drain();
            self.check(a);
            self.log.borrow_mut().push(Ev::W(a - GPU, v));
            self.z.write32(a, v)
        } else if Self::is_mem(a) {
            self.z.write32(a, v)
        } else {
            self.soc.write32(a, v)
        }
    }
    fn read8(&self, a: usize) -> u8 {
        assert!(Self::is_mem(a));
        self.z.read8(a)
    }
    fn write8(&self, a: usize, v: u8) {
        assert!(Self::is_mem(a));
        self.z.write8(a, v)
    }
}

struct Run {
    up: Result<(), u32>,
    osal: Box<Osal>,
    z1: GpuUp,
    o: SubmitUp,
    handed_over: Vec<GpuUp>,
}

/// The OSAL's bring-up on `b`, as the board half calls it.
fn run(b: &Board) -> Run {
    let blob = synth::small();
    let vm = b.z.backings();
    let mut pool: Vec<Table> = vec![[0u64; ENTRIES]; 16];
    let mut vm_pool: Vec<Table> = vec![[0u64; ENTRIES]; 32];
    let mut osal = Box::new(Osal::EMPTY);
    let mut o = SubmitUp::default();
    let mut z1 = GpuUp::default();
    let mut handed_over = vec![];
    let mem = OsalMem {
        queue: QUEUE,
        ring: vm[0],
        heap_pool: vm[1],
        heap_chunks: vm[2],
        carve: vm[3],
        vm_pool: &mut vm_pool,
        vm_tables_pa: VM_TABLES_PA,
        heap_initial_chunks: 1,
        carve_reserved: 0,
    };
    let mut power = b.power();
    let up = osal.up_on(
        b,
        GPU,
        &mut power,
        &blob,
        &backings(&blob),
        &mut pool,
        TABLES_PA,
        24_000_000,
        mem,
        &|a, n| b.z.t6.clean(a, n),
        &mut |_| {},
        &mut |h| {
            b.drain();
            b.log.borrow_mut().push(Ev::Handover);
            handed_over.push(*h)
        },
        &mut z1,
        &mut o,
    );
    Run { up, osal, z1, o, handed_over }
}

fn step_at(log: &[Ev], s: Step) -> usize {
    log.iter().position(|e| *e == Ev::Step(s)).unwrap_or_else(|| panic!("{s:?} not announced"))
}

/// From U-Boot's hand-over (PD_GPU off): each step is announced before its
/// first write, the SoC's writes and SMCs are soc::rk3572's `gpu_up`
/// sequence, every one of them comes before the hand-over, the first GPU
/// register is `GPU_ID` after it, and the OSAL comes up on the G310.
#[test]
fn the_rk3572_powers_the_g310_then_boots_its_firmware() {
    let b = Board::new(Soc::cold());
    let r = run(&b);
    assert_eq!((r.up, r.o.step, r.o.refusal, r.o.detail), (Ok(()), STEP_NONE, 0, 0));
    assert!(r.osal.is_up());

    let log = b.log();
    let handover = log.iter().position(|e| *e == Ev::Handover).expect("the hand-over");
    let (d, g, c) = (step_at(&log, Step::Domain), step_at(&log, Step::Gates), step_at(&log, Step::Clock));
    assert_eq!(d, 0, "the domain's step is announced before any write");
    assert!(d < g && g < c && c < handover, "{d} {g} {c} {handover}");
    assert_eq!(log[handover + 1], Ev::R(GPU_ID));
    assert!(log[handover..].iter().all(|e| !matches!(e, Ev::Soc(SocEv::W(..) | SocEv::Smc(_)) | Ev::Step(_))));
    // the gates are written between their announcement and the clock's, the
    // SMCs after the clock's
    assert!(log[g..c].iter().any(|e| matches!(e, Ev::Soc(SocEv::W(a, _)) if *a == GATE84)));
    assert!(log[..c].iter().all(|e| !matches!(e, Ev::Soc(SocEv::Smc(_)))));
    assert_eq!(log[c..handover].iter().filter(|e| matches!(e, Ev::Soc(SocEv::Smc(_)))).count(), 3);

    // the SoC's part is gpu_up's, write for write
    let want = Soc::cold();
    let mut client = crate::firmware::scmi::Client::new(SmcShmem::new(&want, SCMI_SHMEM_BASE, |fid| want.smc(fid)));
    let up = rk3572::gpu_up(&want, &Bases::PHYS, &mut client, None, &mut |_| {}).expect("gpu_up on the model");
    let soc_writes = |v: Vec<SocEv>| v.into_iter().filter(|e| !matches!(e, SocEv::Delay(_))).collect::<Vec<_>>();
    let ours: Vec<SocEv> =
        log[..handover].iter().filter_map(|e| if let Ev::Soc(s) = e { Some(*s) } else { None }).collect();
    assert_eq!(soc_writes(ours.clone()), soc_writes(want.take()));
    assert!(ours.ends_with(&clock_on_msgs(0)));

    // the record is gpu_up's, and the hand-over saw it before any GPU access
    let p = &r.z1.power;
    assert!(p.on());
    assert_eq!((p.pd_before, p.cru_before, p.cru_after), (up.pd_before, up.cru_before, up.cru_after));
    assert_eq!((p.pd, p.opened, p.clock), (Some(up.pd), Some(up.opened), Some(up.clock)));
    assert_eq!(p.clock.map(|c| (c.asked_hz, c.rate_hz)), Some((DEFAULT_RATE_HZ, DEFAULT_RATE_HZ)));
    assert_eq!((p.smc_x0, p.error), (0, None));
    assert_eq!(r.handed_over.len(), 1);
    assert_eq!((r.handed_over[0].power, r.handed_over[0].ident.gpu_id), (*p, 0));
    assert_eq!((r.z1.stop, r.z1.refusal, r.z1.detail), (Stop::None, 0, 0));
    assert_eq!(r.z1.ident_after_reset.gpu_id, G310_GPU_ID);

    // Z3's record and the group, as on the other two boards
    let fw = &r.o.fw;
    assert_eq!((fw.step, fw.gpu_id, fw.version, fw.ping_acked), (FW_STEP_NONE, G310_GPU_ID, 0x0105_0000, 1));
    assert_eq!((fw.supply_enabled, fw.supply_after, fw.supply_waited_us), (0, [0, 0], 0));
    assert_eq!(r.osal.gpu_info().map(|g| g.gpu_id), Some(G310_GPU_ID));
}

/// The OSAL hands the back end the variant the GPU reports
/// (`CORE_FEATURES`), not a build constant: two boards that differ only in
/// that word answer the query differently.
#[test]
fn the_variant_the_backend_sees_is_the_one_the_gpu_reports() {
    use crate::gpu::mali::GPU_CORE_FEATURES;
    for variant in [0u32, 1, 4] {
        let mut ident: Vec<(usize, u32)> = G310.iter().copied().filter(|(a, _)| *a != GPU_CORE_FEATURES).collect();
        ident.push((GPU_CORE_FEATURES, 0x0000_0300 | variant));
        let b = Board::with_ident(Soc::cold(), &ident);
        let r = run(&b);
        assert_eq!(r.up, Ok(()));
        assert_eq!(r.osal.gpu_info().map(|g| g.core_features & 0xff), Some(variant));
    }
}

/// The BL31 denies the enable: the run stops at Z1 with the SCMI status,
/// the domain and the gates stay as they were made, no GPU register is
/// touched and the hand-over hook is not called.
#[test]
fn a_denied_clock_reads_no_gpu_register() {
    let mut soc = Soc::cold();
    soc.deny = Some(scmi::CLOCK_CONFIG_SET);
    let b = Board::new(soc);
    let r = run(&b);
    assert_eq!((r.up, r.o.step), (Err(STEP_FW), STEP_FW));
    assert!(!r.osal.is_up());
    let log = b.log();
    assert!(log.iter().all(|e| matches!(e, Ev::Soc(_) | Ev::Step(_))), "{log:?}");
    assert!(r.handed_over.is_empty());

    let p = &r.z1.power;
    assert!(!p.on());
    assert!(p.pd.is_some() && p.opened.is_some() && p.clock.is_none());
    let e = PowerError::Clock(ClockError::Scmi(ClockStep::Enable, scmi::Error::Status(scmi::STATUS_DENIED)));
    assert_eq!(p.error, Some(e));
    let detail = 0x7u64 << 32 | u64::from(scmi::STATUS_DENIED as u32);
    assert_eq!((r.z1.stop, r.z1.refusal, r.z1.detail), (Stop::Power, REFUSAL_SCMI_STATUS, detail));
    // Z3's record names Z1's stop as the T6's does
    let fw = &r.o.fw;
    assert_eq!((fw.step, fw.stop, fw.refusal), (STEP_GPU, Stop::Power as u32, REFUSAL_SCMI_STATUS));
    assert_eq!(fw.detail, [detail as u32, (detail >> 32) as u32]);
}

/// A domain that does not power stops before the gates and the clock: no
/// SMC, the words found stay in the record.
#[test]
fn a_domain_that_does_not_power_stops_before_the_gates() {
    let mut soc = Soc::cold();
    soc.power_stuck = true;
    let b = Board::new(soc);
    let r = run(&b);
    assert_eq!(r.up, Err(STEP_FW));
    let log = b.log();
    assert!(log.contains(&Ev::Step(Step::Domain)));
    assert!(!log.contains(&Ev::Step(Step::Gates)) && !log.contains(&Ev::Step(Step::Clock)));
    assert!(log.iter().all(|e| !matches!(e, Ev::Soc(SocEv::Smc(_)) | Ev::R(_) | Ev::W(..))));
    let p = &r.z1.power;
    assert_eq!((p.pd, p.opened, p.clock), (None, None, None));
    assert_ne!(p.pd_before, PdGpuRegs::default());
    assert_eq!((r.z1.stop, r.z1.refusal), (Stop::Power, PdRefusal::PowerTimeout as u32));
}

/// Every cause has its own refusal number, and none is a PD_GPU one.
#[test]
fn the_refusal_numbers_are_distinct() {
    let pd = |why| PowerError::Domain(rk3572::PdError { why, read: 0x1234 });
    assert_eq!(pd(PdRefusal::PowerTimeout).code(), (2, 0x1234));
    assert_eq!(pd(PdRefusal::FwShiftTimeout).code(), (10, 0x1234));
    assert_eq!(PowerError::Gate { bit: 5, read: 0x20 }.code(), (REFUSAL_GATE, 5 << 32 | 0x20));
    let clk = |s, e| PowerError::Clock(ClockError::Scmi(s, e)).code();
    assert_eq!(clk(ClockStep::RateSet, scmi::Error::Transport(-3)), (REFUSAL_SCMI_TRANSPORT, 0x5 << 32 | 0xffff_fffd));
    assert_eq!(clk(ClockStep::RateGet, scmi::Error::Malformed), (REFUSAL_SCMI_MALFORMED, 0x6 << 32));
    assert_eq!(clk(ClockStep::Enable, scmi::Error::TooLong), (REFUSAL_SCMI_TOO_LONG, 0x7 << 32));
    assert_eq!(PowerError::Clock(ClockError::Rate(1_100_000_000)).code(), (REFUSAL_RATE, 1_100_000_000));
    let all = [
        REFUSAL_GATE,
        REFUSAL_SCMI_TRANSPORT,
        REFUSAL_SCMI_STATUS,
        REFUSAL_SCMI_MALFORMED,
        REFUSAL_SCMI_TOO_LONG,
        REFUSAL_RATE,
    ];
    assert!(all.iter().all(|n| *n > 10) && (1..all.len()).all(|i| !all[..i].contains(&all[i])));
}

/// The record's stop numbers are the NanoPC-T6's for the GPU's own steps
/// (the OSAL's line names them alike); the power stop is neither a T6 stop
/// nor the i.MX 95's; the GPU's block and interrupts are the cited ones.
#[test]
fn the_gpu_stops_keep_the_t6_numbers() {
    use crate::board::nanopc_t6_gpu::Stop as T6;
    for (a, b) in [
        (Stop::None, T6::None),
        (Stop::UnsupportedGpu, T6::UnsupportedGpu),
        (Stop::Reset, T6::Reset),
        (Stop::L2, T6::L2),
    ] {
        assert_eq!(a as u32, b as u32);
    }
    assert!((0..=15).all(|n| n != Stop::Power as u32));
    assert_eq!(crate::board::imx95_gpu::Stop::Scmi as u32, 15);
    assert_eq!((GPU_BASE, GPU_SIZE, IRQ_GPU, IRQ_MMU, IRQ_JOB), (0x2d00_0000, 0x20_0000, 334, 332, 333));
}

/// A GPU_ID no model names: the run stops before the reset with the T6's
/// stop number for it.
#[test]
fn an_unknown_gpu_behind_the_domain_is_not_reset() {
    let mut ident = G310.to_vec();
    ident[0] = (GPU_ID, 0xb002_0000);
    let b = Board::with_ident(Soc::cold(), &ident);
    let r = run(&b);
    assert_eq!((r.up, r.o.fw.step, r.o.fw.stop), (Err(STEP_FW), STEP_GPU, 6));
    assert_eq!((r.z1.stop, r.z1.detail), (Stop::UnsupportedGpu, 0xb002_0000));
    assert!(!b.log().contains(&Ev::W(GPU_CMD, CMD_SOFT_RESET)));
}

/// The probe's order: the BL31's rate read with nothing switched (one
/// CLOCK_RATE_GET, no other write), the power-on alone, then the firmware's
/// boot over a GPU already on: the second power-on writes neither the PMU
/// nor the gates, sets the clock again and starts no group.
#[test]
fn the_probe_reads_the_rate_powers_on_then_boots_the_firmware() {
    let b = Board::new(Soc::cold());
    b.soc.rate.set(200_000_000);
    assert_eq!(clock_rate(&b, SCMI_SHMEM_BASE, &mut b.smc()), Ok(200_000_000));
    let log = b.log();
    assert_eq!(log.iter().filter(|e| matches!(e, Ev::Soc(SocEv::Smc(_)))).count(), 1);
    assert!(log
        .iter()
        .all(|e| matches!(e, Ev::Soc(SocEv::W(a, _)) if (SCMI_SHMEM_BASE..SCMI_SHMEM_BASE + 0x100).contains(a))
            || matches!(e, Ev::Soc(SocEv::Smc(_)))));

    let p = power_up(&b, &Bases::PHYS, SCMI_SHMEM_BASE, &mut b.smc(), &mut |_| {}, &mut b.on_step());
    assert!(p.on());
    assert_eq!(p.pd.map(|s| s.was_there), Some(false));
    let before = b.log().len();

    let blob = synth::small();
    let mut pool: Vec<Table> = vec![[0u64; ENTRIES]; 16];
    let mut z1 = GpuUp::default();
    let mut power = b.power();
    let fw = fw_up_on(
        &b,
        GPU,
        &mut power,
        &blob,
        &backings(&blob),
        &mut pool,
        TABLES_PA,
        24_000_000,
        &|a, n| b.z.t6.clean(a, n),
        &mut |_| {},
        &mut |_| {},
        &mut z1,
    );
    assert_eq!((fw.step, fw.version, fw.ping_acked, fw.gpu_id), (FW_STEP_NONE, 0x0105_0000, 1, G310_GPU_ID));
    assert_eq!(z1.power.pd.map(|s| s.was_there), Some(true));
    assert_eq!(z1.power.opened, Some(0));
    let log = b.log();
    let again = &log[before..];
    assert!(again.iter().all(|e| !matches!(e, Ev::Soc(SocEv::W(a, _)) if *a < SCMI_SHMEM_BASE)), "no PMU or CRU write");
    assert_eq!(again.iter().filter(|e| matches!(e, Ev::Soc(SocEv::Smc(_)))).count(), 3);
}
