// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`super::gpu_power`]'s clocks on a CCM_ANALOG and CCM of this file's own:
//! the register words written for the GPU PLL (1200 MHz) and the four GPU
//! clock roots (core and shader 600 MHz from it, AXI 800 MHz and AHB
//! 400 MHz from SYSTEM_PLL1), as NXP's BSP sets them.
//!
//! Run: `cargo test -p yakogl-drivers --features vivante,imx8mn
//! soc::imx8mn::gpu_power_tests` (the crate's own test row runs it with
//! every feature).
//!
//! The expected words are written out as numbers, each with its source
//! (tags as in `gpu_power`'s module text: `N6:` NXP `linux-imx` lf-6.6.y at
//! 5a0a5e71d2bd, `U:` U-Boot v2023.10, `L:` mainline Linux v6.12), so a
//! wrong constant in the driver cannot agree with itself.
//!
//! What a host cannot check: that the PLL locks at these dividers, how long
//! it takes, and that the root muxes switch to `gpu_pll_out` glitch-free.
//! The model answers LOCK as soon as the reset is released; a board run
//! reads 0x30360064 (LOCK, bit 31, set; bits 28 and 4 clear; bit 11 set),
//! 0x30360068 (0x0012C031) and 0x30388180 / 0x30388200 (0x11000001).

use super::gpu_power::{self as nano, gpu_pll};
use crate::env::Level;
use crate::errno::ETIMEDOUT;
use crate::mmio::Mmio;
use crate::model::TestEnv;
use std::cell::RefCell;
use std::collections::BTreeMap;

const ANATOP: usize = 0x1000_0000;
const CCM: usize = 0x2000_0000;
const SIZE: usize = 0x1_0000;

/// N6:clk-imx8mn.c:395 `imx_clk_hw_pll14xx("gpu_pll", ..., base + 0x64,
/// &imx_1416x_pll)`; U:arch/arm/include/asm/arch-imx8m/imx-regs.h:301-302.
const GEN: usize = ANATOP + 0x64;
/// N6:clk-pll14xx.c:21 `DIV_CTL0 0x4`.
const DIV: usize = ANATOP + 0x68;
/// N6:clk-pll14xx.c:23-27; N6:clk-imx8mn.c:407 (bit 28), :417 (bit 11);
/// U:arch/arm/include/asm/arch-imx8m/clock_imx8mm.h:524-549.
const LOCK: u32 = 1 << 31;
const LOCK_SEL: u32 = 1 << 29;
const EXT_BYPASS: u32 = 1 << 28;
const CLKE: u32 = 1 << 11;
const RST: u32 = 1 << 9;
const BYPASS: u32 = 1 << 4;
/// N6:clk-pll14xx.c:52 `PLL_1416X_RATE(1200000000U, 300, 3, 1)`, fields
/// :28-30 (m 21:12, p 9:4, s 2:0); U:clock_imx8mm.c:253-257
/// "24 * 0x12c / 3 / 2 ^ 1".
const DIV_1200: u32 = (300 << 12) | (3 << 4) | 1;
/// L:clk-imx8mn.c:435-436,455-456: gpu_core, gpu_shader, gpu_axi, gpu_ahb.
const ROOT_CORE: usize = CCM + 0x8180;
const ROOT_SHADER: usize = CCM + 0x8200;
const ROOT_AXI: usize = CCM + 0x8c00;
const ROOT_AHB: usize = CCM + 0x8c80;
/// TARGET_ROOT: enable 28, mux 26:24, post divider n - 1 from bit 0
/// (L:drivers/clk/imx/clk-composite-8m.c:18-26). Mux 001 is `gpu_pll_out`
/// for core and shader (N6:clk-imx8mn.c:48-53) and `sys_pll1_800m` for AXI
/// and AHB (N6:clk-imx8mn.c:80-86); N6:imx8mn.dtsi:1351-1363 gives 600, 600,
/// 800 and 400 MHz.
const CORE_600: u32 = 0x1100_0001;
/// The same with post divider /3: `gpu_pll_out` 1200 MHz / 3.
const CORE_400: u32 = 0x1100_0002;
const AXI_800: u32 = 0x1100_0000;
const AHB_400: u32 = 0x1100_0001;

