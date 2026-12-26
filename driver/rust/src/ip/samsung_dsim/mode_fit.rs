// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which video modes the i.MX 8M Nano EVK's display chain can carry: the
//! eLCDIF fed by VIDEO_PLL1, the Samsung DSIM and its D-PHY PLL, and the
//! ADV7535 DSI-to-HDMI bridge on the J801 adapter card. Host code: given a
//! [`VideoMode`], the DSI lane count and the DSIM's PLL reference, [`fit`]
//! returns the PLL setting and lane rate that carry the mode, or the first
//! rule that refuses it.
//!
//! Sources. "K:" is NXP's `linux-imx` at tag `lf-6.18.20-2.0.0`, the release
//! the board runs (`docs/notes/pre-study-imx8mn-evk.md`, kernel
//! `6.18.20-2.0.0`); paths relative to the kernel tree, `dts/` is
//! `arch/arm64/boot/dts/freescale/`. The board's device tree includes
//! `imx8mn-nxp-display.dtsi`, so NXP's own drivers run the chain: `sec-dsim.c`
//! with the `sec_mipi_dsim-imx.c` glue for the DSIM, `lcdif-crtc.c` for the
//! controller, `adv7511_drv.c` / `adv7533.c` for the bridge
//! (`docs/notes/imx8mn-display-path.md`, "Which device tree the board runs").
//! The manual's facts (the D-PHY PLL's windows, the pixel root's 250 MHz) are
//! that note's, from IMX8MNRM Rev. 2.
//!
//! The rules, in the order [`fit`] applies them ([`Rule`]):
//!
//! 1. [`Rule::Shape`]: every timing field non-zero ([`VideoMode::check`]) and
//!    the active size inside the DSIM's 11-bit `MDRESOL` fields
//!    ([`super::plan`]).
//! 2. [`Rule::BridgeClock`]: the ADV7535's pixel clock limit, 148.5 MHz
//!    (`adv7535_chip_info.max_mode_clock_khz`, K:drivers/gpu/drm/bridge/
//!    adv7511/adv7511_drv.c:1515, applied to the TMDS rate by
//!    `adv7511_bridge_hdmi_tmds_char_rate_valid`, :839; the bridge has
//!    `DRM_BRIDGE_OP_HDMI`, :1376-1378). [`adv7535::mode_valid`] holds the
//!    same constant.
//! 3. [`Rule::BridgeLaneRate`]: `clock_khz x 24 <= 891000 x lanes`
//!    (`adv7533_mode_valid`, K:drivers/gpu/drm/bridge/adv7511/adv7533.c:143,
//!    reached from `adv7511_bridge_mode_valid`, adv7511_drv.c:845-855;
//!    891000 is adv7511_drv.c:1516). [`adv7535::mode_valid`].
//! 4. [`Rule::DsimMaxRate`]: the lane bit clock NXP asks for,
//!    `DIV_ROUND_UP(clock_khz x 24, lanes)` kHz (K:drivers/gpu/drm/bridge/
//!    sec-dsim.c:1262-1263), at most `max_data_rate` 1.5 Gbit/s
//!    (sec-dsim.c:1274; K:drivers/gpu/drm/imx/sec_mipi_dsim-imx.c:289).
//! 5. [`Rule::DsimPll`]: some P/M/S makes that bit clock inside the PLL's
//!    windows (sec-dsim.c:1284-1289 fails the mode otherwise): Fin 6-300 MHz,
//!    Fin / P 2-30 MHz, M 64-1023, VCO 1050-2100 MHz
//!    (K:drivers/gpu/drm/imx/sec_mipi_pll_1432x.h:38-46; IMX8MNRM Table 13-28
//!    and its NOTE, as the display-path note gives them). The search is
//!    [`super::pll_candidates`], the i.MX 8M Plus driver's own.
//! 6. [`Rule::DsimPllInexact`]: the setting must make the bit clock
//!    **exactly**: `sec_mipi_dsim_bridge_mode_valid` returns
//!    `MODE_CLOCK_RANGE` when the best setting's `pms_delta` is not 0
//!    (sec-dsim.c:1656-1662, delta at :1218-1235; `k` is forced to 0,
//!    :1158-1163). The check runs because the last bridge has both
//!    `DRM_BRIDGE_OP_DETECT` and `DRM_BRIDGE_OP_EDID` (sec-dsim.c:1656-1657,
//!    adv7511_drv.c:1376-1377). Of the exact settings, [`fit`] reports the
//!    one NXP's loop keeps: the smallest m, then the smallest p
//!    (sec-dsim.c:1187-1224 runs m, then p, then s upwards and keeps the
//!    first smaller delta).
//! 7. [`Rule::PixelClock`]: the pixel clock must come exactly out of
//!    VIDEO_PLL1 through the `DISPLAY_PIXEL` root's dividers, at most
//!    250 MHz (IMX8MNRM Table 5-1, slice 74, from the display-path note).
//!    VIDEO_PLL1 is a fractional 1443x PLL on the 24 MHz oscillator
//!    (K:drivers/clk/imx/clk-imx8mn.c:29,393): Fout = (m x 65536 + k) x 24 MHz
//!    / (p x 65536 x 2^s), p 1-63, m 64-1023, s 0-6, k -32768..32767, VCO
//!    1600-3200 MHz, the rate truncated to the hertz unless (p, m, s, k) is a
//!    row of the static table (K:drivers/clk/imx/clk-pll14xx.c:64-81,118-140,
//!    167-177,229). The root divides by PRE 1-8 times POST 1-64
//!    (K:drivers/clk/imx/clk-composite-8m.c:14-21). The tolerance is NXP's:
//!    none. `lcdif_crtc_mode_valid` refuses (`MODE_BAD`) a mode whose
//!    `clk_round_rate` is not the mode clock to the hertz
//!    (K:drivers/gpu/drm/imx/lcdif/lcdif-crtc.c:256-261).
//!
//! What the model leaves out, and why:
//!
//! - `lcdif_crtc_mode_valid` applies rule 7 only to a mode that matches a
//!   CEA-861 or DMT timing (lcdif-crtc.c:239-254); any other mode passes it
//!   whatever its clock, and `lcdif-common.c:449` then sets the nearest
//!   rate. [`fit`] applies rule 7 to every mode: a mode the PLL cannot make
//!   exactly would scan out off its nominal rate even where Linux lets it
//!   through. No mode tested here depends on the difference.
//! - Rule 7 asks whether an exact setting **exists**. Which one the kernel's
//!   clock framework picks depends on VIDEO_PLL1's current registers (the
//!   kdiv-only path, clk-pll14xx.c:198-216) and on the other parents of the
//!   pixel root; that is board state (`clk_summary`, item display-survey).
//! - The DSIM glue's own pixel-clock check (`sec_dsim_mode_valid`,
//!   sec_mipi_dsim-imx.c:230-238) needs an optional clock named "pixel"
//!   (:477); the board's DSIM node names only "cfg", "pll-ref", "apb-root"
//!   (K:dts/imx8mn-nxp-display.dtsi:49-52), so it never runs.
//! - The lane count. The EVK's `adi,dsi-lanes` is 4 (K:dts/imx8mn-evk.dtsi:285)
//!   and NXP's `adv7533_attach_dsi` runs every mode at that count
//!   (adv7533.c:186); NXP's `adv7533.c` has no `mode_fixup`. The tree's
//!   [`adv7535`] is a port of ST's v6.6 tree, whose fixup runs a mode of
//!   80 MHz or less on 3 lanes ([`adv7535::dsi_lanes`]); [`Fit::fixup_lanes`]
//!   reports it, and a caller that follows the tree's port calls [`fit`]
//!   again with that count.
//! - NXP's PLL table allows S up to 5 (sec_mipi_pll_1432x.h:41), the manual
//!   2^S of 1, 2, 4 or 8 ([`super::S_MAX`]). The two differ only for lane
//!   rates under 2100 / 16 = 131.25 Mbit/s, a pixel clock under 21.9 MHz on
//!   four lanes; [`fit`] keeps the manual's range.
//! - The DSIM reference. NXP's glue sets the PHY reference to 12 MHz
//!   (`PHY_REF_CLK`, sec_mipi_dsim-imx.c:41,247-280; the board's DT also
//!   assigns 12 MHz, K:dts/imx8mn-nxp-display.dtsi:53-58): [`IMX8MN_DSIM_REF_HZ`].
//!
//! Conclusion (2026-12-24, sources only, no board):
//!
//! - 1920x1080 at 60 Hz (CEA VIC 16, 148.5 MHz) fits: P 2, M 297, S 1, 891
//!   Mbit/s a lane on 4 lanes, exactly; it sits exactly on both ADV7535
//!   limits (148.5 MHz, 3.564 Gbit/s), and VIDEO_PLL1 makes 148.5 MHz. The
//!   board shows this mode today.
//! - The CVT reduced-blanking 800x800 at 59.8 Hz (47.25 MHz) the KVM's EDID
//!   offered on 2026-12-24 **fits** by every rule above: P 2, M 189, S 2,
//!   283.5 Mbit/s a lane on 4 lanes, exactly (and P 1, M 126, S 2,
//!   378 Mbit/s on 3), well under the ADV7535's limits, and VIDEO_PLL1 makes
//!   47.25 MHz exactly. No mode_valid path of NXP's chain refuses it, so the
//!   refusal seen on 2026-12-24 comes from elsewhere (the display stack's
//!   choice of mode, the EDID read, the sink): display-survey's question.
//! - The panel's own EDID has not been read (Waveshare publishes none,
//!   `docs/notes/imx8mn-display-800x800.md` section 1), so its preferred
//!   mode has no verdict yet. The only timing Waveshare publishes, the
//!   Raspberry Pi line `800 0 68 32 200 800 0 68 32 200 ... 59400000`
//!   (59.4 MHz, 1100 x 1100), fits: P 5, M 594, S 2, 356.4 Mbit/s a lane,
//!   exactly; 59.4 MHz is VIDEO_PLL1's 594 MHz table rate divided by 10.
//!   [`fit_edid`] gives the verdict for the panel's EDID once its bytes are a
//!   fixture.

