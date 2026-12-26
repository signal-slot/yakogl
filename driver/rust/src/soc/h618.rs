// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Allwinner H618 (Orange Pi Zero 2W, issues #31625 and #33058): the
//! Mali-G31's power domain, clock, reset and bus gate, in the order the GPU
//! needs before its first register read ([`gpu_up`]), and the SoC watchdog
//! ([`wdt_arm`], [`wdt_feed`], [`wdt_alive`], [`wdt_stop`]).
//!
//! The H618 is the H616 die (Linux binds the same drivers to both). Facts
//! from Linux v6.18 (GPL-2.0-only or GPL-2.0+: facts and file:line only,
//! nothing transcribed): `sun50i-h616.dtsi` is
//! arch/arm64/boot/dts/allwinner/sun50i-h616.dtsi, `ccu-sun50i-h616.c`,
//! `ccu_mult.h`, `ccu_common.c` drivers/clk/sunxi-ng/,
//! `sun50i-h6-prcm-ppu.c` drivers/pmdomain/sunxi/, `sunxi_wdt.c`
//! drivers/watchdog/. Why the clock is what it is, and what only the
//! board settles, is in docs/notes/pre-study-orange-pi-zero-2w.md, "The
//! job-manager kernel side".
//!
//! What ran on the board is in issue #33058.

use crate::mmio::Mmio;

/// The GPU (`gpu@1800000`, sun50i-h616.dtsi:153-166): 256 KiB, interrupts
/// job 95, MMU 96, GPU 97 (SPI numbers), clocks `CLK_GPU0` ("core") and
/// `CLK_BUS_GPU` ("bus"), `power-domains = <&prcm_ppu 2>`, reset
/// `RST_BUS_GPU`.
pub const GPU_BASE: usize = 0x0180_0000;
pub const GPU_SIZE: usize = 0x4_0000;

/// The CCU (`clock@3001000`, sun50i-h616.dtsi:194).
pub const CCU_BASE: usize = 0x0300_1000;
/// The PRCM's power-domain block (`power-controller@7010250`,
/// sun50i-h616.dtsi:892-896). The driver addresses its registers from the
/// PRCM's base 0x07010000 (`PD_H6_PPU_OFFSET` 0x250 subtracted,
/// sun50i-h6-prcm-ppu.c:29, :161).
pub const PRCM_BASE: usize = 0x0701_0000;
/// The GPU domain's register (`PD_H6_GPU_REG`, sun50i-h6-prcm-ppu.c:34) and
/// its gate (`PD_H6_GPU_GATE` BIT(0), :35). On the H616 the domain is
/// `FLAG_PPU_NEGATED` (:63): the bit set is the domain off, power-on clears
/// it (`sun50i_h6_ppu_pd_power_on`, :104-109; `..._set_power`, :91-102). The
/// driver waits for nothing after the write.
pub const PPU_GPU: usize = 0x254;
pub const PPU_GPU_GATE: u32 = 1 << 0;

/// `PLL_GPU` (`SUN50I_H616_PLL_GPU_REG` 0x030, ccu-sun50i-h616.c:115-128):
/// enable bit 31, lock bit 28, N bits 15:8 (`_SUNXI_CCU_MULT_MIN(8, 8, 12)`:
/// the register holds N - 1, N at least 12, ccu_mult.h:26-27), the input
/// divider M1 bit 1 and the output divider P bit 0 (each the divider - 1).
pub const PLL_GPU: usize = 0x030;
pub const PLL_ENABLE: u32 = 1 << 31;
/// The lock-detect enable and the output enable: the CCU's probe sets both
/// on every PLL, PLL_GPU included (ccu-sun50i-h616.c:1113-1119, :1177-1182);
/// the GPU PLL's notifier names bit 29 `LOCK_ENABLE` (:1161-1165).
pub const PLL_LOCK_ENABLE: u32 = 1 << 29;
pub const PLL_OUTPUT_ENABLE: u32 = 1 << 27;
pub const PLL_LOCK: u32 = 1 << 28;
pub const PLL_N_SHIFT: u32 = 8;
pub const PLL_N_MASK: u32 = 0xff << PLL_N_SHIFT;
pub const PLL_M1: u32 = 1 << 1;
pub const PLL_P: u32 = 1 << 0;
/// The minimum N (`_SUNXI_CCU_MULT_MIN`'s third argument).
pub const PLL_N_MIN: u32 = 12;

