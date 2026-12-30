// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano variant ([`IMX8MN`]): the register values [`attach_for`]
//! writes for the 800x800 panel's mode (its EDID, `ip::edid::wsd034`) and for 1920x1080@60, with the
//! PLL settings mode_fit.rs computes. Cross-check: Linux v6.12
//! drivers/gpu/drm/bridge/samsung-dsim.c, `imx8mm_dsi_driver_data` (shared by
//! the 8MM, 8MN and 8MP: `plltmr_reg` 0xa0, `pll_p_offset` 14, M 64-1023,
//! VCO 1050-2100 MHz), which is why only base, headroom, escape clock and the
//! D-PHY rows NXP's Linux writes are variant fields.

use super::mode_fit::{fit, IMX8MN_DSIM_REF_HZ};
use super::*;
use crate::ip::adv7535;
use crate::ip::edid::wsd034;
use crate::model::TestEnv;
use crate::video::FHD1080_60;
use core::cell::RefCell;
use std::collections::BTreeMap;

const LANES: u32 = 4;
const BASE: usize = IMX8MN.base;

/// A DSIM that is always ready: status reports the PLL stable, the reset
/// released and every lane in stop state; the rest is storage.
#[derive(Default)]
struct Dsim(RefCell<BTreeMap<usize, u32>>);

impl Mmio for Dsim {
    fn read32(&self, addr: usize) -> u32 {
        match addr - BASE {
            o if o == r::DSI_STATUS as usize => {
                r::dsi_status::PLLSTABLE_MASK
                    | r::dsi_status::SWRSTRLS_MASK
                    | r::dsi_status::STOPSTATECLK_MASK
                    | field(r::dsi_status::STOPSTATEDAT_MASK, 0xf)
            }
            o if o == r::DSI_SWRST as usize => 0,
            _ => self.0.borrow().get(&addr).copied().unwrap_or(0),
        }
    }
    fn write32(&self, addr: usize, val: u32) {
        self.0.borrow_mut().insert(addr, val);
    }
    fn read8(&self, addr: usize) -> u8 {
        panic!("8-bit read at {addr:#x}");
    }
    fn write8(&self, addr: usize, _val: u8) {
        panic!("8-bit write at {addr:#x}");
    }
}

impl Dsim {
    fn reg(&self, off: u32) -> u32 {
        self.0.borrow().get(&(BASE + off as usize)).copied().unwrap_or(0)
    }
}

/// A link running exactly mode_fit's lane rate on the 8MN's reference.
fn link(mode: VideoMode) -> (Link, super::mode_fit::Fit) {
    let f = fit(&mode, LANES, IMX8MN_DSIM_REF_HZ).unwrap();
    let l = Link {
        mode,
        lanes: LANES,
        pll_ref_hz: IMX8MN_DSIM_REF_HZ,
        lane_rate_hz: f.lane_rate_hz,
        esc_max_hz: 0,
        flags: adv7535::DSI_MODE_FLAGS,
    };
    (l, f)
}

#[test]
fn the_variant_is_the_nanos() {
    assert_eq!((IMX8MN.base, IMX8MN.margin_permille, IMX8MN.esc_default_hz), (0x32E1_0000, 0, 20_000_000));
    assert_eq!((IMX8MP.base, IMX8MP.margin_permille, IMX8MP.esc_default_hz), (0x32E6_0000, 25, 20_000_000));
}

#[test]
fn the_8mp_plan_is_the_old_plan() {
    let (l, _) = link(wsd034::MODE);
    assert_eq!(plan_for(&IMX8MP, &l), plan(&l));
    assert_eq!(min_lane_rate_for(&IMX8MP, 69_300_000, 4), min_lane_rate(69_300_000, 4));
    // the 8MP's headroom refuses what the 8MN runs at exactly 24 x pixel / lanes
    assert_eq!(plan(&l), Err(-EINVAL));
    assert!(plan_for(&IMX8MN, &l).is_ok());
}