use super::{pll_candidates, Pms};
use crate::ip::adv7535;
use crate::video::{edid_preferred, VideoMode};

/// The DSIM PLL's reference on the i.MX 8M Nano EVK (module text).
pub const IMX8MN_DSIM_REF_HZ: u32 = 12_000_000;
/// VIDEO_PLL1's reference, the 24 MHz oscillator (clk-imx8mn.c:29).
pub const VIDEO_PLL_REF_HZ: u64 = 24_000_000;
/// `DISPLAY_PIXEL_CLK_ROOT`'s maximum (IMX8MNRM Table 5-1, slice 74).
pub const PIXEL_ROOT_MAX_HZ: u32 = 250_000_000;
/// NXP's `max_data_rate` (sec_mipi_dsim-imx.c:289).
pub const DSIM_MAX_DATA_RATE_HZ: u64 = 1_500_000_000;
/// MIPI_DSI_FMT_RGB888 (adv7533.c:187).
const BPP: u64 = 24;

/// The rule that refuses a mode (module text, rules 1-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Shape,
    BridgeClock,
    BridgeLaneRate,
    DsimMaxRate,
    DsimPll,
    DsimPllInexact,
    PixelClock,
}

impl Rule {
    /// Where the rule stands.
    pub const fn cite(self) -> &'static str {
        match self {
            Rule::Shape => "video.rs VideoMode::check; samsung_dsim.rs plan (MDRESOL 11 bits)",
            Rule::BridgeClock => "K:drivers/gpu/drm/bridge/adv7511/adv7511_drv.c:839,1515",
            Rule::BridgeLaneRate => "K:drivers/gpu/drm/bridge/adv7511/adv7533.c:143",
            Rule::DsimMaxRate => "K:drivers/gpu/drm/bridge/sec-dsim.c:1274",
            Rule::DsimPll => "K:drivers/gpu/drm/bridge/sec-dsim.c:1284-1289",
            Rule::DsimPllInexact => "K:drivers/gpu/drm/bridge/sec-dsim.c:1661-1662",
            Rule::PixelClock => "K:drivers/gpu/drm/imx/lcdif/lcdif-crtc.c:256-261",
        }
    }
}

