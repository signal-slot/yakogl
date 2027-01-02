// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the H618 has around its display blocks: where they are, their PLLs,
//! clocks, resets and bus gates in the CCU, the SRAM the display engine
//! borrows, the HDMI PHY's wrapper, and the rule that no display register is
//! touched while its block is closed ([`Guard`]).
//!
//! The chain is soc::h618_display_chain; its design and the reasons are in
//! docs/notes/orange-pi-zero-2w-hdmi.md. Facts: the Allwinner H616 User
//! Manual 1.0 ("UM"), chapter 3.3 for the CCU; Linux v6.18 (GPL-2.0-only or
//! GPL-2.0+: facts and file:line only, nothing transcribed), `ccu-sun50i-h616.c`
//! drivers/clk/sunxi-ng/, `sunxi_sram.c` drivers/soc/sunxi/,
//! `sun8i_hdmi_phy.c` drivers/gpu/drm/sun4i/; the block addresses from
//! Armbian's patch `0041` "h616: Add display pipeline"; the values as the golden
//! dump of the running board has them.

use crate::errno::ETIMEDOUT;
use crate::ip::sun_de33;
use crate::mmio::Mmio;
use crate::soc::h618::{CCU_BASE, PLL_ENABLE, PLL_LOCK, PLL_LOCK_ENABLE, PLL_OUTPUT_ENABLE};
use core::cell::Cell;

/// The system control block; its word [`SRAM_C`] is all that is used of it.
pub const SYSCFG_BASE: usize = 0x0300_0000;
/// `SUNXI_SRAM_..._REG` 0x04, bit 24: who has SRAM C, 1 the CPU, 0 the
/// display engine (sunxi_sram.c:79-80).
pub const SRAM_C: usize = SYSCFG_BASE + 0x04;
pub const SRAM_C_CPU: u32 = 1 << 24;

/// The DE33: its clock block, mixer 0's global block and blender, and the
/// channels of mixer 0: video 0, interface 6 and 7. Channel n is at
/// 0x01100000 + n x 0x20000 + 0x1000, its scaler 0x3000 above that.
pub const DE_CLK: usize = 0x0100_8000;
pub const DE_TOP: usize = 0x0100_8100;
pub const DE_BLEND: usize = 0x0128_1000;
pub const DE_VI0: usize = 0x0110_1000;
pub const DE_UI6: usize = 0x011c_1000;
pub const DE_UI7: usize = 0x011e_1000;
/// Interface channel 6, Linux's primary plane on mixer 0.
pub const PRIMARY: sun_de33::Channel = sun_de33::Channel { regs: DE_UI6, scaler: 0x011c_4000, port: 1 };
pub const TCON_TOP: usize = 0x0651_0000;
pub const TCON_TV0: usize = 0x0651_5000;
/// The DesignWare HDMI controller, byte registers, and the PHY's wrapper.
pub const HDMI: usize = 0x0600_0000;
pub const HDMI_PHY: usize = 0x0601_0000;

/// The CCU's display words, by offset (ccu-sun50i-h616.c:134-216, :295-300,
/// :608-684; UM 3.3.5).
pub mod ccu {
    pub const PLL_VIDEO0: usize = 0x040;
    pub const PLL_DE: usize = 0x060;
    pub const DE_CLK: usize = 0x600;
    pub const DE_BGR: usize = 0x60c;
    pub const HDMI_CLK: usize = 0xb00;
    pub const HDMI_SLOW_CLK: usize = 0xb04;
    pub const HDMI_BGR: usize = 0xb1c;
    pub const TCON_TOP_BGR: usize = 0xb5c;
    pub const TCON_TV0_CLK: usize = 0xb80;
    pub const TCON_TV_BGR: usize = 0xb9c;
    /// A clock's gate.
    pub const GATE: u32 = 1 << 31;
    /// A bus gate; the first and (HDMI's "sub") second reset, released when
    /// set.
    pub const BUS: u32 = 1 << 0;
    pub const RST: u32 = 1 << 16;
    pub const RST_SUB: u32 = 1 << 17;
}