/// CCM_ANALOG and CCM: plain registers, except that the GPU PLL's general
/// control reads LOCK once its reset is released (unless `no_lock`).
#[derive(Default)]
struct Clocks {
    regs: RefCell<BTreeMap<usize, u32>>,
    log: RefCell<Vec<(usize, u32)>>,
    reads: RefCell<Vec<usize>>,
    no_lock: bool,
}

impl Clocks {
    fn poke(&self, a: usize, v: u32) {
        self.regs.borrow_mut().insert(a, v);
    }
    fn peek(&self, a: usize) -> u32 {
        self.regs.borrow().get(&a).copied().unwrap_or(0)
    }
    fn writes(&self) -> Vec<(usize, u32)> {
        self.log.borrow().clone()
    }
}

impl Mmio for Clocks {
    fn read32(&self, a: usize) -> u32 {
        assert!((ANATOP..ANATOP + SIZE).contains(&a) || (CCM..CCM + SIZE).contains(&a), "{a:#x}");
        self.reads.borrow_mut().push(a);
        self.peek(a)
    }
    fn write32(&self, a: usize, v: u32) {
        assert!((ANATOP..ANATOP + SIZE).contains(&a) || (CCM..CCM + SIZE).contains(&a), "{a:#x}");
        self.log.borrow_mut().push((a, v));
        let v = if a == GEN { (v & !LOCK) | if v & RST != 0 && !self.no_lock { LOCK } else { 0 } } else { v };
        self.poke(a, v);
    }
    fn read8(&self, a: usize) -> u8 {
        panic!("8-bit read at {a:#x}");
    }
    fn write8(&self, a: usize, _: u8) {
        panic!("8-bit write at {a:#x}");
    }
}

#[test]
fn the_driver_constants_are_the_sources() {
    assert_eq!((gpu_pll::GNRL_CTL, gpu_pll::DIV_CTL0), (GEN - ANATOP, DIV - ANATOP));
    assert_eq!(
        (gpu_pll::LOCK, gpu_pll::LOCK_SEL, gpu_pll::EXT_BYPASS, gpu_pll::CLKE, gpu_pll::RST, gpu_pll::BYPASS),
        (LOCK, LOCK_SEL, EXT_BYPASS, CLKE, RST, BYPASS)
    );
    assert_eq!(gpu_pll::DIV_CTL0_WORD, DIV_1200);
    assert_eq!(DIV_1200, 0x0012_c031);
    // FOUT = 24 MHz x m / (p x 2^s) (N6:clk-pll14xx.c:135-139 with k 0)
    assert_eq!(24_000_000u64 * 300 / (3 << 1), 1_200_000_000);
    assert_eq!(gpu_pll::HZ, 1_200_000_000);
    assert_eq!(nano::CORE_HZ, 600_000_000);
    // Linux's LOCK_TIMEOUT_US (N6:clk-pll14xx.c:35)
    assert_eq!(gpu_pll::LOCK_POLL_US, 10_000);
    // CCM_ANALOG, N6:imx8mn.dtsi:718-720
    assert_eq!(super::video_pll::ANATOP_BASE, 0x3036_0000);
}

