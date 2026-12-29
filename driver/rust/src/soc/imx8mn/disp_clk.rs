// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano display chain's clock roots and gates, DISPLAY_BLK_CTRL
//! and the I2C2 clock (the ADV7535's bus).
//!
//! Sources (`docs/notes/imx8mn-display-path.md` sections (c) and (d); "K:" is
//! Linux v6.12): CCM base `0x3038_0000`; a root's `TARGET_ROOT` is at
//! `0x8000 + 0x80 x slice` and holds `ENABLE` 28, `MUX` 26:24, `PRE_PODF`
//! 18:16 and `POST_PODF` 5:0, both dividers n+1 (K:clk-imx8mn.c uses these
//! offsets as literals, `:452-453,473,487,513-514`; the field positions are
//! those of the 8MP's golden dump, `soc::imx8mp::ccm`). The gate `CCGRn` is
//! at `0x4000 + 0x10 n`, its set register at +4, `SETTING0` 1:0 = 11
//! "needed all the time" (K:clk-imx8mn.c:541 `i2c2_root_clk` at 0x4180 =
//! CCGR24, `:576-579` the four display roots at 0x45d0 = CCGR93, one shared
//! gate). The roots, their sources and rates are the note's table; the
//! rates are the board's device tree's (`imx8mn-nxp-display.dtsi`).
//!
//! DISPLAY_BLK_CTRL (`0x32E2_8000`): `SFT_RSTN_CSR` 0x00, `CLK_EN_CSR` 0x04.
//! The eLCDIF's bits are 4 and 5 in both, the bus bit 8
//! (K:imx8m-blk-ctrl.c:643-644, :685-704). The release order is the generic
//! power-on of K:imx8m-blk-ctrl.c:85-137: bus clock on, bus reset released
//! and 5 us ([`bus_release`], the bus notifier `imx8mn_disp_power_notifier`,
//! :594-617); reset bits cleared; (upstream
//! clocks on: [`enable_display_roots`], before this); clock bits set; the
//! GPC domain up (the caller's closure, the DISPMIX/lcdif PGC is not here);
//! 5 us; reset bits set.
//!
//! The block is inside DISPMIX: an access with that domain off hangs the bus
//! (a read at U-Boot's prompt did, tools/cts/log/2026-12-28-imx8mn-display-
//! b5b51ed7). DISPMIX's own handshake in turn needs the bus bit, so
//! `display::gpc::power_up` runs [`bus_release`] once the domain has power and
//! before it waits for the acknowledge; [`lcdif_release`] finds the bit set.
//!
//! Not here: the DSIM's bits 0 and 1 and the D-PHY reset bit 17 (same
//! sequence, other masks), the `LCDIF_ARCACHE_CTRL` hurry levels
//! (K:imx8m-blk-ctrl.c:707), the GPC. The PLLs the roots take as source
//! (SYS_PLL1, SYS_PLL2) are the boot loader's; this module does not check
//! them, [`super::video_pll`] programs VIDEO_PLL1.

use super::video_pll::{self, PixelPlan};
use crate::env::Env;
use crate::errno::EINVAL;
use crate::mmio::Mmio;

/// CCM base.
pub const CCM_BASE: usize = 0x3038_0000;
/// DISPLAY_BLK_CTRL base.
pub const DISPLAY_BLK_CTRL_BASE: usize = 0x32E2_8000;

pub const SFT_RSTN_CSR: usize = 0x00;
pub const CLK_EN_CSR: usize = 0x04;
/// eLCDIF reset and clock bits (pixel domain 4, APB side 5).
pub const LCDIF_BITS: u32 = (1 << 4) | (1 << 5);
/// The block bus' reset and clock bit.
pub const BUS_BIT: u32 = 1 << 8;
/// "Wait for reset to propagate" (K:imx8m-blk-ctrl.c:121,687), us.
pub const RESET_PROPAGATE_US: u32 = 5;

const ROOT_ENABLE: u32 = 1 << 28;
const ROOT_MUX_SHIFT: u32 = 24;
const ROOT_MUX_MASK: u32 = 0x7 << ROOT_MUX_SHIFT;
const ROOT_PRE_SHIFT: u32 = 16;
const ROOT_PRE_MASK: u32 = 0x7 << ROOT_PRE_SHIFT;
const ROOT_POST_MASK: u32 = 0x3f;
const ROOT_FIELDS: u32 = ROOT_ENABLE | ROOT_MUX_MASK | ROOT_PRE_MASK | ROOT_POST_MASK;
const CCGR_SETTING0: u32 = 0b11;

