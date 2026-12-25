// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! VIDEO_PLL1 of the i.MX 8M Nano CCM_ANALOG: the dividers for a requested
//! pixel clock, and the sequence that programs them.
//!
//! Sources (`docs/notes/imx8mn-display-path.md`, section (c), "Video PLL";
//! "K:" is Linux v6.12, `drivers/clk/imx/`):
//! - Registers (base `0x3036_0000`, RM 5.1.8.11-14): `GEN_CTRL` 0x28,
//!   `FDIV_CTL0` 0x2C, `FDIV_CTL1` 0x30. `GEN_CTRL`: `PLL_LOCK` 31,
//!   `PLL_EXT_BYPASS` 16, `PLL_CLKE` 13, `PLL_RST` 9 (active low),
//!   `PLL_BYPASS` 4, `PLL_REF_CLK_SEL` 1:0; reset value 0x0000_2010.
//!   `FDIV_CTL0`: m 21:12, p 9:4, s 2:0; `FDIV_CTL1`: k 15:0 (signed).
//!   (K:clk-pll14xx.c:20-31 puts CLKE at bit 11; the RM and the 8MP's golden
//!   `GEN_CTRL` 0x8000_2200 put it at 13, as here: the same block, the
//!   i.MX 8M Plus's `anatop.rs`, runs with bit 13.)
//! - Formula (K:clk-pll14xx.c:104-116, `imx_1443x_pll`):
//!   `FOUT = (m + k/65536) x 24 MHz / (p x 2^s)`, m 64..=1023, p 1..=63,
//!   s 0..=6, k -32768..=32767. The reference is 24 MHz (`PLL_REF_CLK_SEL` 0).
//! - The rates Linux knows for this PLL (K:clk-pll14xx.c:62-67): 1039.5 MHz
//!   (m 173, p 2, s 1, k 16384), 650 MHz (325, 3, 2, 0), 594 MHz
//!   (198, 2, 2, 0), 519.75 MHz (173, 2, 2, 16384). The pixel clock plan
//!   below prefers them, because the PLL has run at those on the board.
//! - The pixel root divides the PLL by 1..=64 (`TARGET_ROOT` `POST_PODF`,
//!   see [`super::disp_clk`]).
//!
//! Not in the sources: the VCO range of this PLL, so [`pll_divs`] does not
//! search p and s; it uses the pairs of Linux's table (p 2, s 2 up to
//! 700 MHz and p 2, s 1 above) and [`plan_pixel_clock`] stays inside the
//! table's rates, 500 MHz to 1039.5 MHz. The programming order (bypass, hold
//! reset, write the dividers, 3 us, release, wait for lock, clear bypass,
//! open the output) is the 8MP's `anatop.rs` with the bypass held during the
//! lock, as K:clk-pll14xx.c's `pll14xx_prepare` does; the lock wait is
//! bounded at 1 ms.

use crate::env::Env;
use crate::errno::{EINVAL, ETIMEDOUT};
use crate::mmio::Mmio;

/// CCM_ANALOG base (RM memory map; display-path note section (c)).
pub const ANATOP_BASE: usize = 0x3036_0000;
pub const GEN_CTRL: usize = 0x28;
pub const FDIV_CTL0: usize = 0x2C;
pub const FDIV_CTL1: usize = 0x30;

pub const PLL_LOCK: u32 = 1 << 31;
pub const PLL_EXT_BYPASS: u32 = 1 << 16;
pub const PLL_CLKE: u32 = 1 << 13;
pub const PLL_RST: u32 = 1 << 9;
pub const PLL_BYPASS: u32 = 1 << 4;
pub const PLL_REF_CLK_SEL: u32 = 0b11;

const MAIN_MASK: u32 = 0x3ff << 12;
const PRE_MASK: u32 = 0x3f << 4;
const POST_MASK: u32 = 0x7;
const DSM_MASK: u32 = 0xffff;

/// FIN, the 24 MHz reference.
pub const FIN_HZ: u64 = 24_000_000;
/// Bound on the lock wait, us.
pub const LOCK_POLL_US: u32 = 1000;

/// The PLL rates of Linux's `imx_pll1443x_tbl`, which the pixel plan prefers.
pub const KNOWN_RATES_HZ: [u32; 4] = [594_000_000, 650_000_000, 519_750_000, 1_039_500_000];
/// The window the plan's fallback stays in: the table's lowest and highest.
pub const PLAN_MIN_HZ: u32 = 500_000_000;
pub const PLAN_MAX_HZ: u32 = 1_039_500_000;
/// Largest divider of the pixel root (`POST_PODF` is 6 bits, divide by n+1).
pub const MAX_ROOT_DIV: u32 = 64;

