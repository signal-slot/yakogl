// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Synopsys DesignWare HDMI TX controller with its own HDMI 2.0 TX PHY
//! ("gen 2", `CONFIG2_ID` 0xf3), as the Allwinner H616 family carries it: an
//! HDMI-mode picture, RGB 8 bits, limited range. [`super::dw_hdmi_tx`] is the
//! same controller for a DVI-mode picture through a foreign PHY and has what
//! both share: the registers, the frame composer's timing, the status.
//!
//! Register names and bits are NXP's ([`super::dw_hdmi_tx::regs`]). What is
//! written, in which order and with which waits are facts from Linux
//! v6.18 (GPL-2.0+: facts and file:line only, nothing transcribed):
//! `dw-hdmi.c` and `dw-hdmi.h` are drivers/gpu/drm/bridge/synopsys/, the PHY's
//! values for this SoC are Armbian's patch "Add support for H616 HDMI PHY"
//! (`0039`, to sun8i_hdmi_phy.c). The order is `dw_hdmi_setup`'s
//! (dw-hdmi.c:2239-2330): composer, PHY, video path, AVI InfoFrame,
//! packetizer, colour space converter, sampler, TMDS reset.
//!
//! HDMI mode and not DVI, because that is what the golden dump of the running
//! board shows (docs/notes/orange-pi-zero-2w-hdmi.md): the sink is told the
//! mode's VIC and that the RGB is limited range, and the converter scales the
//! framebuffer's full range to it, `dw_hdmi_setup`'s choice for a CTA-861 mode.
//!
//! Left at reset: the interrupt mutes (`ih_mute` 03h; nothing here uses an
//! interrupt), DDC, audio, HDCP, CEC.

use super::dw_hdmi_tx::regs::{colorspaceconverter as csc, framecomposer as fc, identification as id, interrupt as ih};
use super::dw_hdmi_tx::regs::{
    maincontroller as mc, phyconfiguration as phy, videopacketizer as vp, videosampler as vs,
};
use super::dw_hdmi_tx::{
    fits, input_timing, invidconf, rd, wr, FRAMECOMPOSER, IDENTIFICATION, INTERRUPT, MAINCONTROLLER, PHYCONFIGURATION,
    VIDEOPACKETIZER, VIDEOSAMPLER,
};
use crate::errno::{EINVAL, EIO, ETIMEDOUT};
use crate::mmio::{field, Mmio};
use crate::video::VideoMode;

/// The colour space converter's offset from the controller's base
/// (`HDMI_CSC_CFG` 0x4100, dw-hdmi.h:464).
pub const COLORSPACECONVERTER: u32 = 0x4100;

/// `CONFIG2_ID` of the HDMI 2.0 TX PHY (`DW_HDMI_PHY_DWC_HDMI20_TX_PHY`,
/// include/drm/bridge/dw_hdmi.h:91): SVSRET, gen 2 (dw-hdmi.c,
/// `dw_hdmi_phys`).
pub const PHY_TYPE_HDMI20: u8 = 0xf3;

/// The PHY's address on the controller's own I2C master
/// (`HDMI_PHY_I2CM_SLAVE_ADDR_PHY_GEN2`, dw-hdmi.h:900).
pub const PHY_I2C_ADDR: u32 = 0x69;
/// `phy_conf0` SVSRET and `phy_tst0` TSTCLR, bit 5 of each; NXP's header
/// calls them spare (dw-hdmi.h, `HDMI_PHY_CONF0_SVSRET_MASK`,
/// `HDMI_PHY_TST0_TSTCLR_MASK`).
const SVSRET: u32 = phy::phy_conf0::SPARECTRL_MASK;
const TSTCLR: u32 = phy::phy_tst0::SPARE_4_MASK;
/// `HDMI_MC_HEACPHY_RST` (dw-hdmi.h:461): asserted before the PHY is written.
/// NXP's header does not have it. It reads 0 on the board.
pub const MC_HEACPHY_RST: u32 = MAINCONTROLLER + 0x07;

/// The bound of one PHY register write, in polls of [`I2C_POLL_US`]. Linux
/// polls every 1 ms for up to 1 s and goes on whatever came
/// (`hdmi_phy_wait_i2c_done`, dw-hdmi.c:1335-1347); a transfer that takes 10 ms
/// has failed, and here it stops the bring-up.
pub const I2C_POLLS: u32 = 200;
pub const I2C_POLL_US: u32 = 50;
/// The PHY's lock and unlock waits: 5 reads, 1 ms apart or longer
/// (dw-hdmi.c:1512-1518, :1547-1553).
pub const LOCK_POLLS: u32 = 10;
pub const LOCK_POLL_US: u32 = 1000;