/// One clock root's setting: slice number, source (`MUX` value), and the
/// two dividers as the divide-by values (1 = undivided).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Root {
    pub slice: u32,
    pub mux: u32,
    pub pre_div: u32,
    pub post_div: u32,
    /// The rate it gives when the source runs at its nominal rate, Hz.
    pub nominal_hz: u32,
}

impl Root {
    pub const fn offset(self) -> usize {
        0x8000 + 0x80 * self.slice as usize
    }

    /// The `TARGET_ROOT` word: enabled, `mux`, dividers.
    pub const fn word(self) -> u32 {
        ROOT_ENABLE | (self.mux << ROOT_MUX_SHIFT) | ((self.pre_div - 1) << ROOT_PRE_SHIFT) | (self.post_div - 1)
    }
}

/// DISPLAY_AXI_CLK_ROOT: SYS_PLL2 (1000 MHz, `MUX` 1) / 2 = 500 MHz.
pub const DISP_AXI: Root = Root { slice: 20, mux: 1, pre_div: 1, post_div: 2, nominal_hz: 500_000_000 };
/// DISPLAY_APB_CLK_ROOT: SYS_PLL1 (800 MHz, `MUX` 2) / 4 = 200 MHz.
pub const DISP_APB: Root = Root { slice: 21, mux: 2, pre_div: 1, post_div: 4, nominal_hz: 200_000_000 };
/// MIPI_DSI_CORE_CLK_ROOT: SYS_PLL1_DIV3 (`MUX` 1), 266 MHz.
pub const DSI_CORE: Root = Root { slice: 118, mux: 1, pre_div: 1, post_div: 1, nominal_hz: 266_666_666 };
/// DISPLAY_DSI_PHY_REF_CLK_ROOT: 24M (`MUX` 0) / 2 = 12 MHz.
pub const DSI_PHY_REF: Root = Root { slice: 119, mux: 0, pre_div: 1, post_div: 2, nominal_hz: 12_000_000 };
/// I2C2_CLK_ROOT: 24M (`MUX` 0) undivided. Linux leaves the root at its
/// reset source; 24 MHz needs no PLL and keeps `imx_i2c`'s divider table
/// in range for 100 and 400 kHz.
pub const I2C2: Root = Root { slice: 91, mux: 0, pre_div: 1, post_div: 1, nominal_hz: 24_000_000 };
/// DISPLAY_PIXEL_CLK_ROOT's slice and `MUX` value of VIDEO_PLL (001).
pub const DISP_PIXEL_SLICE: u32 = 74;
pub const DISP_PIXEL_MUX_VIDEO_PLL: u32 = 1;

/// CCGR93: the four display roots' shared gate.
pub const CCGR_DISPLAY: u32 = 93;
/// CCGR24: `I2C2_ROOT`.
pub const CCGR_I2C2: u32 = 24;

/// The pixel root for `plan` (VIDEO_PLL / `plan.div`, the post divider).
pub const fn pixel_root(plan: &PixelPlan) -> Root {
    Root {
        slice: DISP_PIXEL_SLICE,
        mux: DISP_PIXEL_MUX_VIDEO_PLL,
        pre_div: 1,
        post_div: plan.div,
        nominal_hz: plan.pll_hz / plan.div,
    }
}

/// Write the root's `TARGET_ROOT` (the Target Interface switches it
/// cleanly, see `soc::imx8mp::ccm`). A root already at that word is not
/// written; `Ok(true)` when it was written.
pub fn set_root(m: &impl Mmio, ccm: usize, r: Root) -> Result<bool, i32> {
    if r.pre_div == 0 || r.pre_div > 8 || r.post_div == 0 || r.post_div > 64 || r.mux > 7 {
        return Err(-EINVAL);
    }
    let a = ccm + r.offset();
    let was = m.read32(a);
    if was & ROOT_FIELDS == r.word() {
        return Ok(false);
    }
    m.write32(a, (was & !ROOT_FIELDS) | r.word());
    Ok(true)
}