/// `GPU0_CLK` (`gpu0_clk`, ccu-sun50i-h616.c:325-330): the divider M bits
/// 1:0 (the divider - 1), the parent bit 24 (0 `pll-gpu`, 1 `gpu1`), the
/// gate bit 31.
pub const GPU0_CLK: usize = 0x670;
pub const GPU0_GATE: u32 = 1 << 31;
pub const GPU0_MUX: u32 = 1 << 24;
pub const GPU0_M_MASK: u32 = 0x3;
/// `GPU1_CLK` (`gpu1_clk`, :336-340): `pll-periph0-2x` divided, critical
/// (never gated); the CCU's probe sets its divider to 3, "a safe 400 MHz"
/// (:1217-1223). Linux runs `gpu0` from it while PLL_GPU changes (the
/// mux notifier's `bypass_index` 1, :1154-1159).
pub const GPU1_CLK: usize = 0x674;
/// `bus-gpu` (`bus_gpu_clk`, :342-343) and `RST_BUS_GPU` (:1038), one
/// register: the bus gate bit 0, the reset (deasserted when set) bit 16.
pub const GPU_BGR: usize = 0x67c;
pub const GPU_BUS_GATE: u32 = 1 << 0;
pub const GPU_RST: u32 = 1 << 16;

/// The 24 MHz oscillator PLL_GPU runs from (`CLK_HW_INIT("pll-gpu",
/// "osc24M", ...)`, :125).
pub const OSC_HZ: u64 = 24_000_000;

/// The one GPU clock this code makes: PLL_GPU at 24 MHz x 18 = 432 MHz,
/// `gpu0` from it divided by 2: 216 MHz. 432 MHz is what the unit's
/// panfrost reported as the GPU's clock under Armbian (the pre-study note's
/// section 6), so N = 18 with both PLL dividers 1 is a setting the PLL
/// runs; half of it at the GPU because the GPU's supply rail is whatever
/// the boot left (the PMIC is not touched here), and Linux's OPP for
/// 432 MHz may have raised it. [`GPU0_DIV_FULL`] is the other choice.
pub const PLL_GPU_N: u32 = 18;
pub const GPU0_DIV: u32 = 2;
/// `gpu0` at PLL_GPU's own 432 MHz, for an image that asks for it
/// ([`gpu_up_at`]). Linux runs the unit's GPU at it, with the rail (the PMIC's
/// DCDC1) at 0.90 V. Neither the SPL nor TF-A sets that rail, so here it is at
/// the PMIC's own start value, which no source read gives.
pub const GPU0_DIV_FULL: u32 = 1;
pub const GPU_HZ: u64 = OSC_HZ * PLL_GPU_N as u64 / GPU0_DIV as u64;

/// The PLL lock wait (`ccu_helper_wait_for_lock`, ccu_common.c:25-39):
/// every 100 µs for 70 ms.
pub const PLL_LOCK_POLL_US: u32 = 100;
pub const PLL_LOCK_WAIT_US: u32 = 70_000;

/// The value [`gpu_up`] writes to PLL_GPU: enabled, lock-detect and output
/// on, N = [`PLL_GPU_N`], M1 = P = 1.
pub const PLL_GPU_VALUE: u32 = PLL_ENABLE | PLL_LOCK_ENABLE | PLL_OUTPUT_ENABLE | ((PLL_GPU_N - 1) << PLL_N_SHIFT);
/// The value [`gpu_up`] writes to `GPU0_CLK`: gate open, parent PLL_GPU,
/// divider [`GPU0_DIV`].
pub const GPU0_VALUE: u32 = GPU0_GATE | (GPU0_DIV - 1);