/// The dividers of the PLL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Divs {
    pub m: u32,
    pub p: u32,
    pub s: u32,
    pub k: i32,
}

impl Divs {
    pub fn valid(self) -> bool {
        (64..=1023).contains(&self.m) && (1..=63).contains(&self.p) && self.s <= 6 && (-32768..=32767).contains(&self.k)
    }

    /// `FOUT` in Hz, rounded down.
    pub fn rate_hz(self) -> u64 {
        let num = FIN_HZ as i128 * (i128::from(self.m) * 65536 + i128::from(self.k));
        let den = 65536i128 * i128::from(self.p) * (1i128 << self.s);
        (num / den) as u64
    }

    pub fn fdiv_ctl0(self) -> u32 {
        ((self.m << 12) & MAIN_MASK) | ((self.p << 4) & PRE_MASK) | (self.s & POST_MASK)
    }

    pub fn fdiv_ctl1(self) -> u32 {
        (self.k as u32) & DSM_MASK
    }

    pub fn decode(ctl0: u32, ctl1: u32) -> Divs {
        Divs {
            m: (ctl0 & MAIN_MASK) >> 12,
            p: (ctl0 & PRE_MASK) >> 4,
            s: ctl0 & POST_MASK,
            k: i32::from((ctl1 & DSM_MASK) as u16 as i16),
        }
    }
}

/// The dividers for a PLL output of `hz`: p 2, s 2 (s 1 above 700 MHz), m
/// and k from the formula rounded to the nearest 1/65536, a k above 32767
/// folded into the next m (as K:clk-pll14xx.c:118-126 clamps it; folding is
/// exact instead).
pub fn pll_divs(hz: u32) -> Result<Divs, i32> {
    let (p, s) = (2u32, if hz > 700_000_000 { 1u32 } else { 2 });
    let scaled = (u64::from(hz) * u64::from(p << s) * 65536 + FIN_HZ / 2) / FIN_HZ;
    let mut m = (scaled >> 16) as u32;
    let mut k = (scaled & 0xffff) as i32;
    if k > 32767 {
        k -= 65536;
        m += 1;
    }
    let d = Divs { m, p, s, k };
    if hz == 0 || !d.valid() {
        return Err(-EINVAL);
    }
    Ok(d)
}

/// What a pixel clock needs: the PLL rate and the root's divider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelPlan {
    pub pll_hz: u32,
    /// `pixel = pll / div`, `div` 1..=[`MAX_ROOT_DIV`] (`POST_PODF = div - 1`).
    pub div: u32,
    pub divs: Divs,
}

/// Choose the PLL rate and root divider for `pixel_hz`. First a rate of
/// [`KNOWN_RATES_HZ`] that `pixel_hz` divides exactly (59.4 MHz and
/// 148.5 MHz both give 594 MHz, /10 and /4); else the smallest divider
/// that puts the PLL in [`PLAN_MIN_HZ`]..=[`PLAN_MAX_HZ`] (the pixel clock
/// is then `pll / div` of the nearest-rounded PLL rate).
pub fn plan_pixel_clock(pixel_hz: u32) -> Result<PixelPlan, i32> {
    if pixel_hz == 0 {
        return Err(-EINVAL);
    }
    let mk =
        |pll_hz: u32, div: u32| -> Result<PixelPlan, i32> { Ok(PixelPlan { pll_hz, div, divs: pll_divs(pll_hz)? }) };
    for pll in KNOWN_RATES_HZ {
        if pll % pixel_hz == 0 && pll / pixel_hz <= MAX_ROOT_DIV {
            return mk(pll, pll / pixel_hz);
        }
    }
    for div in 1..=MAX_ROOT_DIV {
        if let Some(pll) = pixel_hz.checked_mul(div) {
            if (PLAN_MIN_HZ..=PLAN_MAX_HZ).contains(&pll) {
                return mk(pll, div);
            }
        }
    }
    Err(-EINVAL)
}

/// The rate the PLL's output runs at, read from the registers; `None` when
/// it is not running from the reference (locked, out of reset, output open,
/// no bypass) or the dividers are out of range.
pub fn running_rate(m: &impl Mmio, base: usize) -> Option<u32> {
    let g = m.read32(base + GEN_CTRL);
    let on = PLL_LOCK | PLL_RST | PLL_CLKE;
    if g & on != on || g & (PLL_BYPASS | PLL_EXT_BYPASS | PLL_REF_CLK_SEL) != 0 {
        return None;
    }
    let d = Divs::decode(m.read32(base + FDIV_CTL0), m.read32(base + FDIV_CTL1));
    if !d.valid() {
        return None;
    }
    u32::try_from(d.rate_hz()).ok()
}