/// Open clock gate `CCGRn` for domain 0 through its set register; a gate
/// already open is not written. `Ok(true)` when it was written.
pub fn open_gate(m: &impl Mmio, ccm: usize, n: u32) -> Result<bool, i32> {
    if n > 100 {
        return Err(-EINVAL);
    }
    let g = ccm + 0x4000 + 0x10 * n as usize;
    if m.read32(g) & CCGR_SETTING0 == CCGR_SETTING0 {
        return Ok(false);
    }
    m.write32(g + 4, CCGR_SETTING0);
    Ok(true)
}

/// The display clocks: VIDEO_PLL1 for `pixel_hz` ([`video_pll::plan_pixel_clock`]),
/// then the roots (AXI, APB, DSI core, DSI PHY reference, pixel), then the
/// shared gate CCGR93; roots before their gate, the PLL before the pixel
/// root. `ana` is CCM_ANALOG's base, `ccm` the CCM's. Returns the plan.
pub fn enable_display_roots(
    m: &impl Mmio,
    ccm: usize,
    ana: usize,
    env: &impl Env,
    pixel_hz: u32,
) -> Result<PixelPlan, i32> {
    let plan = video_pll::plan_pixel_clock(pixel_hz)?;
    video_pll::set_for_plan(m, ana, env, &plan)?;
    for r in [DISP_AXI, DISP_APB, DSI_CORE, DSI_PHY_REF, pixel_root(&plan)] {
        set_root(m, ccm, r)?;
    }
    open_gate(m, ccm, CCGR_DISPLAY)?;
    Ok(plan)
}

/// The I2C2 root and its gate CCGR24 (root first); returns the root's rate,
/// the `clock_hz` of `imx_i2c`'s init.
pub fn enable_i2c2(m: &impl Mmio, ccm: usize) -> Result<u32, i32> {
    set_root(m, ccm, I2C2)?;
    open_gate(m, ccm, CCGR_I2C2)?;
    Ok(I2C2.nominal_hz)
}

/// The block bus' clock on and its reset released (bit 8 of both registers),
/// then the propagation wait, in Linux's order (K:imx8m-blk-ctrl.c:604-613).
/// The other bits are kept: a warm start has them set. DISPMIX must have power
/// (module text).
pub fn bus_release(m: &impl Mmio, blk: usize, env: &impl Env) {
    m.modify32(blk + CLK_EN_CSR, BUS_BIT, BUS_BIT);
    m.modify32(blk + SFT_RSTN_CSR, BUS_BIT, BUS_BIT);
    env.busy_wait_us(RESET_PROPAGATE_US);
}