/// A VIDEO_PLL1 setting and the `DISPLAY_PIXEL` root's dividers that make a
/// pixel clock exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelPll {
    pub p: u32,
    pub m: u32,
    pub s: u32,
    pub k: i32,
    /// VIDEO_PLL1's output.
    pub pll_hz: u64,
    pub pre: u32,
    pub post: u32,
}

/// What carries a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// The D-PHY PLL setting; `pms.fout_hz` is the lane bit rate.
    pub pms: Pms,
    /// The lane bit rate NXP asks for (rule 4), which `pms` makes exactly.
    pub lane_rate_hz: u32,
    pub pixel: PixelPll,
    /// The lanes the tree's ADV7535 port would run the mode on
    /// ([`adv7535::dsi_lanes`]; NXP's driver keeps the DT's count).
    pub fixup_lanes: u8,
}

/// VIDEO_PLL1's static table (clk-pll14xx.c:64-81): rate, m, p, s, k.
const PLL1443X_TABLE: [(u64, u32, u32, u32, i32); 16] = [
    (1_039_500_000, 173, 2, 1, 16384),
    (650_000_000, 325, 3, 2, 0),
    (594_000_000, 198, 2, 2, 0),
    (519_750_000, 173, 2, 2, 16384),
    (400_000_000, 200, 3, 2, 0),
    (393_216_000, 262, 2, 3, 9437),
    (361_267_200, 361, 3, 3, 17511),
    (245_760_000, 328, 4, 3, 0xae15 - 0x10000),
    (225_792_000, 226, 3, 3, 0xcac1 - 0x10000),
    (122_880_000, 328, 4, 4, 0xae15 - 0x10000),
    (112_896_000, 226, 3, 4, 0xcac1 - 0x10000),
    (61_440_000, 328, 4, 5, 0xae15 - 0x10000),
    (56_448_000, 226, 3, 5, 0xcac1 - 0x10000),
    (49_152_000, 393, 3, 6, 0x374c),
    (45_158_400, 241, 2, 6, 0xd845 - 0x10000),
    (40_960_000, 109, 1, 6, 0x3a07),
];