/// 59.4 MHz, 800x800: 356.4 Mbit/s a lane, P 5 M 594 S 2 from 12 MHz.
#[test]
fn wsd034_800x800_registers() {
    let (l, f) = link(wsd034::MODE);
    assert_eq!((f.pms.p, f.pms.m, f.pms.s, f.pms.fout_hz), (5, 594, 2, 356_400_000));
    let d = Dsim::default();
    let env = TestEnv::default();
    let p = attach_for(&IMX8MN, &d, BASE, &env, &l).unwrap();
    assert_eq!(p.pms, f.pms);
    // byte clock 44.55 MHz; the escape prescaler NXP's sec-dsim.c gives it,
    // DIV_ROUND_UP(44550 kHz, 20000 kHz) = 3 (sec-dsim.c:1106-1108)
    assert_eq!((p.byte_hz, p.esc_div, p.esc_hz), (44_550_000, 3, 14_850_000));
    // blanking in byte clocks less 6: 68 -> 51, 200 -> 150, 32 -> 24 (x 0.75)
    assert_eq!((p.hfp, p.hbp, p.hsa), (45, 144, 18));
    // PllEn | PMS (P 5 << 14, M 594 << 4, S 2 << 1)
    assert_eq!(d.reg(r::DSI_PLLCTRL), 0x0081_6524);
    // 3000 PFD periods of 2.4 MHz at 200 MHz: 250000
    assert_eq!(d.reg(r::DSI_PLLTMR), 250_000);
    // CLKCTRL: TxRequestHsClk, EscClkEn, ByteClkEn, LaneEscClkEn clock + 4
    // data lanes (19-23), EscPrescaler 3: sec_mipi_dsim_config_clkctrl's word
    // (sec-dsim.c:1082-1111; its DPHY_SEL_1P5G and BYTECLKSRC are 0)
    assert_eq!(d.reg(r::DSI_CLKCTRL), 0x9 << 28 | 0x1f << 19 | 1 << 24 | 3);
    // CONFIG: video, sync pulses (27), no EoT (28), HSE (23), RGB888, 4 lanes:
    // the value the board's Linux has (issue #33916)
    assert_eq!(d.reg(r::DSI_CONFIG), 1 << 25 | 1 << 27 | 1 << 28 | 1 << 23 | 0b111 << 12 | 3 << 5 | 0x1f);
    assert_eq!(d.reg(r::DSI_CONFIG), 0x1a80_707f);
    assert_eq!(d.reg(r::DSI_MDRESOL), 800 << 16 | 800 | r::dsi_mdresol::MAINSTANDBY_MASK);
    assert_eq!(d.reg(r::DSI_MVPORCH), 16 << 16 | 80);
    // the board's Linux has the same three words for this mode (issue #33916)
    assert_eq!(d.reg(r::DSI_MHPORCH), 45 << 16 | 144);
    assert_eq!(d.reg(r::DSI_MHPORCH), 0x002d_0090);
    assert_eq!(d.reg(r::DSI_MSYNC), 4 << 22 | 18);
    assert_eq!(d.reg(r::DSI_MSYNC), 0x0100_0012);
    // lanes held until video_start
    assert!(is_held(&d, BASE));
    video_start(&d, BASE);
    assert!(!is_held(&d, BASE));
    let back = programmed_pms(&d, BASE, IMX8MN_DSIM_REF_HZ).unwrap();
    assert_eq!((back.p, back.m, back.s, back.fout_hz), (5, 594, 2, 356_400_000));
}

/// 148.5 MHz, 1920x1080@60: 891 Mbit/s a lane, P 2 M 297 S 1.
#[test]
fn fhd_1080p60_registers() {
    let (l, f) = link(FHD1080_60);
    assert_eq!((f.pms.p, f.pms.m, f.pms.s, f.pms.fout_hz), (2, 297, 1, 891_000_000));
    let d = Dsim::default();
    let env = TestEnv::default();
    let p = attach_for(&IMX8MN, &d, BASE, &env, &l).unwrap();
    assert_eq!(p.pms, f.pms);
    // byte clock 111.375 MHz, escape under 20 MHz needs /6 (18.56 MHz)
    assert_eq!((p.byte_hz, p.esc_div, p.esc_hz), (111_375_000, 6, 18_562_500));
    // 88 -> 66, 148 -> 111, 44 -> 33 byte clocks (x 0.75), less 6
    assert_eq!((p.hfp, p.hbp, p.hsa), (60, 105, 27));
    assert_eq!(d.reg(r::DSI_PLLCTRL), 0x0080_9292);
    assert_eq!(d.reg(r::DSI_PLLTMR), 100_000);
    assert_eq!(d.reg(r::DSI_CLKCTRL), 0x9 << 28 | 0x1f << 19 | 1 << 24 | 6);
    assert_eq!(d.reg(r::DSI_MDRESOL), 1080 << 16 | 1920 | r::dsi_mdresol::MAINSTANDBY_MASK);
    assert_eq!(d.reg(r::DSI_MVPORCH), 4 << 16 | 36);
    assert_eq!(d.reg(r::DSI_MHPORCH), 60 << 16 | 105);
    assert_eq!(d.reg(r::DSI_MSYNC), 5 << 22 | 27);
}