/// From a cold PLL (every bit 0): the PLL words in `clk_pll1416x_set_rate`'s
/// order, then the roots.
#[test]
fn a_cold_start_writes_the_bsp_words() {
    let m = Clocks::default();
    let e = TestEnv::default();
    assert_eq!(nano::clocks_on(&m, ANATOP, CCM, &e), Ok(0b1111));
    assert_eq!(
        m.writes(),
        vec![
            (GEN, LOCK_SEL | BYPASS),       // 0x2000_0010: bypass, reset held, output closed
            (DIV, DIV_1200),                // m 300, p 3, s 1
            (GEN, LOCK_SEL | BYPASS | RST), // 0x2000_0210: reset released
            (GEN, LOCK_SEL | RST),          // 0x2000_0200: locked, bypass off
            (GEN, LOCK_SEL | RST | CLKE),   // 0x2000_0a00: output open
            (ROOT_CORE, CORE_600),          // gpu_pll_out / 2
            (ROOT_SHADER, CORE_600),        // gpu_pll_out / 2
            (ROOT_AXI, AXI_800),            // sys_pll1_800m / 1
            (ROOT_AHB, AHB_400),            // sys_pll1_800m / 2
        ]
    );
    assert_eq!(m.peek(GEN), 0xa000_0a00);
    assert_eq!(*e.waited_us.borrow(), u64::from(gpu_pll::RESET_HOLD_US));
    assert!(e.lines.borrow().iter().any(|l| l.0 == Level::Inf && l.1.contains("1200000000 Hz (programmed)")));
    assert!(e.lines.borrow().iter().all(|l| l.0 != Level::Wrn && l.0 != Level::Err));
}

/// The 400 MHz diagnosis: off, the root words are those of before the option;
/// on, core and shader take post divider /3 and nothing else differs, from a
/// cold start and over the 600 MHz words a warm start leaves.
#[test]
fn the_400_mhz_option_changes_only_the_core_and_shader_dividers() {
    let roots = |m: &Clocks| m.writes().into_iter().filter(|x| x.0 >= CCM).collect::<Vec<_>>();
    for (on, core) in [(false, CORE_600), (true, CORE_400)] {
        let m = Clocks::default();
        assert_eq!(nano::clocks_on_at(&m, ANATOP, CCM, &TestEnv::default(), on), Ok(0b1111));
        assert_eq!(
            roots(&m),
            vec![(ROOT_CORE, core), (ROOT_SHADER, core), (ROOT_AXI, AXI_800), (ROOT_AHB, AHB_400)],
            "option {on}"
        );
        let pll: Vec<_> = m.writes().into_iter().filter(|x| x.0 < CCM).collect();
        assert_eq!(pll.len(), 5, "option {on}");
        assert_eq!(m.peek(DIV), DIV_1200);
    }
    let m = Clocks::default();
    nano::clocks_on(&m, ANATOP, CCM, &TestEnv::default()).unwrap();
    m.log.borrow_mut().clear();
    assert_eq!(nano::clocks_on_at(&m, ANATOP, CCM, &TestEnv::default(), true), Ok(0b0011));
    assert_eq!(m.writes(), vec![(ROOT_CORE, CORE_400), (ROOT_SHADER, CORE_400)]);
    assert_eq!((nano::core_hz(false), nano::core_hz(true)), (600_000_000, 400_000_000));
    assert_eq!(nano::core_hz(false), nano::CORE_HZ);
}

/// NXP's Linux (a kexec start) leaves the PLL locked at 1200 MHz with its
/// output open: it is not written, nor are roots already at the BSP's words.
#[test]
fn a_pll_already_at_1200_mhz_is_not_written() {
    let m = Clocks::default();
    m.poke(GEN, LOCK | LOCK_SEL | RST | CLKE);
    m.poke(DIV, DIV_1200);
    for (a, v) in [(ROOT_CORE, CORE_600), (ROOT_SHADER, CORE_600), (ROOT_AXI, AXI_800), (ROOT_AHB, AHB_400)] {
        m.poke(a, v);
    }
    let e = TestEnv::default();
    assert_eq!(nano::clocks_on(&m, ANATOP, CCM, &e), Ok(0));
    assert!(m.writes().is_empty(), "{:x?}", m.writes());
    assert!(e.lines.borrow().iter().any(|l| l.1.contains("already running")));

    // the same dividers but bypassed through the output mux: reprogrammed
    m.poke(GEN, LOCK | LOCK_SEL | EXT_BYPASS | RST | CLKE);
    assert_eq!(nano::clocks_on(&m, ANATOP, CCM, &TestEnv::default()), Ok(0));
    assert_eq!(m.writes().first(), Some(&(GEN, LOCK_SEL | BYPASS)));
    assert_eq!(m.peek(GEN), LOCK | LOCK_SEL | RST | CLKE);
}