/// PLL_VIDEO0 at 24 MHz x 99 / 2 = 1188 MHz (its "4X" output; the clocks below
/// take 1X, 297 MHz) and PLL_DE at 24 MHz x 25 = 600 MHz: N - 1 in bits 15:8,
/// the input divider - 1 in bit 1. Both without the bits that switch the PLL.
pub const PLL_VIDEO0_FACTORS: u32 = 0x0000_6202;
pub const PLL_DE_FACTORS: u32 = 0x0000_1800;
const PLL_ON: u32 = PLL_ENABLE | PLL_LOCK_ENABLE | PLL_OUTPUT_ENABLE;
/// 297 MHz, the parent of the HDMI and the TCON clock.
pub const VIDEO0_1X_HZ: u32 = 297_000_000;

/// The lock wait, and the wait after it before a PLL is used (UM 3.3.3.5
/// step 5: 20 us).
pub const PLL_POLL_US: u32 = 20;
pub const PLL_POLLS: u32 = 500;
pub const PLL_SETTLE_US: u32 = 20;
/// Between a clock or a reset and the first access behind it. No document
/// gives a figure; Linux waits for nothing. It is thousands of bus cycles.
pub const GATE_SETTLE_US: u32 = 10;

/// One PLL from off to usable (UM 3.3.3.5: the factors, the enable, the lock
/// detector, the lock, 20 us), its output opened last (3.3.3.4 step 6). The
/// microseconds to lock, or `-ETIMEDOUT` with the output left closed.
fn pll_on(m: &impl Mmio, reg: usize, factors: u32, delay_us: &mut impl FnMut(u32)) -> Result<u32, i32> {
    m.write32(reg, factors);
    m.write32(reg, factors | PLL_ENABLE);
    m.write32(reg, factors | PLL_ENABLE | PLL_LOCK_ENABLE);
    for i in 0..PLL_POLLS {
        if m.read32(reg) & PLL_LOCK != 0 {
            delay_us(PLL_SETTLE_US);
            m.write32(reg, factors | PLL_ON);
            return Ok(i * PLL_POLL_US);
        }
        delay_us(PLL_POLL_US);
    }
    Err(-ETIMEDOUT)
}

/// PLL_VIDEO0 and, for the display engine, PLL_DE. The lock times in
/// microseconds. Only while no clock that uses them is open.
pub fn plls_on(m: &impl Mmio, de: bool, delay_us: &mut impl FnMut(u32)) -> Result<[u32; 2], i32> {
    let video = pll_on(m, CCU_BASE + ccu::PLL_VIDEO0, PLL_VIDEO0_FACTORS, delay_us)?;
    let de = if de { pll_on(m, CCU_BASE + ccu::PLL_DE, PLL_DE_FACTORS, delay_us)? } else { 0 };
    Ok([video, de])
}

/// Both PLLs off (UM 3.3.3.6: the enable, then the lock detector).
pub fn plls_off(m: &impl Mmio) {
    for reg in [CCU_BASE + ccu::PLL_VIDEO0, CCU_BASE + ccu::PLL_DE] {
        m.modify32(reg, PLL_ENABLE, 0);
        m.modify32(reg, PLL_LOCK_ENABLE, 0);
    }
}

/// The TCON's and the HDMI's clock word for a pixel clock: 297 MHz divided by
/// 1 to 16 (`_SUNXI_CCU_M_WITH_MUX_GATE`: the divider - 1 in bits 3:0, parent
/// 0). `None` for a clock that is not such a quotient.
pub fn pixel_clock_word(hz: u32) -> Option<u32> {
    let div = VIDEO0_1X_HZ.checked_div(hz)?;
    ((1..=16).contains(&div) && div * hz == VIDEO0_1X_HZ).then(|| ccu::GATE | (div - 1))
}

fn bgr(m: &impl Mmio, reg: usize, bits: u32, on: bool) {
    m.modify32(CCU_BASE + reg, bits, if on { bits } else { 0 });
}

/// The display engine's clock from PLL_DE, undivided, its reset released, its
/// bus gate opened.
pub fn de_clock_on(m: &impl Mmio, delay_us: &mut impl FnMut(u32)) {
    bgr(m, ccu::DE_BGR, ccu::RST, true);
    m.write32(CCU_BASE + ccu::DE_CLK, ccu::GATE);
    bgr(m, ccu::DE_BGR, ccu::BUS, true);
    delay_us(GATE_SETTLE_US);
}