/// The rate of a PLL_GPU and `GPU0_CLK` pair, as the CCU computes it (24 MHz
/// x N / M1 / P, then / M); `None` when `gpu0` runs from `gpu1`.
pub const fn gpu_hz(pll: u32, gpu0: u32) -> Option<u64> {
    if gpu0 & GPU0_MUX != 0 {
        return None;
    }
    let n = ((pll & PLL_N_MASK) >> PLL_N_SHIFT) as u64 + 1;
    let m1 = if pll & PLL_M1 != 0 { 2 } else { 1 };
    let p = if pll & PLL_P != 0 { 2 } else { 1 };
    let m = (gpu0 & GPU0_M_MASK) as u64 + 1;
    Some(OSC_HZ * n / m1 / p / m)
}

/// Where the image mapped the CCU and the PRCM (Device memory; the
/// physical addresses are [`CCU_BASE`] and [`PRCM_BASE`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bases {
    pub ccu: usize,
    pub prcm: usize,
}

impl Bases {
    /// The physical addresses, for an identity mapping (and the tests).
    pub const PHYS: Bases = Bases { ccu: CCU_BASE, prcm: PRCM_BASE };
}

/// What [`gpu_up`] read before it wrote, and what it did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuUp {
    pub ppu_before: u32,
    pub pll_before: u32,
    pub gpu0_before: u32,
    pub bgr_before: u32,
    /// Microseconds until PLL_GPU reported lock.
    pub lock_us: u32,
    pub pll: u32,
    pub gpu0: u32,
    pub bgr: u32,
}

/// Why [`gpu_up`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuUpRefusal {
    /// PLL_GPU did not report lock within [`PLL_LOCK_WAIT_US`]; the value
    /// read last. `gpu0`'s gate is left closed and the reset asserted.
    PllNoLock(u32),
}

/// [`gpu_up_at`] at [`GPU_HZ`].
pub fn gpu_up(m: &impl Mmio, b: Bases, delay_us: &mut impl FnMut(u32)) -> Result<GpuUp, (GpuUpRefusal, GpuUp)> {
    gpu_up_at(m, b, GPU0_DIV, delay_us)
}

/// The GPU from whatever the boot left to clocked, powered and out of reset,
/// in the order Linux gets there (the power domain before the device's
/// runtime resume; the resume deasserts the reset, then enables the core
/// clock, then the bus clock, panfrost_device.c:29, :51, :67, and
/// `panfrost_device_runtime_resume`, :411-417):
///
/// 1. the GPU domain on (`PPU_GPU` bit 0 cleared);
/// 2. `gpu0`'s gate closed when it is open, then PLL_GPU written
///    ([`PLL_GPU_VALUE`]) and polled for lock: the PLL is never changed
///    under a running GPU clock (Linux moves `gpu0` to `gpu1` instead);
/// 3. the reset deasserted;
/// 4. `gpu0` from PLL_GPU divided by `div` ([`GPU0_DIV`] or
///    [`GPU0_DIV_FULL`]), its gate opened;
/// 5. the bus gate opened.
pub fn gpu_up_at(
    m: &impl Mmio,
    b: Bases,
    div: u32,
    delay_us: &mut impl FnMut(u32),
) -> Result<GpuUp, (GpuUpRefusal, GpuUp)> {
    let (ccu, prcm) = (b.ccu, b.prcm);
    let mut o = GpuUp {
        ppu_before: m.read32(prcm + PPU_GPU),
        pll_before: m.read32(ccu + PLL_GPU),
        gpu0_before: m.read32(ccu + GPU0_CLK),
        bgr_before: m.read32(ccu + GPU_BGR),
        ..GpuUp::default()
    };
    m.write32(prcm + PPU_GPU, o.ppu_before & !PPU_GPU_GATE);
    if o.gpu0_before & GPU0_GATE != 0 {
        m.write32(ccu + GPU0_CLK, o.gpu0_before & !GPU0_GATE);
    }
    m.write32(ccu + PLL_GPU, PLL_GPU_VALUE);
    let mut t = 0;
    loop {
        o.pll = m.read32(ccu + PLL_GPU);
        if o.pll & PLL_LOCK != 0 {
            break;
        }
        if t >= PLL_LOCK_WAIT_US {
            return Err((GpuUpRefusal::PllNoLock(o.pll), o));
        }
        delay_us(PLL_LOCK_POLL_US);
        t += PLL_LOCK_POLL_US;
    }
    o.lock_us = t;
    o.bgr = o.bgr_before | GPU_RST;
    m.write32(ccu + GPU_BGR, o.bgr);
    o.gpu0 = GPU0_GATE | (div.wrapping_sub(1) & GPU0_M_MASK);
    m.write32(ccu + GPU0_CLK, o.gpu0);
    o.bgr |= GPU_BUS_GATE;
    m.write32(ccu + GPU_BGR, o.bgr);
    Ok(o)
}

