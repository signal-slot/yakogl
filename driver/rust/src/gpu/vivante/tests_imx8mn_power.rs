// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the i.MX 8M Nano's GPU power-up
//! (`soc::imx8mn::gpu_power`, selected by `power::power_on_selected_marked`
//! with the `imx8mn` feature) on a register space of this file's own.
//!
//! `crate::model::Model` is the i.MX 8M Plus's (its GPC completes triggers
//! at 0xD8 and acknowledges the handshake at 0x190), so [`Nano`] stands in
//! for the i.MX 8M Nano's GPC at its own offsets: a power-up trigger at
//! 0xF8 reads set once and then self-clears, PSR at 0xDCC is
//! write-1-to-clear, and the GPUMIX acknowledges (bits 29 and 27 of 0x1FC)
//! read 1 once both requests (bits 11 and 9) are raised; the GPU PLL's
//! general control (CCM_ANALOG + 0x64) reads LOCK once its reset is
//! released (bit 9 written as 1). The register words of the PLL and the
//! roots are pinned against their sources in soc/imx8mn/gpu_power_tests.rs;
//! here they are the sequence's first writes. The expected
//! values are written out here as numbers, each with the source the driver
//! cites, so a wrong constant in the driver cannot agree with itself.

use super::power::{self, PowerReport};
use crate::env::Level;
use crate::errno::ETIMEDOUT;
use crate::mmio::Mmio;
use crate::model::TestEnv;
use crate::soc::imx8mn::gpu_power::{self as nano, step};
use crate::soc::imx8mn::regs;
use crate::soc::imx8mp::regs::ccm;
use std::cell::RefCell;
use std::collections::HashMap;

const CCM: &str = "ccm";
const GPC: &str = "gpc";
const SRC: &str = "src";
const ANATOP: &str = "anatop";
const BLOCKS: [(&str, usize); 4] = [(CCM, 0x1000_0000), (GPC, 0x2000_0000), (SRC, 0x3000_0000), (ANATOP, 0x4000_0000)];
const SIZE: usize = 0x1_0000;