/// The panel's mode, 356.4 Mbit/s a lane on four lanes: the D-PHY words and
/// the escape clock NXP's Linux writes (nxp-imx/linux-imx lf-6.18.20-2.0.0;
/// rows of [`NXP_LN14LPP_360`]'s comment): sec-dsim.c:1016 keys the table with
/// DIV_ROUND_CLOSEST(356400 kHz, 1000) = 356, which `dphy_timing_default_cmp`
/// matches with the 360 row of sec_mipi_dphy_ln14lpp.h:196 (2, 15, 9, 3, 3,
/// 4, 6, 2, 4); sec-dsim.c:1041-1054 packs them as below; the escape
/// prescaler is DIV_ROUND_UP(44550 kHz, 20000 kHz) = 3 (sec-dsim.c:1106-1108).
#[test]
fn wsd034_dphy_timings_and_escape_clock_are_nxp_linuxs() {
    let (l, _) = link(wsd034::MODE);
    let d = Dsim::default();
    let env = TestEnv::default();
    let p = attach_for(&IMX8MN, &d, BASE, &env, &l).unwrap();
    let t = p.timing;
    assert_eq!((t.lpx, t.hs_exit), (2, 4));
    assert_eq!((t.clk_prepare, t.clk_zero, t.clk_post, t.clk_trail), (2, 15, 9, 3));
    assert_eq!((t.hs_prepare, t.hs_zero, t.hs_trail), (3, 4, 6));
    // TLPX 15:8, THSEXIT 7:0; TCLKPRPR 31:24, TCLKZERO 23:16, TCLKPOST 15:8,
    // TCLKTRAIL 7:0; THSPRPR 23:16, THSZERO 15:8, THSTRAIL 7:0 (sec-dsim.c:217-227)
    assert_eq!(d.reg(r::DSI_PHYTIMING), 0x0000_0204);
    assert_eq!(d.reg(r::DSI_PHYTIMING1), 0x020f_0903);
    assert_eq!(d.reg(r::DSI_PHYTIMING2), 0x0003_0406);
    assert_eq!((p.byte_hz, p.esc_div, p.esc_hz), (44_550_000, 3, 14_850_000));
    assert_eq!(d.reg(r::DSI_CLKCTRL) & r::dsi_clkctrl::ESCPRESCALER_MASK, 3);

    // the 8MP keeps the D-PHY minimums rounded up at the same rate
    let mp = Variant { margin_permille: 0, ..IMX8MP };
    assert_eq!(plan_for(&mp, &l).unwrap().timing, dphy_timing::compute(356_400_000).unwrap());
    assert_ne!(plan_for(&mp, &l).unwrap().timing, t);
}

/// NXP's key (kHz rounded up, then MHz to nearest) and the kernel's bsearch
/// over `dphy_timing_ln14lpp_v1p2` (203 rows, 2100 to 80 Mbit/s, step 10):
/// the rows match keys of 75-2105 MHz, so every rate `dphy_timing_for` accepts
/// (80-1500 Mbit/s; it refuses the others) has a row; the 8MP keeps the
/// minimums.
#[test]
fn the_nanos_table_is_nxps_and_covers_every_rate() {
    assert_eq!(NXP_LN14LPP_V1P2.len(), 203);
    assert!(NXP_LN14LPP_V1P2.windows(2).all(|w| w[0].mbps == w[1].mbps + 10));
    assert_eq!((NXP_LN14LPP_V1P2[0].mbps, NXP_LN14LPP_V1P2[202].mbps), (2100, 80));
    // sec_mipi_dphy_ln14lpp.h:196
    assert!(NXP_LN14LPP_V1P2.contains(&NXP_LN14LPP_360));
    let row = Ok(NXP_LN14LPP_360.timing);
    for rate in [355_500_000, 356_400_000, 360_000_000, 364_499_000] {
        assert_eq!(dphy_timing_for(&IMX8MN, rate), row, "{rate}");
    }
    for rate in [354_499_000, 366_000_000, 426_600_000, 891_000_000] {
        assert_ne!(dphy_timing_for(&IMX8MN, rate), row, "{rate}");
        assert_ne!(dphy_timing_for(&IMX8MN, rate), dphy_timing::compute(rate), "{rate}");
    }
    // 5 MHz from two rows: the key 355 is within 5 of 350 and of 360; the
    // kernel's bsearch probes 150 -> 100 -> ... and settles on one row, as here
    let t = dphy_timing_for(&IMX8MN, 355_000_000).unwrap();
    assert!(NXP_LN14LPP_V1P2.iter().any(|r| r.timing == t && r.mbps.abs_diff(355) <= 5));
    assert_eq!(dphy_timing_for(&IMX8MP, 356_400_000), dphy_timing::compute(356_400_000));
    assert_eq!(dphy_timing_for(&IMX8MN, dphy_timing::RATE_MAX + 1), Err(-EINVAL));
}