/// `pll14xx_calc_rate` (clk-pll14xx.c:118-140): the table's rate for a
/// table setting, else the formula truncated to the hertz.
fn pll_rate(p: u32, m: u32, s: u32, k: i32) -> u64 {
    if let Some(row) = PLL1443X_TABLE.iter().find(|r| (r.1, r.2, r.3, r.4) == (m, p, s, k)) {
        return row.0;
    }
    let mk = (u64::from(m) * 65536).wrapping_add_signed(i64::from(k));
    VIDEO_PLL_REF_HZ * mk / ((u64::from(p) * 65536) << s)
}

/// A VIDEO_PLL1 setting whose rate is exactly `want` Hz, if one exists.
fn video_pll_exact(want: u64) -> Option<(u32, u32, u32, i32)> {
    if let Some(row) = PLL1443X_TABLE.iter().find(|r| r.0 == want) {
        return Some((row.2, row.1, row.3, row.4));
    }
    for p in 1..=63u32 {
        for s in 0..=6u32 {
            let vco = want << s;
            if !(1_600_000_000..=3_200_000_000).contains(&vco) {
                continue;
            }
            // m x 65536 + k, nearest want x p x 65536 x 2^s / 24 MHz
            let num = (want * u64::from(p) * 65536) << s;
            let mk = (num + VIDEO_PLL_REF_HZ / 2) / VIDEO_PLL_REF_HZ;
            let m0 = (mk + 32768) / 65536;
            for m in [m0.saturating_sub(1), m0, m0 + 1] {
                if !(64..=1023).contains(&m) {
                    continue;
                }
                let k = mk as i64 - (m * 65536) as i64;
                if !(-32768..=32767).contains(&k) {
                    continue;
                }
                if pll_rate(p, m as u32, s, k as i32) == want {
                    return Some((p, m as u32, s, k as i32));
                }
            }
        }
    }
    None
}