/// Program VIDEO_PLL1 to the dividers `d`; `Ok(true)` when it was already
/// running at them and nothing was written.
///
/// Order: bypass on, reference 24 MHz, reset held, output closed; dividers;
/// 3 us; reset released; wait for lock (`-ETIMEDOUT` after 1 ms, the PLL
/// then stays bypassed); bypass off; output open.
pub fn program(m: &impl Mmio, base: usize, env: &impl Env, d: Divs) -> Result<bool, i32> {
    if !d.valid() {
        return Err(-EINVAL);
    }
    let (gen, ctl0, ctl1) = (base + GEN_CTRL, base + FDIV_CTL0, base + FDIV_CTL1);
    if running_rate(m, base).is_some()
        && m.read32(ctl0) & (MAIN_MASK | PRE_MASK | POST_MASK) == d.fdiv_ctl0()
        && m.read32(ctl1) & DSM_MASK == d.fdiv_ctl1()
    {
        return Ok(true);
    }
    let hold = (m.read32(gen) & !(PLL_LOCK | PLL_RST | PLL_CLKE | PLL_EXT_BYPASS | PLL_REF_CLK_SEL)) | PLL_BYPASS;
    m.write32(gen, hold);
    m.write32(ctl0, (m.read32(ctl0) & !(MAIN_MASK | PRE_MASK | POST_MASK)) | d.fdiv_ctl0());
    m.write32(ctl1, (m.read32(ctl1) & !DSM_MASK) | d.fdiv_ctl1());
    env.busy_wait_us(3);
    m.write32(gen, hold | PLL_RST);
    let mut locked = false;
    for _ in 0..LOCK_POLL_US {
        if m.read32(gen) & PLL_LOCK != 0 {
            locked = true;
            break;
        }
        env.busy_wait_us(1);
    }
    if !locked {
        return Err(-ETIMEDOUT);
    }
    m.write32(gen, (hold | PLL_RST) & !PLL_BYPASS);
    m.write32(gen, (hold | PLL_RST | PLL_CLKE) & !PLL_BYPASS);
    Ok(false)
}

/// Run VIDEO_PLL1 at `plan`'s rate.
pub fn set_for_plan(m: &impl Mmio, base: usize, env: &impl Env, plan: &PixelPlan) -> Result<bool, i32> {
    program(m, base, env, plan.divs)
}

#[cfg(test)]
pub(crate) mod fake {
    //! A register file that records writes and answers `PLL_LOCK` once
    //! `PLL_RST` is written as 1 (unless `no_lock`).
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct Fake {
        pub regs: RefCell<BTreeMap<usize, u32>>,
        pub log: RefCell<Vec<(usize, u32)>>,
        pub no_lock: bool,
    }

    impl Fake {
        pub fn poke(&self, a: usize, v: u32) {
            self.regs.borrow_mut().insert(a, v);
        }
        pub fn peek(&self, a: usize) -> u32 {
            self.regs.borrow().get(&a).copied().unwrap_or(0)
        }
        pub fn writes(&self) -> Vec<(usize, u32)> {
            self.log.borrow().clone()
        }
    }

    impl Mmio for Fake {
        fn read32(&self, a: usize) -> u32 {
            self.peek(a)
        }
        fn write32(&self, a: usize, v: u32) {
            self.log.borrow_mut().push((a, v));
            let mut v = v & !PLL_LOCK;
            if a == ANATOP_BASE + GEN_CTRL && v & PLL_RST != 0 && !self.no_lock {
                v |= PLL_LOCK;
            }
            self.regs.borrow_mut().insert(a, v);
        }
        fn read8(&self, _: usize) -> u8 {
            0
        }
        fn write8(&self, _: usize, _: u8) {}
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Fake;
    use super::*;
    use crate::model::TestEnv;

    #[test]
    fn the_formula_on_linux_table_rows() {
        let r = |m, p, s, k| Divs { m, p, s, k }.rate_hz();
        assert_eq!(r(173, 2, 1, 16384), 1_039_500_000);
        assert_eq!(r(325, 3, 2, 0), 650_000_000);
        assert_eq!(r(198, 2, 2, 0), 594_000_000);
        assert_eq!(r(173, 2, 2, 16384), 519_750_000);
        assert_eq!(Divs::decode(0x000a_d021, 0xc000).k, -16384);
    }