/// One PHY register write.
pub type PhyReg = (u8, u16);

/// The PHY's registers for a TMDS clock, in the order they are written
/// (`hdmi_phy_configure_dwc_hdmi_3d_tx`, dw-hdmi.c:1575-1620): CPCE_CTRL,
/// GMPCTRL, CURRCTRL, PLLPHBYCTRL, MSM_CTRL (`CKO_SEL_FB_CLK`), TXTERM,
/// CKSYMTXCTRL, VLEVCTRL, CKCALCTRL (`OVERRIDE`). The values are the H616's
/// for 8 bits per colour (0039): Linux takes the first row whose clock is not
/// below the mode's; the two rows here cover the two modes. `None` above
/// 148.5 MHz and at or below 27 MHz, which have rows of their own there.
pub fn phy_regs(tmds_hz: u32) -> Option<[PhyReg; 9]> {
    let (cpce, curr) = match tmds_hz {
        27_000_001..=74_250_000 => (0x0072, 0x0013),
        74_250_001..=148_500_000 => (0x0051, 0x0019),
        _ => return None,
    };
    Some([
        (0x06, cpce),
        (0x15, 0x0003),
        (0x10, curr),
        (0x13, 0x0000),
        (0x17, 0x0006),
        (0x19, 0x0004),
        (0x09, 0x8019),
        (0x0e, 0x0290),
        (0x05, 0x8000),
    ])
}

/// The CTA-861 code of a mode for the AVI InfoFrame, 0 for one without.
pub fn vic(mode: &VideoMode) -> u8 {
    (1..=127).find(|&v| crate::video::cea_vic_mode(v).as_ref() == Some(mode)).unwrap_or(0)
}

/// `CONFIG2_ID`.
pub fn phy_type(m: &impl Mmio, base: usize) -> u8 {
    rd(m, base, IDENTIFICATION + id::CONFIG2_ID) as u8
}

/// `mask` of an 8-bit register to `val`.
fn md(m: &impl Mmio, base: usize, off: u32, mask: u32, val: u32) {
    let v = rd(m, base, off);
    wr(m, base, off, v & !mask | val & mask);
}

/// `fc_invidconf`: HDMI mode, the polarities, progressive.
fn invid(mode: &VideoMode) -> u32 {
    invidconf(mode) | fc::fc_invidconf::DVI_MODEZ_MASK
}

/// The frame composer: the input's mode and timing (`hdmi_av_composer`,
/// dw-hdmi.c:1979-2151). `-EINVAL` for a mode whose fields do not fit.
pub fn composer(m: &impl Mmio, base: usize, mode: &VideoMode) -> Result<(), i32> {
    mode.check()?;
    if !fits(mode) {
        return Err(-EINVAL);
    }
    wr(m, base, FRAMECOMPOSER + fc::FC_INVIDCONF, invid(mode));
    input_timing(m, base, mode);
    Ok(())
}

fn conf0(m: &impl Mmio, base: usize, mask: u32, on: bool) {
    md(m, base, PHYCONFIGURATION + phy::PHY_CONF0, mask, if on { mask } else { 0 });
}

fn locked(m: &impl Mmio, base: usize) -> bool {
    rd(m, base, PHYCONFIGURATION + phy::PHY_STAT0) & phy::phy_stat0::TX_PHY_LOCK_MASK != 0
}

/// Until the PHY's lock bit is `want`; the reads it took, or `None`.
fn wait_lock(m: &impl Mmio, base: usize, want: bool, delay_us: &mut impl FnMut(u32)) -> Option<u32> {
    for i in 0..LOCK_POLLS {
        if locked(m, base) == want {
            return Some(i);
        }
        delay_us(LOCK_POLL_US);
    }
    None
}

/// The PHY to low power (`dw_hdmi_phy_power_off`, dw-hdmi.c:1495-1527):
/// TXPWRON off, the lock bit seen to drop (at most [`LOCK_POLLS`] ms; PDDQ is
/// set either way), PDDQ on. Whether the lock dropped.
pub fn phy_power_off(m: &impl Mmio, base: usize, delay_us: &mut impl FnMut(u32)) -> bool {
    conf0(m, base, phy::phy_conf0::TXPWRON_MASK, false);
    let dropped = wait_lock(m, base, false, delay_us).is_some();
    conf0(m, base, phy::phy_conf0::PDDQ_MASK, true);
    dropped
}