/// The GPU back to off: bus gate, core clock, reset asserted, domain off
/// (the reverse of [`gpu_up`]; PLL_GPU is left running).
pub fn gpu_down(m: &impl Mmio, b: Bases) {
    let bgr = m.read32(b.ccu + GPU_BGR);
    m.write32(b.ccu + GPU_BGR, bgr & !GPU_BUS_GATE);
    let gpu0 = m.read32(b.ccu + GPU0_CLK);
    m.write32(b.ccu + GPU0_CLK, gpu0 & !GPU0_GATE);
    m.write32(b.ccu + GPU_BGR, bgr & !(GPU_BUS_GATE | GPU_RST));
    let ppu = m.read32(b.prcm + PPU_GPU);
    m.write32(b.prcm + PPU_GPU, ppu | PPU_GPU_GATE);
}

// ---- the watchdog ----

/// The SoC watchdog (`watchdog@30090a0`, sun50i-h616.dtsi:231-237:
/// `allwinner,sun50i-h616-wdt` with the fallback `allwinner,sun6i-a31-wdt`,
/// 0x20 bytes, clocked from the 24 MHz oscillator). Its registers are the
/// sun6i layout (`sun6i_wdt_reg`, sunxi_wdt.c:220-227): CTRL 0x10, CFG 0x14,
/// MODE 0x18, the interval field at bit 4, the reset function 0x1 in the
/// two low bits of CFG, no key.
pub const WDT_BASE: usize = 0x0300_90a0;
pub const WDT_CTRL: usize = 0x10;
pub const WDT_CFG: usize = 0x14;
pub const WDT_MODE: usize = 0x18;
/// The restart: bit 0 with the key 0xa57 in bits 12:1 (`WDT_CTRL_RELOAD`,
/// sunxi_wdt.c:29).
pub const WDT_CTRL_RELOAD: u32 = 1 | 0x0a57 << 1;
/// `WDT_MODE_EN` (:31).
pub const WDT_MODE_EN: u32 = 1 << 0;
pub const WDT_MODE_INTV_SHIFT: u32 = 4;
pub const WDT_MODE_INTV_MASK: u32 = 0xf << WDT_MODE_INTV_SHIFT;
/// CFG's function field: 0x1 is "reset the system" (`wdt_reset_mask` 0x03,
/// `wdt_reset_val` 0x01).
pub const WDT_CFG_MASK: u32 = 0x3;
pub const WDT_CFG_RESET: u32 = 0x1;
/// The longest interval, 16 s (`WDT_MAX_TIMEOUT`, :25), and its field value
/// 0xb (`wdt_timeout_map`, :67-79).
pub const WDT_MAX_S: u32 = 16;
pub const WDT_INTV_16S: u32 = 0xb;