/// The three rates the display path runs, through `attach_for`, with the
/// words packed as sec-dsim.c:1041-1054 (TLPX 15:8, THSEXIT 7:0; TCLKPRPR
/// 31:24, TCLKZERO 23:16, TCLKPOST 15:8, TCLKTRAIL 7:0; THSPRPR 23:16,
/// THSZERO 15:8, THSTRAIL 7:0). Rows are `DSIM_DPHY_TIMING(bit_clk, clk
/// prepare, zero, post, trail, hs prepare, zero, trail, lpx, hs exit)` of
/// nxp-imx/linux-imx lf-6.18.20-2.0.0 sec_mipi_dphy_ln14lpp.h.
#[test]
fn phytiming_words_for_1080p_cvt_rb_and_the_panel_are_nxps_rows() {
    let words = |mode: VideoMode| {
        let (l, _) = link(mode);
        let d = Dsim::default();
        let p = attach_for(&IMX8MN, &d, BASE, &TestEnv::default(), &l).unwrap();
        (p.byte_hz * 8, d.reg(r::DSI_PHYTIMING), d.reg(r::DSI_PHYTIMING1), d.reg(r::DSI_PHYTIMING2))
    };
    // 1920x1080@60, 148.5 MHz x 24 / 4 = 891 Mbit/s, key 891: the 890 row
    // (line 143): 7, 38, 13, 8, 8, 13, 11, 6, 11
    assert_eq!(words(FHD1080_60), (891_000_000, 0x0000_060b, 0x0726_0d08, 0x0008_0d0b));
    // CVT-RB 800x800, 47.25 MHz x 24 / 4 = 283.5 Mbit/s, key 284: the 280
    // row (line 204): 2, 12, 8, 3, 2, 2, 5, 2, 3
    let cvt = VideoMode {
        pixel_clock_hz: 47_250_000,
        hactive: 800,
        hfront: 48,
        hsync: 32,
        hback: 80,
        vactive: 800,
        vfront: 3,
        vsync: 10,
        vback: 10,
        hsync_high: true,
        vsync_high: false,
        de_high: true,
    };
    assert_eq!(words(cvt), (283_500_000, 0x0000_0203, 0x020c_0803, 0x0002_0205));
    // the panel's 800x800, 356.4 Mbit/s, key 356: the 360 row (line 196),
    // unchanged from before the table
    assert_eq!(words(wsd034::MODE), (356_400_000, 0x0000_0204, 0x020f_0903, 0x0003_0406));
}

#[test]
fn the_escape_default_is_the_variants_and_a_caller_value_wins_under_20_mhz() {
    let (mut l, _) = link(FHD1080_60);
    assert_eq!(plan_for(&IMX8MN, &l).unwrap().esc_div, 6);
    // the 8MP default is 20 MHz too
    assert_eq!(plan_for(&IMX8MP, &Link { lane_rate_hz: 0, ..l }).unwrap().esc_div, 6);
    // a caller's 10 MHz (mainline's devicetree value) wins
    l.esc_max_hz = 10_000_000;
    assert_eq!(plan_for(&IMX8MN, &l).unwrap().esc_div, 12);
    l.esc_max_hz = 40_000_000;
    assert_eq!(plan_for(&IMX8MN, &l).unwrap().esc_div, 6, "capped at 20 MHz");
}