/// Rule 7: VIDEO_PLL1 / (PRE x POST) == `pixel_hz` exactly, the smallest
/// divider first.
pub fn pixel_pll(pixel_hz: u32) -> Option<PixelPll> {
    if pixel_hz == 0 || pixel_hz > PIXEL_ROOT_MAX_HZ {
        return None;
    }
    for d in 1..=8 * 64u32 {
        let Some(pre) = (1..=8u32).find(|pre| d % pre == 0 && d / pre <= 64) else {
            continue;
        };
        let want = u64::from(pixel_hz) * u64::from(d);
        if want > 3_200_000_000 {
            break;
        }
        if let Some((p, m, s, k)) = video_pll_exact(want) {
            return Some(PixelPll { p, m, s, k, pll_hz: want, pre, post: d / pre });
        }
    }
    None
}

/// Rules 1-7 for `mode` on `lanes` DSI lanes with the DSIM PLL on `ref_hz`.
pub fn fit(mode: &VideoMode, lanes: u32, ref_hz: u32) -> Result<Fit, Rule> {
    if mode.check().is_err() || mode.hactive > 2047 || mode.vactive > 2047 || !(1..=4).contains(&lanes) {
        return Err(Rule::Shape);
    }
    // Linux's mode->clock is in kHz
    let clock_khz = mode.pixel_clock_hz / 1000;
    if clock_khz > adv7535::MAX_MODE_CLOCK_KHZ {
        return Err(Rule::BridgeClock);
    }
    if !adv7535::mode_valid(mode, lanes as u8) {
        return Err(Rule::BridgeLaneRate);
    }
    let bit_hz = (u64::from(clock_khz) * BPP).div_ceil(u64::from(lanes)) * 1000;
    if bit_hz > DSIM_MAX_DATA_RATE_HZ {
        return Err(Rule::DsimMaxRate);
    }
    let bit = bit_hz as u32;
    if !(super::FIN_MIN..=super::FIN_MAX).contains(&ref_hz) {
        return Err(Rule::DsimPll);
    }
    let mut any = false;
    let mut exact: Option<Pms> = None;
    for c in pll_candidates(ref_hz, bit) {
        any = true;
        let hit = u64::from(ref_hz) * u64::from(c.m) == bit_hz * (u64::from(c.p) << c.s);
        if hit && exact.is_none_or(|e| (c.m, c.p) < (e.m, e.p)) {
            exact = Some(c);
        }
    }
    let pms = match (any, exact) {
        (_, Some(pms)) => pms,
        (true, None) => return Err(Rule::DsimPllInexact),
        (false, None) => return Err(Rule::DsimPll),
    };
    let pixel = pixel_pll(mode.pixel_clock_hz).ok_or(Rule::PixelClock)?;
    Ok(Fit { pms, lane_rate_hz: bit, pixel, fixup_lanes: adv7535::dsi_lanes(mode) })
}