/// The field value of an interval in seconds, Linux's map (:67-79): 1-6 s
/// one each, then 8, 10, 12, 14, 16; a second count between two of them
/// takes the next longer, as `sunxi_wdt_set_timeout` does (:139-140); above
/// 16 s, 16 s.
pub const fn wdt_interval(seconds: u32) -> u32 {
    match seconds {
        0 | 1 => 1,
        s @ 2..=6 => s,
        s @ 7..=16 => s.div_ceil(2) + 3,
        _ => WDT_INTV_16S,
    }
}

/// Arm the watchdog mapped at `base` (its physical address [`WDT_BASE`])
/// to reset the SoC after `seconds` (at most 16) without a
/// [`wdt_feed`], in `sunxi_wdt_start`'s order (sunxi_wdt.c:166-193): the
/// interval (`sunxi_wdt_set_timeout`, which also restarts the count,
/// :131-153), the system-reset function, then the enable. Returns the MODE
/// value written last.
///
/// When it already runs as asked (U-Boot's script armed it), the count is
/// restarted and MODE is left alone: what a MODE write does to a running
/// count is not in the H616 User Manual 1.0 (3.6.3.3.2: a down counter,
/// restarted by the control register).
pub fn wdt_arm(m: &impl Mmio, base: usize, seconds: u32) -> u32 {
    let mode = m.read32(base + WDT_MODE);
    let want = wdt_interval(seconds) << WDT_MODE_INTV_SHIFT | WDT_MODE_EN;
    let runs = mode & (WDT_MODE_INTV_MASK | WDT_MODE_EN) == want;
    if runs && m.read32(base + WDT_CFG) & WDT_CFG_MASK == WDT_CFG_RESET {
        wdt_feed(m, base);
        return mode;
    }
    let mode = (mode & !WDT_MODE_INTV_MASK) | wdt_interval(seconds) << WDT_MODE_INTV_SHIFT;
    m.write32(base + WDT_MODE, mode);
    m.write32(base + WDT_CTRL, WDT_CTRL_RELOAD);
    let cfg = m.read32(base + WDT_CFG);
    m.write32(base + WDT_CFG, (cfg & !WDT_CFG_MASK) | WDT_CFG_RESET);
    let mode = m.read32(base + WDT_MODE) | WDT_MODE_EN;
    m.write32(base + WDT_MODE, mode);
    mode
}

/// Restart the count (`sunxi_wdt_ping`, :120-129).
pub fn wdt_feed(m: &impl Mmio, base: usize) {
    m.write32(base + WDT_CTRL, WDT_CTRL_RELOAD);
}

/// The application's main loop is alive at `uptime_ms`: the count is
/// restarted while the uptime is below the image's lifetime. `false` from the
/// lifetime on, with no write: the caller ends the run, and the count that is
/// left ends it if the caller does not. A lifetime of 0 never writes and is
/// never over: such an image has the boot's arming and nothing more.
pub fn wdt_alive(m: &impl Mmio, base: usize, uptime_ms: u64, lifetime_s: u32) -> bool {
    if lifetime_s == 0 {
        return true;
    }
    let alive = uptime_ms < u64::from(lifetime_s) * 1000;
    if alive {
        wdt_feed(m, base);
    }
    alive
}