/// One PHY register over the controller's I2C master
/// (`dw_hdmi_phy_i2c_write`, dw-hdmi.c:1349-1361).
fn phy_write(m: &impl Mmio, base: usize, (reg, val): PhyReg, delay_us: &mut impl FnMut(u32)) -> Result<(), i32> {
    use ih::ih_i2cmphy_stat0::{I2CMPHYDONE_MASK, I2CMPHYERROR_MASK};
    const STAT: u32 = INTERRUPT + ih::IH_I2CMPHY_STAT0;
    let p = |o: u32| PHYCONFIGURATION + o;
    wr(m, base, STAT, 0xff);
    wr(m, base, p(phy::PHY_I2CM_ADDRESS), u32::from(reg));
    wr(m, base, p(phy::PHY_I2CM_DATAO_1), u32::from(val >> 8));
    wr(m, base, p(phy::PHY_I2CM_DATAO_0), u32::from(val & 0xff));
    wr(m, base, p(phy::PHY_I2CM_OPERATION), phy::phy_i2cm_operation::WR_MASK);
    for _ in 0..I2C_POLLS {
        let s = rd(m, base, STAT) & (I2CMPHYDONE_MASK | I2CMPHYERROR_MASK);
        if s != 0 {
            wr(m, base, STAT, s);
            return if s & I2CMPHYERROR_MASK != 0 { Err(-EIO) } else { Ok(()) };
        }
        delay_us(I2C_POLL_US);
    }
    Err(-ETIMEDOUT)
}

/// What [`phy_init`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhyInit {
    /// Reads of the lock bit before it was set, in the second pass.
    pub lock_reads: u32,
    /// PHY registers acknowledged, both passes.
    pub acks: u32,
}

/// The PHY from any state to a locked PLL (`dw_hdmi_phy_init`,
/// dw-hdmi.c:1663-1680, and `hdmi_phy_configure`, :1622-1661), twice, as "HDMI
/// Phy spec says" (:1669). One pass: the controller drives the PHY's
/// interface, power off, SVSRET out of retention, the PHY's reset pulsed
/// (active high on a gen-2 PHY: it ends at 0), the slave address, the
/// registers, power on, lock.
///
/// The PHY's PLL runs from the pixel clock, so the TCON's clock must be on.
/// `-EINVAL` a clock without values, `-EIO` a register not acknowledged,
/// `-ETIMEDOUT` a transfer that did not end, or no lock.
pub fn phy_init(
    m: &impl Mmio,
    base: usize,
    tmds_hz: u32,
    delay_us: &mut impl FnMut(u32),
) -> Result<PhyInit, (i32, PhyInit)> {
    let mut o = PhyInit::default();
    let Some(regs) = phy_regs(tmds_hz) else { return Err((-EINVAL, o)) };
    let p = |r: u32| PHYCONFIGURATION + r;
    // done, nack and arbitration active high, `dw_hdmi_i2c_init` (:258-263)
    wr(m, base, p(phy::PHY_I2CM_INT), 0x08);
    wr(m, base, p(phy::PHY_I2CM_CTLINT), 0x88);
    for _ in 0..2 {
        conf0(m, base, phy::phy_conf0::SELDATAENPOL_MASK, true);
        conf0(m, base, phy::phy_conf0::SELDIPIF_MASK, false);
        // hot-plug and receiver sense: set on the board under Linux, which
        // never writes it; set here so that they do not depend on the reset
        conf0(m, base, phy::phy_conf0::ENHPDRXSENSE_MASK, true);
        phy_power_off(m, base, delay_us);
        conf0(m, base, SVSRET, true);
        wr(m, base, MAINCONTROLLER + mc::MC_PHYRSTZ, 1);
        wr(m, base, MAINCONTROLLER + mc::MC_PHYRSTZ, 0);
        wr(m, base, MC_HEACPHY_RST, 1);
        md(m, base, p(phy::PHY_TST0), TSTCLR, TSTCLR);
        wr(m, base, p(phy::PHY_I2CM_SLAVE), PHY_I2C_ADDR);
        md(m, base, p(phy::PHY_TST0), TSTCLR, 0);
        for r in regs {
            phy_write(m, base, r, delay_us).map_err(|e| (e, o))?;
            o.acks += 1;
        }
        conf0(m, base, phy::phy_conf0::TXPWRON_MASK, true);
        conf0(m, base, phy::phy_conf0::PDDQ_MASK, false);
        o.lock_reads = wait_lock(m, base, true, delay_us).ok_or((-ETIMEDOUT, o))?;
    }
    Ok(o)
}