/// TCON TOP, TCON TV0 and HDMI: per block the reset, the clock, the bus gate,
/// the order Linux's drivers get there in. The HDMI's slow clock runs its DDC
/// and PHY I2C engines (24 MHz, parent 0).
pub fn output_clocks_on(m: &impl Mmio, pixel: u32, delay_us: &mut impl FnMut(u32)) {
    bgr(m, ccu::TCON_TOP_BGR, ccu::RST, true);
    bgr(m, ccu::TCON_TOP_BGR, ccu::BUS, true);
    bgr(m, ccu::TCON_TV_BGR, ccu::RST, true);
    m.write32(CCU_BASE + ccu::TCON_TV0_CLK, pixel);
    bgr(m, ccu::TCON_TV_BGR, ccu::BUS, true);
    bgr(m, ccu::HDMI_BGR, ccu::RST | ccu::RST_SUB, true);
    m.write32(CCU_BASE + ccu::HDMI_CLK, pixel);
    m.write32(CCU_BASE + ccu::HDMI_SLOW_CLK, ccu::GATE);
    bgr(m, ccu::HDMI_BGR, ccu::BUS, true);
    delay_us(GATE_SETTLE_US);
}

/// Every display block closed: the bus gate first, so that nothing can reach
/// a block without a clock, then the clocks, then the resets asserted.
pub fn clocks_off(m: &impl Mmio) {
    let bgrs = [
        (ccu::HDMI_BGR, ccu::RST | ccu::RST_SUB),
        (ccu::TCON_TV_BGR, ccu::RST),
        (ccu::TCON_TOP_BGR, ccu::RST),
        (ccu::DE_BGR, ccu::RST),
    ];
    for (reg, _) in bgrs {
        bgr(m, reg, ccu::BUS, false);
    }
    for reg in [ccu::HDMI_SLOW_CLK, ccu::HDMI_CLK, ccu::TCON_TV0_CLK, ccu::DE_CLK] {
        m.modify32(CCU_BASE + reg, ccu::GATE, 0);
    }
    for (reg, rst) in bgrs {
        bgr(m, reg, rst, false);
    }
}

/// SRAM C to the display engine, its line buffer (`sunxi_sram_claim`). What
/// the word read before.
pub fn sram_to_de(m: &impl Mmio) -> u32 {
    let v = m.read32(SRAM_C);
    m.write32(SRAM_C, v & !SRAM_C_CPU);
    v
}

/// The PHY wrapper's `REXT_CTRL`: the reference resistor on, then the upper
/// half to 80C0 (`sun50i_hdmi_phy_init_h6`, sun8i_hdmi_phy.c:413-422).
pub const PHY_REXT_CTRL: usize = HDMI_PHY + 0x04;
pub fn phy_wrapper_on(m: &impl Mmio) {
    m.modify32(PHY_REXT_CTRL, 1 << 31, 1 << 31);
    m.modify32(PHY_REXT_CTRL, 0xffff_0000, 0x80c0_0000);
}

// ---- the rule ----

/// A group of registers behind one set of gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// The CCU and the system control block: always there.
    Always,
    /// The DE33's own clock block.
    DeClk,
    /// Everything else in the DE33 that mixer 0 uses.
    De,
    TconTop,
    TconTv0,
    /// The HDMI controller and the PHY's wrapper.
    Hdmi,
}

/// The block of an address, `None` for one the display code has no business
/// with.
pub fn block_of(addr: usize) -> Option<Block> {
    Some(match addr & !0xfff {
        CCU_BASE | SYSCFG_BASE => Block::Always,
        DE_CLK if addr < DE_TOP => Block::DeClk,
        DE_CLK | DE_BLEND | DE_VI0 | DE_UI6 | DE_UI7 | 0x011c_4000 => Block::De,
        TCON_TOP => Block::TconTop,
        TCON_TV0 => Block::TconTv0,
        a if (HDMI..HDMI + 0x5000).contains(&a) || a == HDMI_PHY => Block::Hdmi,
        _ => return None,
    })
}