/// [`fit`] for an EDID's preferred mode (its first detailed timing,
/// [`edid_preferred`]). `Err` when the EDID gives no usable preferred mode.
pub fn fit_edid(edid: &[u8], lanes: u32, ref_hz: u32) -> Result<(VideoMode, Result<Fit, Rule>), i32> {
    let mode = edid_preferred(edid)?;
    Ok((mode, fit(&mode, lanes, ref_hz)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{edid_dtd, FHD1080_60};

    /// The EVK's `adi,dsi-lanes` (K:dts/imx8mn-evk.dtsi:285).
    const LANES: u32 = 4;

    /// 800x800 at 59.8 Hz, VESA CVT 1.2 reduced blanking, as an EDID
    /// detailed timing descriptor. Constructed from the CVT-RB formula, not
    /// a capture (the KVM's EDID bytes are not in the tree): H 800 + 160
    /// blank (48 front, 32 sync, 80 back); V_SYNC_RND 10 lines for an aspect
    /// that is none of CVT's five; vertical blanking 23 lines (460 us at the
    /// estimated 20.26 us line, plus one); 3 front, 10 sync, 10 back; 960 x
    /// 823 x 60 Hz = 47.40 MHz, rounded down to the 0.25 MHz step: 47.25 MHz,
    /// 59.80 Hz. The pixel clock and rate are the ones reported for
    /// 2026-12-24. Flags: digital separate sync, +hsync, -vsync.
    const CVT_800X800_DTD: [u8; 18] =
        [0x75, 0x12, 0x20, 0xa0, 0x30, 0x20, 0x17, 0x30, 0x30, 0x20, 0x3a, 0x00, 0, 0, 0, 0, 0, 0x1a];

    /// The only timing Waveshare publishes for the 3.4" 800x800 panel: the
    /// wiki's Raspberry Pi `hdmi_timings=800 0 68 32 200 800 0 68 32 200 0
    /// 0 0 60 0 59400000 0`, read in the firmware's field order
    /// (`docs/notes/imx8mn-display-800x800.md` section 1). Not an EDID.
    const WAVESHARE_HDMI_TIMINGS: VideoMode = VideoMode {
        pixel_clock_hz: 59_400_000,
        hactive: 800,
        hfront: 68,
        hsync: 32,
        hback: 200,
        vactive: 800,
        vfront: 68,
        vsync: 32,
        vback: 200,
        hsync_high: false,
        vsync_high: false,
        de_high: true,
    };

    /// A base EDID block whose only content is `dtd` as the first detailed
    /// timing (header and checksum valid). For the EDID path only.
    fn edid_with(dtd: &[u8; 18]) -> [u8; 128] {
        let mut b = [0u8; 128];
        b[..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        b[54..72].copy_from_slice(dtd);
        let sum = b.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        b[127] = sum.wrapping_neg();
        b
    }

    #[test]
    fn fhd_1080p60_fits() {
        let f = fit(&FHD1080_60, LANES, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(f.lane_rate_hz, 891_000_000);
        assert_eq!((f.pms.p, f.pms.m, f.pms.s, f.pms.fout_hz), (2, 297, 1, 891_000_000));
        assert_eq!(f.pixel.pll_hz / u64::from(f.pixel.pre * f.pixel.post), 148_500_000);
        assert_eq!(f.fixup_lanes, 4);
        // exactly on both ADV7535 limits: one hertz of pixel clock more and
        // the bridge refuses
        let over = VideoMode { pixel_clock_hz: 148_501_000, ..FHD1080_60 };
        assert_eq!(fit(&over, LANES, IMX8MN_DSIM_REF_HZ), Err(Rule::BridgeClock));
        // on three lanes the ADV7535's lane rule refuses it
        assert_eq!(fit(&FHD1080_60, 3, IMX8MN_DSIM_REF_HZ), Err(Rule::BridgeLaneRate));
    }

    /// The model does not reproduce the 2026-12-24 refusal: the CVT 800x800
    /// mode passes every mode_valid rule of NXP's chain. The refusal must
    /// come from elsewhere (display-survey).
    #[test]
    fn cvt_800x800_fits_so_the_refusal_is_not_a_mode_valid_rule() {
        let mode = edid_dtd(&CVT_800X800_DTD).unwrap();
        assert_eq!((mode.hactive, mode.vactive, mode.htotal(), mode.vtotal()), (800, 800, 960, 823));
        assert_eq!((mode.hsync_high, mode.vsync_high), (true, false));
        assert_eq!(mode.refresh_mhz(mode.pixel_clock_hz), 59_804);
        let f = fit(&mode, LANES, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(f.lane_rate_hz, 283_500_000);
        assert_eq!((f.pms.p, f.pms.m, f.pms.s, f.pms.fout_hz), (2, 189, 2, 283_500_000));
        assert_eq!(f.pixel.pll_hz / u64::from(f.pixel.pre * f.pixel.post), 47_250_000);
        // the tree's ADV7535 port would run it on 3 lanes; that fits too
        assert_eq!(f.fixup_lanes, 3);
        let f3 = fit(&mode, 3, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!((f3.pms.p, f3.pms.m, f3.pms.s, f3.lane_rate_hz), (1, 126, 2, 378_000_000));
        // and through the EDID path
        let (m, v) = fit_edid(&edid_with(&CVT_800X800_DTD), LANES, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(m, mode);
        assert_eq!(v, Ok(f));
    }

    /// The panel's published timing (its EDID is not in the tree): fits.
    #[test]
    fn waveshare_published_timing_fits() {
        let f = fit(&WAVESHARE_HDMI_TIMINGS, LANES, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(f.lane_rate_hz, 356_400_000);
        assert_eq!((f.pms.p, f.pms.m, f.pms.s, f.pms.fout_hz), (5, 594, 2, 356_400_000));
        assert_eq!(f.pixel.pll_hz / u64::from(f.pixel.pre * f.pixel.post), 59_400_000);
    }

    #[test]
    fn each_rule_refuses_its_case() {
        let base = edid_dtd(&CVT_800X800_DTD).unwrap();
        assert_eq!(fit(&VideoMode { hfront: 0, ..base }, LANES, IMX8MN_DSIM_REF_HZ), Err(Rule::Shape));
        assert_eq!(fit(&base, 5, IMX8MN_DSIM_REF_HZ), Err(Rule::Shape));
        // 100 MHz on two lanes: 2.4 Gbit/s over the ADV7535's 1.782
        let fast = VideoMode { pixel_clock_hz: 100_000_000, ..base };
        assert_eq!(fit(&fast, 2, IMX8MN_DSIM_REF_HZ), Err(Rule::BridgeLaneRate));
        // 70 MHz on one lane: 1.68 Gbit/s; the ADV7535 (891 Mbit/s a lane)
        // refuses it before the DSIM's 1.5 Gbit/s is weighed
        let one = VideoMode { pixel_clock_hz: 70_000_000, ..base };
        assert_eq!(fit(&one, 1, IMX8MN_DSIM_REF_HZ), Err(Rule::BridgeLaneRate));
        // a reference outside 6-300 MHz
        assert_eq!(fit(&base, LANES, 5_000_000), Err(Rule::DsimPll));
        // 47.251 MHz: 283.506 Mbit/s, which no P/M/S makes exactly from 12 MHz
        let odd = VideoMode { pixel_clock_hz: 47_251_000, ..base };
        assert_eq!(fit(&odd, LANES, IMX8MN_DSIM_REF_HZ), Err(Rule::DsimPllInexact));
    }

    #[test]
    fn the_dsim_rate_limit_is_never_reached_behind_the_adv7535() {
        // The ADV7535 allows 891 Mbit/s a lane, the DSIM 1500: every mode
        // the bridge passes is under the DSIM's limit.
        for lanes in 1..=4u32 {
            let khz = adv7535::MAX_LANE_FREQ_KHZ * lanes / 24;
            let m = VideoMode { pixel_clock_hz: khz * 1000, ..FHD1080_60 };
            if let Err(r) = fit(&m, lanes, IMX8MN_DSIM_REF_HZ) {
                assert_ne!(r, Rule::DsimMaxRate);
            }
        }
    }

    #[test]
    fn the_pixel_pll_model() {
        // the 594 MHz table row divided by 10 gives 59.4 MHz exactly; the
        // smallest divider is preferred, so the model may find another
        let p = pixel_pll(59_400_000).unwrap();
        assert_eq!(p.pll_hz, 59_400_000 * u64::from(p.pre * p.post));
        assert_eq!(pll_rate(p.p, p.m, p.s, p.k), p.pll_hz);
        assert_eq!(pll_rate(2, 198, 2, 0), 594_000_000);
        // over the root's 250 MHz
        assert_eq!(pixel_pll(250_000_001), None);
        for hz in [25_175_000u32, 47_250_000, 74_250_000, 148_500_000] {
            let p = pixel_pll(hz).unwrap();
            assert!((1..=8).contains(&p.pre) && (1..=64).contains(&p.post), "{hz}");
            assert_eq!(pll_rate(p.p, p.m, p.s, p.k), p.pll_hz, "{hz}");
            let vco = p.pll_hz << p.s;
            assert!((1_600_000_000..=3_200_000_000).contains(&vco), "{hz}");
        }
    }
}