/// The converter's coefficients, full-range RGB to limited range: rows A, B,
/// C of three factors and an offset (`csc_coeff_rgb_full_to_rgb_limited`,
/// dw-hdmi.c:84-88), for `csc_scale` 1.
pub const CSC_FULL_TO_LIMITED: [[u16; 4]; 3] = [[0x1b7c, 0, 0, 0x0020], [0, 0x1b7c, 0, 0x0020], [0, 0, 0x1b7c, 0x0020]];

/// Everything after the PHY: the pixel, TMDS and converter clocks opened one
/// at a time, the AVI InfoFrame, the packetizer bypassed (8 bits), the
/// converter, the sampler's RGB mapping, then the TMDS reset request and one
/// write of a frame composer register, without which the composer can keep a
/// missed write (`dw_hdmi_clear_overflow`, dw-hdmi.c:2195-2231).
pub fn video(m: &impl Mmio, base: usize, mode: &VideoMode) {
    let f = |o: u32| FRAMECOMPOSER + o;
    // dw_hdmi_enable_video_path, :2154-2192
    wr(m, base, f(fc::FC_CTRLDUR), 12);
    wr(m, base, f(fc::FC_EXCTRLDUR), 32);
    wr(m, base, f(fc::FC_EXCTRLSPAC), 1);
    wr(m, base, f(fc::FC_CH0PREAM), 0x0b);
    wr(m, base, f(fc::FC_CH1PREAM), 0x16);
    wr(m, base, f(fc::FC_CH2PREAM), 0x21);
    use mc::mc_clkdis::{CSCCLK_DISABLE_MASK, PIXELCLK_DISABLE_MASK, TMDSCLK_DISABLE_MASK};
    let mut off = CLKDIS_ALL;
    for on in [PIXELCLK_DISABLE_MASK, TMDSCLK_DISABLE_MASK, CSCCLK_DISABLE_MASK] {
        off &= !on;
        wr(m, base, MAINCONTROLLER + mc::MC_CLKDIS, off);
    }
    wr(m, base, MAINCONTROLLER + mc::MC_FLOWCTRL, mc::mc_flowctrl::FEED_THROUGH_OFF_MASK);

    // hdmi_config_AVI, :1762-1887: RGB, the active format present and "same
    // as the picture", 16:9, limited range, the VIC, no repetition, no bars
    use fc::fc_aviconf0::{ACTIVE_FORMAT_PRESENT_MASK, SCAN_INFORMATION_MASK};
    wr(m, base, f(fc::FC_AVICONF0), ACTIVE_FORMAT_PRESENT_MASK | field(SCAN_INFORMATION_MASK, 2));
    let shape = field(fc::fc_aviconf1::PICTURE_ASPECT_RATIO_MASK, 2) | 8;
    wr(m, base, f(fc::FC_AVICONF1), shape);
    wr(m, base, f(fc::FC_AVICONF2), field(fc::fc_aviconf2::QUANTIZATION_RANGE_MASK, 1));
    wr(m, base, f(fc::FC_AVIVID), u32::from(vic(mode)));
    wr(m, base, f(fc::FC_PRCONF), field(fc::fc_prconf::INCOMING_PR_FACTOR_MASK, 1));
    wr(m, base, f(fc::FC_AVICONF3), 0);
    for bar in 0..8 {
        wr(m, base, f(FC_AVIETB0 + bar), 0);
    }

    // hdmi_video_packetize, :1198-1321: colour depth 24, the packetizer
    // bypassed, no general control packet (only for deep colour)
    use vp::{vp_conf as c, vp_stuff as s};
    wr(m, base, VIDEOPACKETIZER + vp::VP_PR_CD, field(vp::vp_pr_cd::COLOR_DEPTH_MASK, 4));
    md(m, base, f(fc::FC_DATAUTO3), fc::fc_datauto3::GCP_AUTO_MASK, 0);
    let stuff = s::PR_STUFFING_MASK | s::PP_STUFFING_MASK | s::YCC422_STUFFING_MASK | s::IDEFAULT_PHASE_MASK;
    md(m, base, VIDEOPACKETIZER + vp::VP_STUFF, stuff, stuff);
    wr(m, base, VIDEOPACKETIZER + vp::VP_REMAP, 0);
    let out = c::OUTPUT_SELECTOR_0_MASK | c::OUTPUT_SELECTOR_1_MASK;
    let conf = out | c::BYPASS_SELECT_MASK | c::BYPASS_EN_MASK;
    md(m, base, VIDEOPACKETIZER + vp::VP_CONF, conf | c::PR_EN_MASK | c::PP_EN_MASK | c::YCC422_EN_MASK, conf);

    // hdmi_video_csc, :1155-1191, and the coefficients, :1111-1153
    wr(m, base, COLORSPACECONVERTER + csc::CSC_CFG, 0);
    let scale = csc::csc_scale::CSC_COLOR_DEPTH_MASK | csc::csc_scale::CSCSCALE_MASK;
    md(m, base, COLORSPACECONVERTER + csc::CSC_SCALE, scale, 1);
    for (row, at) in CSC_FULL_TO_LIMITED.iter().zip([csc::CSC_COEF_A1_MSB, csc::CSC_COEF_B1_MSB, csc::CSC_COEF_C1_MSB])
    {
        for (i, v) in (0u32..).zip(row) {
            wr(m, base, COLORSPACECONVERTER + at + 2 * i + 1, u32::from(v & 0xff));
            wr(m, base, COLORSPACECONVERTER + at + 2 * i, u32::from(v >> 8));
        }
    }

    // hdmi_video_sample, :1000-1066: RGB 4:4:4 8 bits; zeros while DE is low
    use vs::tx_instuffing as t;
    wr(m, base, VIDEOSAMPLER + vs::TX_INVID0, field(vs::tx_invid0::VIDEO_MAPPING_MASK, 1));
    let zeros = t::GYDATA_STUFFING_MASK | t::RCRDATA_STUFFING_MASK | t::BCBDATA_STUFFING_MASK;
    wr(m, base, VIDEOSAMPLER + vs::TX_INSTUFFING, zeros);
    for data in 2..8 {
        wr(m, base, VIDEOSAMPLER + data, 0);
    }

    wr(m, base, MAINCONTROLLER + mc::MC_SWRSTZREQ_1, 0xff & !mc::mc_swrstzreq_1::TMDSSWRST_REQ_MASK);
    wr(m, base, f(fc::FC_INVIDCONF), invid(mode));
}