/// Whether `block` answers: its bus gate open, its resets released, its
/// clocks running from a locked PLL. Reads the CCU, and for [`Block::De`] the
/// DE33's clock block once that is open.
pub fn is_open(m: &impl Mmio, block: Block) -> bool {
    let has = |reg: usize, bits: u32| m.read32(CCU_BASE + reg) & bits == bits;
    let pll = |reg: usize| has(reg, PLL_ON | PLL_LOCK);
    match block {
        Block::Always => true,
        Block::DeClk => has(ccu::DE_BGR, ccu::RST | ccu::BUS) && has(ccu::DE_CLK, ccu::GATE) && pll(ccu::PLL_DE),
        Block::De => {
            use sun_de33::clk::{BUS, MIXER0, MOD, RESET};
            is_open(m, Block::DeClk) && [RESET, MOD, BUS].iter().all(|r| m.read32(DE_CLK + r) & MIXER0 != 0)
        }
        Block::TconTop => has(ccu::TCON_TOP_BGR, ccu::RST | ccu::BUS),
        Block::TconTv0 => {
            has(ccu::TCON_TV_BGR, ccu::RST | ccu::BUS) && has(ccu::TCON_TV0_CLK, ccu::GATE) && pll(ccu::PLL_VIDEO0)
        }
        Block::Hdmi => {
            has(ccu::HDMI_BGR, ccu::RST | ccu::RST_SUB | ccu::BUS)
                && has(ccu::HDMI_CLK, ccu::GATE)
                && has(ccu::HDMI_SLOW_CLK, ccu::GATE)
                && pll(ccu::PLL_VIDEO0)
        }
    }
}

/// Register access that first reads whether the block is open. A closed
/// block's access is not made (a read gives 0) and is remembered: on this SoC
/// an access behind a closed gate can stop the bus, and whether the watchdog
/// gets the SoC out of that is not known. The chain asks [`Guard::refused`]
/// after every stage and stops.
pub struct Guard<M> {
    m: M,
    refused: Cell<Option<usize>>,
}

impl<M: Mmio> Guard<M> {
    pub fn new(m: M) -> Guard<M> {
        Guard { m, refused: Cell::new(None) }
    }
    /// The first address refused since the last call.
    pub fn refused(&self) -> Option<usize> {
        self.refused.take()
    }
    /// Whether the block answers now.
    pub fn open(&self, block: Block) -> bool {
        is_open(&self.m, block)
    }
    fn may(&self, addr: usize) -> bool {
        let ok = block_of(addr).is_some_and(|b| self.open(b));
        if !ok && self.refused.get().is_none() {
            self.refused.set(Some(addr));
        }
        ok
    }
}

impl<M: Mmio> Mmio for Guard<M> {
    fn read32(&self, addr: usize) -> u32 {
        if self.may(addr) {
            self.m.read32(addr)
        } else {
            0
        }
    }
    fn write32(&self, addr: usize, val: u32) {
        if self.may(addr) {
            self.m.write32(addr, val)
        }
    }
    fn read8(&self, addr: usize) -> u8 {
        if self.may(addr) {
            self.m.read8(addr)
        } else {
            0
        }
    }
    fn write8(&self, addr: usize, val: u8) {
        if self.may(addr) {
            self.m.write8(addr, val)
        }
    }
    fn read64(&self, addr: usize) -> u64 {
        if self.may(addr) {
            self.m.read64(addr)
        } else {
            0
        }
    }
    fn write64(&self, addr: usize, val: u64) {
        if self.may(addr) {
            self.m.write64(addr, val)
        }
    }
}

// ---- the dump ----