/// Release the eLCDIF in DISPLAY_BLK_CTRL (bits 4 and 5), in Linux's order
/// (module text). The display roots and CCGR93 must be on
/// ([`enable_display_roots`]). `power_up` brings the DISPMIX/lcdif GPC
/// domain up at the point Linux does; its error is returned with the block
/// still in reset.
pub fn lcdif_release(
    m: &impl Mmio,
    blk: usize,
    env: &impl Env,
    power_up: impl FnOnce() -> Result<(), i32>,
) -> Result<(), i32> {
    bus_release(m, blk, env);
    // the block into reset, its clocks on, the domain up
    m.modify32(blk + SFT_RSTN_CSR, LCDIF_BITS, 0);
    m.modify32(blk + CLK_EN_CSR, LCDIF_BITS, LCDIF_BITS);
    power_up()?;
    env.busy_wait_us(RESET_PROPAGATE_US);
    m.modify32(blk + SFT_RSTN_CSR, LCDIF_BITS, LCDIF_BITS);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::video_pll::{fake::Fake, ANATOP_BASE, GEN_CTRL};
    use super::*;
    use crate::model::TestEnv;

    #[test]
    fn root_offsets_and_words_match_linux_and_the_note() {
        assert_eq!(DISP_AXI.offset(), 0x8a00);
        assert_eq!(DISP_APB.offset(), 0x8a80);
        assert_eq!(DSI_CORE.offset(), 0xbb00);
        assert_eq!(DSI_PHY_REF.offset(), 0xbb80);
        assert_eq!(I2C2.offset(), 0xad80);
        assert_eq!(pixel_root(&video_pll::plan_pixel_clock(59_400_000).unwrap()).offset(), 0xa500);
        assert_eq!(DISP_AXI.word(), 0x1100_0001);
        assert_eq!(DISP_APB.word(), 0x1200_0003);
        assert_eq!(DSI_PHY_REF.word(), 0x1000_0001);
        let p = pixel_root(&video_pll::plan_pixel_clock(59_400_000).unwrap());
        assert_eq!((p.word(), p.nominal_hz), (0x1100_0009, 59_400_000));
        let p = pixel_root(&video_pll::plan_pixel_clock(148_500_000).unwrap());
        assert_eq!((p.word(), p.nominal_hz), (0x1100_0003, 148_500_000));
    }

    #[test]
    fn display_clocks_order_pll_roots_gate() {
        let f = Fake::default();
        let e = TestEnv::default();
        f.poke(ANATOP_BASE + GEN_CTRL, 0x2010);
        let plan = enable_display_roots(&f, CCM_BASE, ANATOP_BASE, &e, 148_500_000).unwrap();
        assert_eq!((plan.pll_hz, plan.div), (594_000_000, 4));
        let w = f.writes();
        let at = |a: usize| w.iter().position(|x| x.0 == a).unwrap();
        let last_pll = w.iter().rposition(|x| x.0 == ANATOP_BASE + GEN_CTRL).unwrap();
        let roots = [0x8a00, 0x8a80, 0xbb00, 0xbb80, 0xa500].map(|o| at(CCM_BASE + o));
        assert!(roots.windows(2).all(|p| p[0] < p[1]), "roots in the stated order");
        assert!(last_pll < roots[0], "the PLL runs before any root");
        let gate = at(CCM_BASE + 0x45d4);
        assert!(roots[4] < gate, "the gate after the roots");
        assert_eq!(w[gate].1, 0b11);
        assert_eq!(f.peek(CCM_BASE + 0xa500), 0x1100_0003);
        assert_eq!(f.peek(CCM_BASE + 0x8a00), 0x1100_0001);
        // nothing is written twice
        let n = f.writes().len();
        f.poke(CCM_BASE + 0x45d0, 0b11); // the gate reads back open
        enable_display_roots(&f, CCM_BASE, ANATOP_BASE, &e, 148_500_000).unwrap();
        assert_eq!(f.writes().len(), n);
        // the 59.4 MHz clock only moves the PLL's divider in the root
        enable_display_roots(&f, CCM_BASE, ANATOP_BASE, &e, 59_400_000).unwrap();
        assert_eq!(f.peek(CCM_BASE + 0xa500), 0x1100_0009);
        assert_eq!(f.writes().len(), n + 1);
    }

    #[test]
    fn i2c2_root_then_gate() {
        let f = Fake::default();
        assert_eq!(enable_i2c2(&f, CCM_BASE), Ok(24_000_000));
        assert_eq!(f.writes(), vec![(CCM_BASE + 0xad80, 0x1000_0000), (CCM_BASE + 0x4184, 0b11)]);
    }

    #[test]
    fn lcdif_release_order() {
        let f = Fake::default();
        let e = TestEnv::default();
        let b = DISPLAY_BLK_CTRL_BASE;
        f.poke(b + SFT_RSTN_CSR, 0x1); // other blocks' bits are kept
        f.poke(b + CLK_EN_CSR, 0x1);
        let mut order = Vec::new();
        lcdif_release(&f, b, &e, || {
            order.push(f.writes().len());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            f.writes(),
            vec![
                (b + CLK_EN_CSR, 0x101),           // bus clock
                (b + SFT_RSTN_CSR, 0x101),         // bus reset released
                (b + SFT_RSTN_CSR, 0x101 & !0x30), // lcdif into reset
                (b + CLK_EN_CSR, 0x131),           // lcdif clocks on
                (b + SFT_RSTN_CSR, 0x131),         // reset released after the domain is up
            ]
        );
        assert_eq!(order, vec![4], "the GPC step sits between clock enable and reset release");
        assert_eq!(*e.waited_us.borrow(), 10);
    }

    #[test]
    fn a_failed_power_up_leaves_the_block_in_reset() {
        let f = Fake::default();
        let e = TestEnv::default();
        let b = DISPLAY_BLK_CTRL_BASE;
        assert_eq!(lcdif_release(&f, b, &e, || Err(-5)), Err(-5));
        assert_eq!(f.peek(b + SFT_RSTN_CSR) & LCDIF_BITS, 0);
        assert_eq!(f.peek(b + CLK_EN_CSR) & LCDIF_BITS, LCDIF_BITS);
    }
}