    #[test]
    fn pixel_clocks_59_4_and_148_5_mhz() {
        let a = plan_pixel_clock(59_400_000).unwrap();
        assert_eq!((a.pll_hz, a.div), (594_000_000, 10));
        assert_eq!(a.divs, Divs { m: 198, p: 2, s: 2, k: 0 });
        assert_eq!((a.divs.fdiv_ctl0(), a.divs.fdiv_ctl1()), (0x000c_6022, 0));
        assert_eq!(a.divs.rate_hz() / 10, 59_400_000);
        let b = plan_pixel_clock(148_500_000).unwrap();
        assert_eq!((b.pll_hz, b.div, b.divs), (594_000_000, 4, a.divs));
        assert_eq!(b.divs.rate_hz() / 4, 148_500_000);
    }

    #[test]
    fn other_clocks_fall_back_inside_the_window() {
        // 25.175 MHz is no divisor of a known rate: x20 = 503.5 MHz
        let p = plan_pixel_clock(25_175_000).unwrap();
        assert_eq!((p.pll_hz, p.div), (503_500_000, 20));
        assert!(p.divs.valid());
        assert!((p.divs.rate_hz() as i64 - 503_500_000).abs() <= 400);
        // 1039.5 MHz known rate with s 1
        let q = plan_pixel_clock(1_039_500_000).unwrap();
        assert_eq!((q.div, q.divs), (1, Divs { m: 173, p: 2, s: 1, k: 16384 }));
        assert_eq!(plan_pixel_clock(0), Err(-EINVAL));
        assert_eq!(plan_pixel_clock(1_000_000), Err(-EINVAL)); // x64 < 500 MHz
    }

    #[test]
    fn program_order_from_the_reset_value() {
        let f = Fake::default();
        let e = TestEnv::default();
        f.poke(ANATOP_BASE + GEN_CTRL, 0x0000_2010); // RM reset: CLKE, BYPASS
        let plan = plan_pixel_clock(59_400_000).unwrap();
        assert_eq!(set_for_plan(&f, ANATOP_BASE, &e, &plan), Ok(false));
        let g = ANATOP_BASE + GEN_CTRL;
        assert_eq!(
            f.writes(),
            vec![
                (g, 0x0000_0010),                       // bypass, reset held, output closed
                (ANATOP_BASE + FDIV_CTL0, 0x000c_6022), // m 198, p 2, s 2
                (ANATOP_BASE + FDIV_CTL1, 0),
                (g, 0x0000_0210), // reset released, still bypassed
                (g, 0x0000_0200), // lock seen: bypass off
                (g, 0x0000_2200), // output open
            ]
        );
        assert_eq!(*e.waited_us.borrow(), 3);
        assert_eq!(f.peek(g), 0x8000_2200);
        assert_eq!(running_rate(&f, ANATOP_BASE), Some(594_000_000));
        // a second call writes nothing
        let n = f.writes().len();
        assert_eq!(set_for_plan(&f, ANATOP_BASE, &e, &plan), Ok(true));
        assert_eq!(f.writes().len(), n);
        // a different rate reprograms
        let b = plan_pixel_clock(1_039_500_000).unwrap();
        assert_eq!(set_for_plan(&f, ANATOP_BASE, &e, &b), Ok(false));
        assert_eq!(f.peek(ANATOP_BASE + FDIV_CTL0), 0x000a_d021);
        assert_eq!(f.peek(ANATOP_BASE + FDIV_CTL1), 0x4000);
    }

    #[test]
    fn no_lock_times_out_and_stays_bypassed() {
        let f = Fake { no_lock: true, ..Default::default() };
        let e = TestEnv::default();
        let d = pll_divs(594_000_000).unwrap();
        assert_eq!(program(&f, ANATOP_BASE, &e, d), Err(-ETIMEDOUT));
        assert!(*e.waited_us.borrow() >= u64::from(LOCK_POLL_US));
        assert_eq!(f.peek(ANATOP_BASE + GEN_CTRL) & (PLL_BYPASS | PLL_CLKE), PLL_BYPASS);
    }

    #[test]
    fn running_rate_checks_lock_reset_gate_bypass() {
        let f = Fake::default();
        let g = ANATOP_BASE + GEN_CTRL;
        f.poke(ANATOP_BASE + FDIV_CTL0, 0x000c_6022);
        f.poke(g, 0x8000_2200);
        assert_eq!(running_rate(&f, ANATOP_BASE), Some(594_000_000));
        for bad in [0x8000_2210, 0x8001_2200, 0x0000_2200, 0x8000_0200, 0x8000_2000, 0x8000_2201] {
            f.poke(g, bad);
            assert_eq!(running_rate(&f, ANATOP_BASE), None, "{bad:#x}");
        }
    }
}