/// A run of registers of the golden dump's list: address, how many, bytes
/// each, name.
pub type DumpRange = (usize, usize, usize, &'static str);

/// The registers the golden dumps have, in their order: safe to read on an
/// open block (docs/notes/orange-pi-zero-2w-hdmi.md, "The golden dump").
pub const DUMP: [DumpRange; 52] = [
    (0x0300_1040, 1, 4, "ccu_pll_video0"),
    (0x0300_1048, 1, 4, "ccu_pll_video1"),
    (0x0300_1050, 1, 4, "ccu_pll_video2"),
    (0x0300_1060, 1, 4, "ccu_pll_de"),
    (0x0300_1140, 2, 4, "ccu_pll_video0_pattern"),
    (0x0300_1160, 2, 4, "ccu_pll_de_pattern"),
    (0x0300_1600, 1, 4, "ccu_de_clk"),
    (0x0300_160c, 1, 4, "ccu_de_bgr"),
    (0x0300_17bc, 1, 4, "ccu_iommu_bgr"),
    (0x0300_1b00, 1, 4, "ccu_hdmi_clk"),
    (0x0300_1b04, 1, 4, "ccu_hdmi_slow_clk"),
    (0x0300_1b10, 1, 4, "ccu_hdmi_cec_clk"),
    (0x0300_1b1c, 1, 4, "ccu_hdmi_bgr"),
    (0x0300_1b5c, 1, 4, "ccu_display_if_top_bgr"),
    (0x0300_1b80, 1, 4, "ccu_tcon_tv0_clk"),
    (0x0300_1b9c, 1, 4, "ccu_tcon_tv_bgr"),
    (0x0300_1c40, 1, 4, "ccu_hdcp_clk"),
    (0x0300_1c4c, 1, 4, "ccu_hdcp_bgr"),
    (0x0300_0004, 1, 4, "syscfg_sram_c_owner"),
    (0x0100_8000, 3, 4, "de33_clk_gates_resets"),
    (0x0100_8024, 3, 4, "de33_plane_map"),
    (0x0100_8100, 4, 4, "de33_top0"),
    (0x0128_1000, 20, 4, "de33_mixer0_blend_pipes"),
    (0x0128_1080, 10, 4, "de33_mixer0_blend_route_size_mode"),
    (0x0128_10b0, 2, 4, "de33_mixer0_blend_colorkey"),
    (0x0128_10fc, 2, 4, "de33_mixer0_blend_outctl_csc"),
    (0x0110_1000, 1, 4, "de33_vi_ch0_attr"),
    (0x011c_1000, 7, 4, "de33_ui_ch6_layer0"),
    (0x011c_1080, 3, 4, "de33_ui_ch6_haddr_ovlsize"),
    (0x011c_4000, 1, 4, "de33_ui_ch6_scaler_ctrl"),
    (0x011e_1000, 1, 4, "de33_ui_ch7_attr"),
    (0x0651_0000, 1, 4, "tcon_top_tv_setup"),
    (0x0651_001c, 2, 4, "tcon_top_port_sel_gate_src"),
    (0x0651_5000, 3, 4, "tcon_tv0_gctl_gint"),
    (0x0651_5040, 1, 4, "tcon_tv0_src_ctl"),
    (0x0651_5088, 9, 4, "tcon_tv0_io_ctl_timing"),
    (0x0651_50f0, 4, 4, "tcon_tv0_io1_ecc_debug"),
    (0x0651_5100, 1, 4, "tcon_tv0_ceu_ctl"),
    (0x0651_51f0, 1, 4, "tcon_tv0_safe_period"),
    (0x0651_5300, 1, 4, "tcon_tv0_fill_ctl"),
    (0x0651_5330, 5, 4, "tcon_tv0_data_io_pixeldepth"),
    (0x0601_0000, 2, 4, "hdmi_phy_wrapper_dbg_rext"),
    (0x0601_0010, 2, 4, "hdmi_phy_wrapper_read_en_unscramble"),
    (0x0600_0000, 8, 1, "dw_hdmi_id_config"),
    (0x0600_0200, 8, 1, "dw_hdmi_video_sampler"),
    (0x0600_0800, 5, 1, "dw_hdmi_video_packetizer"),
    (0x0600_1000, 32, 1, "dw_hdmi_frame_composer"),
    (0x0600_10e0, 2, 1, "dw_hdmi_fc_prconf_scrambler"),
    (0x0600_10e3, 1, 1, "dw_hdmi_fc_packet_tx_en"),
    (0x0600_1200, 1, 1, "dw_hdmi_fc_dbgforce"),
    (0x0600_3000, 5, 1, "dw_hdmi_phy_conf0_tst_stat0"),
    (0x0600_4000, 8, 1, "dw_hdmi_main_controller"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{FHD1080_60, HD720_60};

    #[test]
    fn the_pixel_clocks_are_297_mhz_divided() {
        assert_eq!(pixel_clock_word(HD720_60.pixel_clock_hz), Some(0x8000_0003));
        assert_eq!(pixel_clock_word(FHD1080_60.pixel_clock_hz), Some(0x8000_0001));
        assert_eq!((pixel_clock_word(154_000_000), pixel_clock_word(0)), (None, None));
        assert_eq!(24_000_000 / 2 * ((PLL_VIDEO0_FACTORS >> 8) + 1) / 4, VIDEO0_1X_HZ);
    }

    #[test]
    fn every_dumped_register_has_a_block() {
        for (addr, n, width, name) in DUMP {
            assert!(block_of(addr).is_some(), "{name}");
            assert_eq!(block_of(addr), block_of(addr + (n - 1) * width), "{name}");
        }
        for foreign in [0x0180_0000, 0x0300_9000, 0x0101_0000, 0x0600_5000, 0x0652_0000] {
            assert_eq!(block_of(foreign), None, "{foreign:#x}");
        }
    }
}