/// `mc_clkdis` with every domain off.
pub const CLKDIS_ALL: u32 = 0x7f;
/// The AVI InfoFrame's bar bytes: `HDMI_FC_AVIETB0` to `AVISRB1`,
/// 0x101d-0x1024 (dw-hdmi.h).
const FC_AVIETB0: u32 = 0x1d;

/// The controller's clock domains off, after the PHY's power.
pub fn clocks_off(m: &impl Mmio, base: usize) {
    wr(m, base, MAINCONTROLLER + mc::MC_CLKDIS, CLKDIS_ALL);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{FHD1080_60, HD720_60, WUXGA_60_RB};

    #[test]
    fn the_phy_s_values_are_the_h616_s() {
        let r = phy_regs(74_250_000).unwrap();
        assert_eq!((r[0], r[2]), ((0x06, 0x72), (0x10, 0x13)));
        let r = phy_regs(148_500_000).unwrap();
        assert_eq!((r[0], r[2]), ((0x06, 0x51), (0x10, 0x19)));
        assert_eq!((phy_regs(27_000_000), phy_regs(148_500_001)), (None, None));
    }

    #[test]
    fn the_vic_is_cta_861_s() {
        assert_eq!((vic(&HD720_60), vic(&FHD1080_60), vic(&WUXGA_60_RB)), (4, 16, 0));
    }

    /// Full white and black through the converter are 235 and 16 of 255, with
    /// a factor of one at 0x2000 and the offset in half codes, which is what
    /// makes the table the limited range it is named for.
    #[test]
    fn the_converter_makes_limited_range() {
        let [f, _, _, o] = CSC_FULL_TO_LIMITED[0];
        let out = |v: u32| (v * u32::from(f) + 0x1000) / 0x2000 + u32::from(o) / 2;
        assert_eq!((out(0), out(255)), (16, 235));
    }
}