/// A PLL running at another rate from another reference (U-Boot's or a
/// warm start's): the dividers are replaced, the reference and the output
/// mux go back to the oscillator and the PLL, other bits are kept.
#[test]
fn another_rate_is_reprogrammed_keeping_other_bits() {
    let m = Clocks::default();
    // 1000 MHz (N6:clk-pll14xx.c:53: 250, 3, 1), reference 01, output
    // mux on the reference, bit 8 (U: INTPLL_RST_OVERRIDE) set, the
    // DIV_CTL0 bits outside the dividers set
    m.poke(GEN, LOCK | EXT_BYPASS | CLKE | RST | (1 << 8) | 0b01);
    m.poke(DIV, 0xffc0_0c08 | (250 << 12) | (3 << 4) | 1);
    let e = TestEnv::default();
    assert_eq!(nano::clocks_on(&m, ANATOP, CCM, &e), Ok(0b1111));
    let w: Vec<_> = m.writes().into_iter().filter(|x| x.0 < CCM).collect();
    let keep = 1 << 8;
    assert_eq!(
        w,
        vec![
            (GEN, keep | LOCK_SEL | BYPASS),
            (DIV, 0xffc0_0c08 | DIV_1200),
            (GEN, keep | LOCK_SEL | BYPASS | RST),
            (GEN, keep | LOCK_SEL | RST),
            (GEN, keep | LOCK_SEL | RST | CLKE),
        ]
    );
}

/// No lock within Linux's 10 ms: `-ETIMEDOUT`, the PLL bypassed with its
/// output closed, no root moved to it, an error on the log.
#[test]
fn no_lock_is_a_timeout_and_no_root_is_written() {
    let m = Clocks { no_lock: true, ..Default::default() };
    let e = TestEnv::default();
    assert_eq!(nano::clocks_on(&m, ANATOP, CCM, &e), Err(-ETIMEDOUT));
    assert_eq!(*e.waited_us.borrow(), u64::from(gpu_pll::RESET_HOLD_US + gpu_pll::LOCK_POLL_US));
    assert!(!m.writes().iter().any(|x| x.0 >= CCM));
    assert_eq!(m.peek(GEN) & (BYPASS | CLKE), BYPASS);
    assert!(e.lines.borrow().iter().any(|l| l.0 == Level::Err && l.1.contains("GPU PLL")));
}

/// The console line of the clock registers: four reads at the addresses a
/// board session is to quote (CCM_ANALOG 0x30360000, CCM 0x30380000), no
/// write, the raw words in that order.
#[test]
fn the_clock_register_line_only_reads() {
    let m = Clocks::default();
    for (a, v) in [(GEN, 0xa000_0a00), (DIV, DIV_1200), (ROOT_CORE, CORE_600), (ROOT_SHADER, CORE_600)] {
        m.poke(a, v);
    }
    let e = TestEnv::default();
    nano::log_clock_regs(&m, ANATOP, CCM, &e);
    assert!(m.writes().is_empty(), "{:x?}", m.writes());
    assert_eq!(*m.reads.borrow(), vec![GEN, DIV, ROOT_CORE, ROOT_SHADER]);
    assert_eq!((GEN - ANATOP + 0x3036_0000, DIV - ANATOP + 0x3036_0000), (0x3036_0064, 0x3036_0068));
    assert_eq!((ROOT_CORE - CCM + 0x3038_0000, ROOT_SHADER - CCM + 0x3038_0000), (0x3038_8180, 0x3038_8200));
    let lines = e.lines.borrow();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, Level::Inf);
    assert_eq!(
        lines[0].1.trim_end(),
        "clk 30360064=0xa0000a00 30360068=0x0012c031 30388180=0x11000001 30388200=0x11000001"
    );
}