// The expected offsets and bits, from the sources (not from the driver).
/// L:gpcv2.c:28 GPC_PGC_CPU_MAPPING; RM:605 0x303A00EC.
const MAP: u32 = 0x0ec;
/// L:gpcv2.c:93 GPC_PU_PGC_SW_PUP_REQ; RM:605 0x303A00F8.
const PUP: u32 = 0x0f8;
/// L:gpcv2.c:159 GPC_PU_PWRHSK; RM:612.
const HSK: u32 = 0x1fc;
/// L:gpcv2.c:240,265 GPC_PGC_CTRL(IMX8MN_PGC_GPUMIX = 23); RM:608.
const GPUMIX_CTRL: u32 = 0xdc0;
/// L:gpcv2.c:266 GPC_PGC_SR(23).
const GPUMIX_SR: u32 = 0xdcc;
/// L:gpcv2.c:130 IMX8MN_GPUMIX_SW_Pxx_REQ.
const GPUMIX_PXX: u32 = 1 << 7;
/// L:gpcv2.c:65 IMX8MN_GPUMIX_A53_DOMAIN.
const GPUMIX_MAP: u32 = 1 << 9;
/// L:gpcv2.c:182 IMX8MN_GPUMIX_HSK_PWRDNREQN; RM:605 sets 11 first.
const REQ_11: u32 = 1 << 11;
const REQ_9: u32 = 1 << 9;
/// L:gpcv2.c:179 IMX8MN_GPUMIX_HSK_PWRDNACKN.
const ACKS: u32 = (1 << 29) | (1 << 27);
/// L:reset-imx7.c:141,198 SRC_GPU_RCR, GPU_RESET bit 0; RM:893.
const GPU_RCR: u32 = 0x40;
/// N6:clk-imx8mn.c:395 the GPU PLL at CCM_ANALOG + 0x64; N6:clk-pll14xx.c:21
/// DIV_CTL0 at + 4.
const PLL_GEN: u32 = 0x64;
const PLL_DIV: u32 = 0x68;
/// N6:clk-pll14xx.c:23 LOCK_STATUS, :26 RST_MASK.
const PLL_LOCK: u32 = 1 << 31;
const PLL_RST: u32 = 1 << 9;
/// L:clk-imx8mn.c:435-436,455-456: gpu_core, gpu_shader, gpu_axi, gpu_ahb.
const ROOT_CORE: u32 = 0x8180;
const ROOT_SHADER: u32 = 0x8200;
const ROOT_AXI: u32 = 0x8c00;
const ROOT_AHB: u32 = 0x8c80;
/// L:clk-imx8mn.c:572 gpu_root_clk 0x4570 (CCGR87), :566 gpu_core_root_clk
/// 0x44f0 (CCGR79); their SET aliases at +4 (IMX8MPRM 5.1.6.1, the same CCM).
const CCGR87_SET: u32 = 0x4574;
const CCGR79_SET: u32 = 0x44f4;
/// TARGET_ROOT fields (L:drivers/clk/imx/clk-composite-8m.c:18-26): enable
/// bit 28, mux 26:24, post divider from bit 0 (value n - 1).
const fn root(mux: u32, post: u32) -> u32 {
    (1 << 28) | (mux << 24) | (post - 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Acc {
    R(&'static str, u32, u32),
    W(&'static str, u32, u32),
}

#[derive(Default)]
struct State {
    regs: HashMap<(&'static str, u32), u32>,
    log: Vec<Acc>,
    /// Reads of PUP left until the pending trigger clears.
    pup_pending: Option<u32>,
    pup_stuck: bool,
    no_ack: bool,
}

/// The i.MX 8M Nano's CCM, GPC and SRC as the module text describes.
#[derive(Default)]
struct Nano(RefCell<State>);

impl Nano {
    fn base(&self, b: &str) -> usize {
        BLOCKS.iter().find(|x| x.0 == b).unwrap().1
    }
    fn locate(addr: usize) -> (&'static str, u32) {
        for (b, base) in BLOCKS {
            if (base..base + SIZE).contains(&addr) {
                return (b, (addr - base) as u32);
            }
        }
        panic!("access outside the CCM_ANALOG, CCM, GPC and SRC: {addr:#x}");
    }
    fn poke(&self, b: &'static str, off: u32, v: u32) {
        self.0.borrow_mut().regs.insert((b, off), v);
    }
    fn peek(&self, b: &'static str, off: u32) -> u32 {
        self.0.borrow().regs.get(&(b, off)).copied().unwrap_or(0)
    }
    fn writes(&self) -> Vec<(&'static str, u32, u32)> {
        self.0
            .borrow()
            .log
            .iter()
            .filter_map(|a| match *a {
                Acc::W(b, o, v) => Some((b, o, v)),
                Acc::R(..) => None,
            })
            .collect()
    }
    fn accesses(&self) -> Vec<Acc> {
        self.0.borrow().log.clone()
    }
    fn clear_log(&self) {
        self.0.borrow_mut().log.clear();
    }
}

impl Mmio for Nano {
    fn read32(&self, addr: usize) -> u32 {
        let (b, off) = Nano::locate(addr);
        let mut s = self.0.borrow_mut();
        let mut v = s.regs.get(&(b, off)).copied().unwrap_or(0);
        if (b, off) == (GPC, PUP) {
            if let Some(n) = s.pup_pending {
                if n == 0 && !s.pup_stuck {
                    v &= !GPUMIX_PXX;
                    s.regs.insert((GPC, PUP), v);
                    s.pup_pending = None;
                } else {
                    s.pup_pending = Some(n.saturating_sub(1));
                }
            }
        }
        if (b, off) == (GPC, HSK) && v & (REQ_11 | REQ_9) == REQ_11 | REQ_9 && !s.no_ack {
            v |= ACKS;
        }
        s.log.push(Acc::R(b, off, v));
        v
    }
    fn write32(&self, addr: usize, val: u32) {
        let (b, off) = Nano::locate(addr);
        let mut s = self.0.borrow_mut();
        s.log.push(Acc::W(b, off, val));
        match (b, off) {
            (GPC, PUP) => {
                if val & GPUMIX_PXX != 0 {
                    // reads set once, then clears
                    s.pup_pending = Some(1);
                }
                s.regs.insert((b, off), val);
            }
            (GPC, GPUMIX_SR) => {
                let cur = s.regs.get(&(b, off)).copied().unwrap_or(0);
                s.regs.insert((b, off), cur & !(val & 1));
            }
            (CCM, o) if o & 0xf == 4 && (0x4000..0x8000).contains(&o) => {
                // CCGR SET alias: only the bits written as 1 change
                *s.regs.entry((b, o - 4)).or_insert(0) |= val;
            }
            (ANATOP, PLL_GEN) => {
                let lock = if val & PLL_RST != 0 { PLL_LOCK } else { 0 };
                s.regs.insert((b, off), (val & !PLL_LOCK) | lock);
            }
            // the acknowledges are read only
            (GPC, HSK) => {
                s.regs.insert((b, off), val & !ACKS);
            }
            _ => {
                s.regs.insert((b, off), val);
            }
        }
    }
    fn read8(&self, addr: usize) -> u8 {
        panic!("8-bit read at {addr:#x}");
    }
    fn write8(&self, addr: usize, _val: u8) {
        panic!("8-bit write at {addr:#x}");
    }
}

/// A cold board: every register at 0, GPUMIX down (PSR set, PCR set as a
/// power-down leaves it).
fn cold() -> Nano {
    let m = Nano::default();
    m.poke(GPC, GPUMIX_CTRL, 1);
    m.poke(GPC, GPUMIX_SR, 1);
    m
}

fn run(m: &Nano, e: &TestEnv, src: bool) -> Result<PowerReport, i32> {
    let s = src.then(|| m.base(SRC));
    nano::power_on_marked(m, m.base(ANATOP), m.base(CCM), m.base(GPC), s, e, &mut |_| {})
}

#[test]
fn the_driver_constants_are_the_sources() {
    use regs::{gpc, src};
    assert_eq!(gpc::PGC_CPU_A53_MAPPING, MAP);
    assert_eq!(gpc::PU_PGC_SW_PUP_REQ, PUP);
    // L:gpcv2.c:94; RM:605 0x303A0104
    assert_eq!(gpc::PU_PGC_SW_PDN_REQ, 0x104);
    assert_eq!(gpc::PU_PWRHSK, HSK);
    assert_eq!(gpc::pgc_ctrl(gpc::GPUMIX_PGC), GPUMIX_CTRL);
    assert_eq!(gpc::pgc_sr(gpc::GPUMIX_PGC), GPUMIX_SR);
    assert_eq!(gpc::PGC_CTRL_PCR, 1);
    assert_eq!((gpc::GPUMIX_SW_PXX_REQ, gpc::GPUMIX_A53_DOMAIN), (GPUMIX_PXX, GPUMIX_MAP));
    assert_eq!((gpc::GPUMIX_HSK_REQN_FIRST, gpc::GPUMIX_HSK_REQN_SECOND, gpc::GPUMIX_HSK_ACKN), (REQ_11, REQ_9, ACKS));
    assert_eq!((src::GPU_RCR, src::GPU_RCR_GPU_RESET), (GPU_RCR, 1));
    // L:imx8mn.dtsi:637-639, 667-669, 674-676, 1267-1269
    assert_eq!(
        (regs::base::CCM, regs::base::SRC, regs::base::GPC, regs::base::GPU),
        (0x3038_0000, 0x3039_0000, 0x303a_0000, 0x3800_0000)
    );
    // the i.MX 8M Plus CCM layout soc::imx8mp::ccm writes gives the
    // i.MX 8M Nano's offsets for these slices and gates
    let slices: Vec<u32> = nano::ROOTS.iter().map(|r| ccm::target_root(r.slice)).collect();
    assert_eq!(slices, [ROOT_CORE, ROOT_SHADER, ROOT_AXI, ROOT_AHB]);
    assert_eq!(nano::GATES.map(ccm::ccgr_set), [CCGR87_SET, CCGR79_SET]);
    assert_eq!(nano::GATES.map(ccm::ccgr), [0x4570, 0x44f0]);
}

/// Each root's rate within the RM's maxima (RM:305,307: core and shader
/// 600 MHz, AXI 800 MHz, AHB 400 MHz): core and shader from the GPU PLL
/// (1200 MHz, mux 001 = gpu_pll_out, N6:clk-imx8mn.c:48-53), AXI and AHB
/// from SYSTEM_PLL1 (800 MHz, mux 001 = sys_pll1_800m, L:clk-imx8mn.c:78-84).
#[test]
fn the_roots_run_from_their_plls_within_the_rm_maxima() {
    let max = [600_000_000, 600_000_000, 800_000_000, 400_000_000];
    let src = [1_200_000_000, 1_200_000_000, 800_000_000, 800_000_000];
    let mux = [1, 1, 1, 1];
    for (i, r) in nano::ROOTS.iter().enumerate() {
        assert_eq!(r.mux, mux[i], "{}", r.name);
        let hz = src[i] / r.post;
        assert!(hz <= max[i], "{} at {hz} Hz", r.name);
    }
    assert_eq!(nano::CORE_HZ, 600_000_000);
    assert_eq!(nano::gpu_pll::HZ / nano::ROOTS[0].post, nano::CORE_HZ);
    assert_eq!(nano::SYS_PLL1_HZ, 800_000_000);
}

#[test]
fn a_cold_power_on_writes_the_cited_sequence() {
    let m = cold();
    let e = TestEnv::default();
    let rep = run(&m, &e, true).unwrap();
    assert_eq!(rep, PowerReport { roots_written: 0b1111, gates_opened: 0b11, was_down: 1, adb_no_ack: false });
    assert_eq!(
        m.writes(),
        vec![
            // the GPU PLL: bypass and lock select, reset held, m 300 p 3 s 1,
            // reset released, bypass off, output open
            (ANATOP, PLL_GEN, 0x2000_0010),
            (ANATOP, PLL_DIV, 0x0012_c031),
            (ANATOP, PLL_GEN, 0x2000_0210),
            (ANATOP, PLL_GEN, 0x2000_0200),
            (ANATOP, PLL_GEN, 0x2000_0a00),
            // roots: core and shader the GPU PLL / 2, AXI / 1, AHB / 2
            (CCM, ROOT_CORE, root(1, 2)),
            (CCM, ROOT_SHADER, root(1, 2)),
            (CCM, ROOT_AXI, root(1, 1)),
            (CCM, ROOT_AHB, root(1, 2)),
            // gates: CCGR87 then CCGR79, domain 0 "always" (11)
            (CCM, CCGR87_SET, 0b11),
            (CCM, CCGR79_SET, 0b11),
            // GPUMIX: mapped to the A53, triggered, PCR cleared, PSR cleared
            (GPC, MAP, GPUMIX_MAP),
            (GPC, PUP, GPUMIX_PXX),
            (GPC, GPUMIX_CTRL, 0),
            (GPC, GPUMIX_SR, 1),
            // the GPU reset asserted, then released
            (SRC, GPU_RCR, 1),
            (SRC, GPU_RCR, 0),
            // the bridges: request 11, then 9
            (GPC, HSK, REQ_11),
            (GPC, HSK, REQ_11 | REQ_9),
        ]
    );
    // the trigger was polled until it self-cleared, the acknowledges read
    let a = m.accesses();
    assert!(a.iter().filter(|x| matches!(x, Acc::R(GPC, PUP, _))).count() >= 3);
    assert!(a.iter().any(|x| matches!(x, Acc::R(GPC, HSK, v) if v & ACKS == ACKS)));
    assert_eq!(m.peek(GPC, PUP) & GPUMIX_PXX, 0);
    assert_eq!(m.peek(GPC, GPUMIX_SR), 0);
    // the reset held 5 us, then the 50 us settle
    assert!(*e.waited_us.borrow() >= u64::from(nano::RESET_US + nano::SETTLE_US));
    assert!(e.lines.borrow().iter().all(|l| l.0 != Level::Wrn && l.0 != Level::Err));

    // a second power-on: the CCM is already set, the domain was up
    m.clear_log();
    let rep = run(&m, &TestEnv::default(), true).unwrap();
    assert_eq!(rep, PowerReport { roots_written: 0, gates_opened: 0, was_down: 0, adb_no_ack: false });
    assert!(!m.writes().iter().any(|x| x.0 == CCM || x.0 == ANATOP));
    assert!(!m.writes().iter().any(|x| x.0 == GPC && x.1 == GPUMIX_SR));
}

#[test]
fn reserved_bits_of_the_roots_and_the_reset_register_are_kept() {
    let m = cold();
    m.poke(CCM, ROOT_CORE, 0x8000_0000);
    m.poke(SRC, GPU_RCR, 0x0000_0f00);
    run(&m, &TestEnv::default(), true).unwrap();
    assert_eq!(m.peek(CCM, ROOT_CORE), 0x8000_0000 | root(1, 2));
    let rcr: Vec<u32> = m.writes().iter().filter(|x| x.0 == SRC).map(|x| x.2).collect();
    assert_eq!(rcr, [0x0f01, 0x0f00]);
}

#[test]
fn without_an_src_base_the_src_is_not_touched() {
    let with = cold();
    run(&with, &TestEnv::default(), true).unwrap();
    let m = cold();
    let e = TestEnv::default();
    run(&m, &e, false).unwrap();
    assert!(!m.accesses().iter().any(|a| matches!(a, Acc::R(SRC, ..) | Acc::W(SRC, ..))));
    let expect: Vec<_> = with.writes().into_iter().filter(|x| x.0 != SRC).collect();
    assert_eq!(m.writes(), expect, "everything else is the same sequence");
    assert!(*e.waited_us.borrow() >= u64::from(nano::SETTLE_US));
}

/// Each mark comes before its sub-step's first write and after the previous
/// one's last, and marking does not change the register sequence.
#[test]
fn power_on_marks_each_sub_step_before_its_first_write() {
    let plain = cold();
    run(&plain, &TestEnv::default(), true).unwrap();

    let m = cold();
    let mut marks: Vec<(u32, usize)> = Vec::new();
    nano::power_on_marked(
        &m,
        m.base(ANATOP),
        m.base(CCM),
        m.base(GPC),
        Some(m.base(SRC)),
        &TestEnv::default(),
        &mut |n| marks.push((n, m.writes().len())),
    )
    .unwrap();
    let w = m.writes();
    assert_eq!(w, plain.writes(), "marking changed the register sequence");
    let order: Vec<u32> = marks.iter().map(|x| x.0).collect();
    assert_eq!(order, [step::ROOTS, step::GATES, step::DOMAIN, step::RESET, step::HANDSHAKE, step::SETTLE]);
    let at = |n: u32| marks.iter().find(|x| x.0 == n).unwrap().1;
    let first = |b: &str, o: u32| w.iter().position(|x| x.0 == b && x.1 == o).unwrap();
    let last = |b: &str, o: u32| w.iter().rposition(|x| x.0 == b && x.1 == o).unwrap();
    assert_eq!(at(step::ROOTS), 0);
    assert!(last(ANATOP, PLL_GEN) < first(CCM, ROOT_CORE), "the PLL runs before the roots move to it");
    assert!(last(CCM, ROOT_AHB) < at(step::GATES) && at(step::GATES) <= first(CCM, CCGR87_SET));
    assert!(last(CCM, CCGR79_SET) < at(step::DOMAIN) && at(step::DOMAIN) <= first(GPC, MAP));
    assert!(last(GPC, GPUMIX_SR) < at(step::RESET) && at(step::RESET) <= first(SRC, GPU_RCR));
    assert!(last(SRC, GPU_RCR) < at(step::HANDSHAKE) && at(step::HANDSHAKE) <= first(GPC, HSK));
    assert_eq!(at(step::SETTLE), w.len(), "the settle delay writes nothing");

    // without the SRC, no RESET mark
    let m = cold();
    let mut order = Vec::new();
    nano::power_on_marked(&m, m.base(ANATOP), m.base(CCM), m.base(GPC), None, &TestEnv::default(), &mut |n| {
        order.push(n)
    })
    .unwrap();
    assert_eq!(order, [step::ROOTS, step::GATES, step::DOMAIN, step::HANDSHAKE, step::SETTLE]);
}

#[test]
fn a_stuck_trigger_is_a_timeout_and_nothing_follows_it() {
    let m = cold();
    m.0.borrow_mut().pup_stuck = true;
    let e = TestEnv::default();
    assert_eq!(run(&m, &e, true), Err(-ETIMEDOUT));
    // the PLL's 3 us reset hold, then the trigger's bound, then the error
    assert_eq!(*e.waited_us.borrow(), u64::from(nano::gpu_pll::RESET_HOLD_US) + 1000, "the bound, then the error");
    let w = m.writes();
    assert_eq!(w.last(), Some(&(GPC, PUP, GPUMIX_PXX)));
    assert!(!w.iter().any(|x| x.0 == SRC || x.1 == HSK || x.1 == GPUMIX_CTRL));
    assert!(e.lines.borrow().iter().any(|l| l.0 == Level::Err && l.1.contains("gpumix")));
}

/// A missing acknowledge is a warning; the bring-up goes on to the settle
/// delay (the identity read decides, as on the i.MX 8M Plus).
#[test]
fn no_handshake_acknowledge_is_a_warning() {
    let m = cold();
    m.0.borrow_mut().no_ack = true;
    let e = TestEnv::default();
    let rep = run(&m, &e, true).unwrap();
    assert!(rep.adb_no_ack);
    assert!(e.lines.borrow().iter().any(|l| l.0 == Level::Wrn && l.1.contains("handshake")));
    assert_eq!(m.peek(GPC, HSK) & (REQ_11 | REQ_9), REQ_11 | REQ_9, "both requests stay raised");
    assert!(*e.waited_us.borrow() >= u64::from(1000 + nano::SETTLE_US));
}

/// The build's selection: the i.MX 8M Nano's sequence with `imx8mn`, the
/// i.MX 8M Plus's (unchanged) without it.
#[test]
fn the_selection_follows_the_imx8mn_feature() {
    if cfg!(feature = "imx8mn") {
        assert_eq!(power::SOC, power::Soc::Imx8mn);
        let direct = cold();
        run(&direct, &TestEnv::default(), true).unwrap();
        let m = cold();
        let rep = power::power_on_selected_marked(
            &m,
            m.base(ANATOP),
            m.base(CCM),
            m.base(GPC),
            Some(m.base(SRC)),
            &TestEnv::default(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(rep.was_down, 1);
        assert_eq!(m.writes(), direct.writes());
    } else {
        use crate::model::{Model, CCM as MCCM, GPC as MGPC};
        assert_eq!(power::SOC, power::Soc::Imx8mp);
        let direct = Model::new();
        direct.require_gpu_power();
        power::power_on(&direct, direct.base(MCCM), direct.base(MGPC), &TestEnv::default()).unwrap();
        let m = Model::new();
        m.require_gpu_power();
        power::power_on_selected_marked(&m, 0, m.base(MCCM), m.base(MGPC), None, &TestEnv::default(), &mut |_| {})
            .unwrap();
        assert_eq!(m.writes(), direct.writes());
    }
}

/// The board layer's entry (`ffi::yd_gc_power_on_imx8mn`, called by
/// driver/zephyr/lib/board/imx8mn/gc_power_imx8mn.c): the same register
/// sequence as the module's, the C mark callback called with its context
/// and the step numbers in order, a zero SRC base meaning no reset pulse,
/// and the report on the log.
#[test]
fn the_ffi_entry_runs_the_sequence_and_passes_the_marks() {
    use core::ffi::c_void;

    unsafe extern "C" fn record(ctx: *mut c_void, step: u32) {
        // SAFETY: ctx is the test's Vec below.
        unsafe { (*(ctx as *mut Vec<u32>)).push(step) }
    }

    let direct = cold();
    run(&direct, &TestEnv::default(), true).unwrap();
    let m = cold();
    let e = TestEnv::default();
    let mut marks: Vec<u32> = Vec::new();
    // SAFETY: `record` takes the Vec passed as ctx.
    let rc = unsafe {
        crate::ffi::gc_power_on_imx8mn(
            &m,
            m.base(ANATOP),
            m.base(CCM),
            m.base(GPC),
            m.base(SRC),
            &e,
            Some(record),
            &mut marks as *mut Vec<u32> as *mut c_void,
            false,
        )
    };
    assert_eq!(rc, 0);
    assert_eq!(m.writes(), direct.writes());
    assert_eq!(marks, [step::ROOTS, step::GATES, step::DOMAIN, step::RESET, step::HANDSHAKE, step::SETTLE]);
    assert!(e
        .lines
        .borrow()
        .iter()
        .any(|l| l.0 == Level::Inf && l.1.contains("imx8mn gpu power") && l.1.contains("reset true")));

    // src 0: no pulse, no RESET mark; a null mark is allowed
    let m = cold();
    // SAFETY: no mark.
    let rc = unsafe {
        crate::ffi::gc_power_on_imx8mn(
            &m,
            m.base(ANATOP),
            m.base(CCM),
            m.base(GPC),
            0,
            &e,
            None,
            core::ptr::null_mut(),
            false,
        )
    };
    assert_eq!(rc, 0);
    assert!(!m.writes().iter().any(|x| x.0 == SRC));

    // a stuck trigger is the errno
    let m = cold();
    m.0.borrow_mut().pup_stuck = true;
    // SAFETY: no mark.
    let rc = unsafe {
        crate::ffi::gc_power_on_imx8mn(
            &m,
            m.base(ANATOP),
            m.base(CCM),
            m.base(GPC),
            m.base(SRC),
            &TestEnv::default(),
            None,
            core::ptr::null_mut(),
            false,
        )
    };
    assert_eq!(rc, -ETIMEDOUT);
}

/// The 400 MHz diagnosis through the board layer's entry: the same writes as
/// the default but post divider /3 in the core and shader roots.
#[test]
fn the_ffi_entry_passes_the_400_mhz_option_to_the_roots() {
    let direct = cold();
    run(&direct, &TestEnv::default(), true).unwrap();
    let m = cold();
    // SAFETY: no mark.
    let rc = unsafe {
        crate::ffi::gc_power_on_imx8mn(
            &m,
            m.base(ANATOP),
            m.base(CCM),
            m.base(GPC),
            m.base(SRC),
            &TestEnv::default(),
            None,
            core::ptr::null_mut(),
            true,
        )
    };
    assert_eq!(rc, 0);
    let want: Vec<_> = direct
        .writes()
        .into_iter()
        .map(|w| if w.0 == CCM && (w.1 == ROOT_CORE || w.1 == ROOT_SHADER) { (w.0, w.1, root(1, 3)) } else { w })
        .collect();
    assert_ne!(want, direct.writes());
    assert_eq!(m.writes(), want);
}