/// Disable the watchdog (`sunxi_wdt_stop`, :155-164: MODE written 0).
pub fn wdt_stop(m: &impl Mmio, base: usize) {
    m.write32(base + WDT_MODE, 0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Registers that hold what is written; PLL_GPU reports lock after
    /// `lock_after` reads following a write with the enable bit.
    struct Regs {
        r: RefCell<HashMap<usize, u32>>,
        writes: RefCell<Vec<(usize, u32)>>,
        lock_after: Option<u32>,
        left: RefCell<u32>,
    }

    impl Regs {
        fn new(init: &[(usize, u32)], lock_after: Option<u32>) -> Regs {
            Regs {
                r: RefCell::new(init.iter().copied().collect()),
                writes: RefCell::new(vec![]),
                lock_after,
                left: RefCell::new(0),
            }
        }
    }

    impl Mmio for Regs {
        fn read32(&self, a: usize) -> u32 {
            let v = *self.r.borrow().get(&a).unwrap_or(&0);
            if a == CCU_BASE + PLL_GPU && v & PLL_ENABLE != 0 && self.lock_after.is_some() {
                let mut l = self.left.borrow_mut();
                if *l == 0 {
                    return v | PLL_LOCK;
                }
                *l -= 1;
            }
            v
        }
        fn write32(&self, a: usize, v: u32) {
            self.writes.borrow_mut().push((a, v));
            if a == CCU_BASE + PLL_GPU {
                *self.left.borrow_mut() = self.lock_after.unwrap_or(0);
            }
            self.r.borrow_mut().insert(a, v);
        }
        fn read8(&self, _: usize) -> u8 {
            unreachable!()
        }
        fn write8(&self, _: usize, _: u8) {
            unreachable!()
        }
    }

    #[test]
    fn the_rate_is_216_mhz_from_a_432_mhz_pll() {
        assert_eq!(GPU_HZ, 216_000_000);
        assert_eq!(PLL_GPU_VALUE, 0xa800_1100);
        assert_eq!(GPU0_VALUE, 0x8000_0001);
        assert_eq!(gpu_hz(PLL_GPU_VALUE, GPU0_VALUE), Some(216_000_000));
        assert_eq!(gpu_hz(PLL_GPU_VALUE, GPU0_GATE), Some(432_000_000));
        assert_eq!(gpu_hz(PLL_GPU_VALUE | PLL_M1 | PLL_P, GPU0_GATE), Some(108_000_000));
        assert_eq!(gpu_hz(PLL_GPU_VALUE, GPU0_MUX), None);
        const { assert!(PLL_GPU_N >= PLL_N_MIN) };
    }

    #[test]
    fn the_gpu_comes_up_domain_pll_reset_core_clock_bus_gate() {
        // as a boot may leave it: domain off, gpu0 running from gpu1
        let m = Regs::new(
            &[(PRCM_BASE + PPU_GPU, 1), (CCU_BASE + GPU0_CLK, GPU0_GATE | GPU0_MUX | 2), (CCU_BASE + GPU_BGR, 0)],
            Some(3),
        );
        let mut slept = 0;
        let o = gpu_up(&m, Bases::PHYS, &mut |us| slept += us).unwrap();
        assert_eq!(o.lock_us, 300);
        assert_eq!(slept, 300);
        assert_eq!(
            *m.writes.borrow(),
            [
                (PRCM_BASE + PPU_GPU, 0),
                (CCU_BASE + GPU0_CLK, GPU0_MUX | 2),
                (CCU_BASE + PLL_GPU, PLL_GPU_VALUE),
                (CCU_BASE + GPU_BGR, GPU_RST),
                (CCU_BASE + GPU0_CLK, GPU0_VALUE),
                (CCU_BASE + GPU_BGR, GPU_RST | GPU_BUS_GATE),
            ]
        );
        gpu_down(&m, Bases::PHYS);
        assert_eq!(m.r.borrow()[&(CCU_BASE + GPU_BGR)], 0);
        assert_eq!(m.r.borrow()[&(CCU_BASE + GPU0_CLK)], GPU0_VALUE & !GPU0_GATE);
        assert_eq!(m.r.borrow()[&(PRCM_BASE + PPU_GPU)], 1);
    }

    #[test]
    fn the_full_rate_changes_the_divider_and_nothing_else() {
        let run = |div| {
            let m = Regs::new(&[], Some(0));
            let o = gpu_up_at(&m, Bases::PHYS, div, &mut |_| {}).unwrap();
            (gpu_hz(o.pll, o.gpu0), m.writes.into_inner())
        };
        let ((half, a), (full, b)) = (run(GPU0_DIV), run(GPU0_DIV_FULL));
        assert_eq!((half, full), (Some(216_000_000), Some(432_000_000)));
        let differ: Vec<_> = a.iter().zip(&b).filter(|(x, y)| x != y).collect();
        assert_eq!(differ, [(&(CCU_BASE + GPU0_CLK, GPU0_VALUE), &(CCU_BASE + GPU0_CLK, GPU0_GATE))]);
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn a_pll_that_does_not_lock_leaves_the_gpu_in_reset_and_unclocked() {
        let m = Regs::new(&[(CCU_BASE + GPU0_CLK, 0)], None);
        let (why, o) = gpu_up(&m, Bases::PHYS, &mut |_| {}).unwrap_err();
        assert_eq!(why, GpuUpRefusal::PllNoLock(PLL_GPU_VALUE));
        assert_eq!(o.lock_us, 0);
        // no gpu0 write (its gate was closed) and no reset or bus gate write
        assert_eq!(*m.writes.borrow(), [(PRCM_BASE + PPU_GPU, 0), (CCU_BASE + PLL_GPU, PLL_GPU_VALUE)]);
    }

    #[test]
    fn the_watchdog_intervals_are_linux_s_map() {
        let want =
            [(1, 1), (2, 2), (6, 6), (7, 7), (8, 7), (9, 8), (10, 8), (12, 9), (14, 10), (15, 11), (16, 11), (60, 11)];
        for (s, v) in want {
            assert_eq!(wdt_interval(s), v, "{s} s");
        }
        assert_eq!(wdt_interval(WDT_MAX_S), WDT_INTV_16S);
    }

    /// What a MODE write may do to a running count, which the manual leaves
    /// open: restart it, compare the time run so far with the new interval, or
    /// end only when the two are equal (an interval already past is missed).
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum ModeWrite {
        Restarts,
        Compares,
        Misses,
    }

    /// When a watchdog resets the SoC, in ms, given its writes (when, register
    /// offset, value) in order; `None`: never.
    fn resets_at(kind: ModeWrite, writes: &[(u32, usize, u32)]) -> Option<u32> {
        let (mut from, mut mode) = (0, 0);
        // each write, and at last the end of time
        for w in writes.iter().map(Some).chain([None]) {
            let ms = match mode >> WDT_MODE_INTV_SHIFT & 0xf {
                0 => 500,
                0xb => 16_000,
                n => panic!("interval {n}"),
            };
            if mode & WDT_MODE_EN != 0 && w.is_none_or(|w| from + ms <= w.0) {
                return Some(from + ms);
            }
            let &(t, reg, v) = w?;
            match reg {
                WDT_CTRL => from = t,
                WDT_MODE => {
                    let past = v & WDT_MODE_EN != 0 && v >> WDT_MODE_INTV_SHIFT & 0xf == 0 && t > from + 500;
                    mode = v;
                    match kind {
                        ModeWrite::Restarts => from = t,
                        ModeWrite::Compares if past => return Some(t),
                        // past it: nothing before the counter wraps
                        ModeWrite::Misses if past => mode = 0,
                        _ => (),
                    }
                }
                _ => (),
            }
        }
        None
    }

    /// The run's end leaves the armed watchdog alone, and that resets the SoC
    /// 16 s after the arming whatever a MODE write does. BL31's reset (CFG,
    /// MODE 1, no restart) does so only under two of the three readings.
    #[test]
    fn the_end_does_not_depend_on_what_a_mode_write_does() {
        for kind in [ModeWrite::Restarts, ModeWrite::Compares, ModeWrite::Misses] {
            let m = Regs::new(&[], None);
            wdt_arm(&m, WDT_BASE, 16);
            let mut w: Vec<_> = m.writes.borrow().iter().map(|&(a, v)| (1, a - WDT_BASE, v)).collect();
            assert_eq!(resets_at(kind, &w), Some(16_001), "{kind:?}");
            w.extend([(901, WDT_CFG, 1), (901, WDT_MODE, 1)]);
            let bl31 = [Some(1401), Some(901), None][kind as usize];
            assert_eq!(resets_at(kind, &w), bl31, "{kind:?}");
        }
    }

    /// A run of `lifetime_s` whose main loop says it is alive every
    /// `every_ms` until `stuck_ms`, and does nothing about its end: when the
    /// SoC resets.
    fn a_run_resets_at(lifetime_s: u32, every_ms: u32, stuck_ms: u32) -> u32 {
        let m = Regs::new(&[], None);
        wdt_arm(&m, WDT_BASE, 16);
        let mut w: Vec<_> = m.writes.borrow().iter().map(|&(a, v)| (0, a - WDT_BASE, v)).collect();
        for t in (0..stuck_ms).step_by(every_ms as usize) {
            let n = m.writes.borrow().len();
            let alive = wdt_alive(&m, WDT_BASE, t.into(), lifetime_s);
            assert_eq!(alive, lifetime_s == 0 || t < lifetime_s * 1000);
            w.extend(m.writes.borrow()[n..].iter().map(|&(a, v)| (t, a - WDT_BASE, v)));
        }
        resets_at(ModeWrite::Misses, &w).unwrap()
    }

    /// Past 16 s only while the loop lives, never past the lifetime and one
    /// interval, and within one interval of the loop's last sign of life.
    #[test]
    fn a_run_lasts_as_long_as_its_loop_and_no_longer_than_its_lifetime() {
        assert_eq!(a_run_resets_at(40, 100, 100_000), 39_900 + 16_000);
        assert_eq!(a_run_resets_at(300, 17, 20_000), 19_992 + 16_000);
        // a loop slower than the interval is a stuck one
        assert_eq!(a_run_resets_at(300, 16_001, 100_000), 16_000);
        // no lifetime: the arming alone
        assert_eq!(a_run_resets_at(0, 100, 100_000), 16_000);
    }

    #[test]
    fn the_watchdog_is_armed_interval_restart_function_enable() {
        // a MODE and CFG left with other bits
        let m = Regs::new(&[(WDT_BASE + WDT_MODE, 0x30), (WDT_BASE + WDT_CFG, 0x2)], None);
        assert_eq!(wdt_arm(&m, WDT_BASE, 16), 0xb1);
        assert_eq!(
            *m.writes.borrow(),
            [
                (WDT_BASE + WDT_MODE, 0xb0),
                (WDT_BASE + WDT_CTRL, 0x14af),
                (WDT_BASE + WDT_CFG, 0x1),
                (WDT_BASE + WDT_MODE, 0xb1),
            ]
        );
        // armed again as it runs: the count restarted, MODE and CFG not touched
        let n = m.writes.borrow().len();
        assert_eq!(wdt_arm(&m, WDT_BASE, 16), 0xb1);
        assert_eq!(m.writes.borrow()[n..], [(WDT_BASE + WDT_CTRL, 0x14af)]);
        // another interval is a full arming
        assert_eq!(wdt_arm(&m, WDT_BASE, 5), 0x51);
        assert_eq!(m.writes.borrow().len(), n + 5);
        wdt_feed(&m, WDT_BASE);
        assert_eq!(m.writes.borrow().last(), Some(&(WDT_BASE + WDT_CTRL, 0x14af)));
        wdt_stop(&m, WDT_BASE);
        assert_eq!(m.writes.borrow().last(), Some(&(WDT_BASE + WDT_MODE, 0)));
    }
}
