// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The MIPI DSI host of the i.MX 8M Plus ("MIPI_DSI", 0x32E6_0000; the
//! Samsung DSIM core) and its D-PHY PLL, driving a video-mode link.
//!
//! Written from the i.MX 8M Plus Applications Processor Reference Manual,
//! IMX8MPRM Rev. 3, 08/2024 ("RM"): 13.6 "MIPI DSI Host Controller" (the
//! register descriptions 13.6.9.1.x, the programming model Table 13-26) and
//! 13.7 "MIPI D-PHY" (the PLL, 13.7.2.4 and Table 13-27; the initialisation,
//! Figure 13-69). Register names and bits from hal_nxp `PERI_MIPI_DSI.h`
//! ([`crate::soc::imx8mp::regs::mipi_dsi`]). The D-PHY timings are
//! [`crate::ip::dphy_timing`]'s, but for the rates a [`Variant`] takes from
//! its board's kernel ([`Variant::dphy_rows`]).
//!
//! What the RM states and the code relies on:
//!
//! - PLL: Fout = Fin x M / (P x 2^S) (13.7.2.4); Fin 6-300 MHz, Fin / P
//!   2-30 MHz, P 1-63, M 64-1023, S such that 2^S is 1, 2, 4 or 8, Fout
//!   32.8125-1500 MHz (Table 13-27). "Setting P or M divider values as zero
//!   can cause malfunction of the PLL" (13.7.2.4).
//! - VCO: the NOTE in 13.7.2.4 says 1050-2100 MHz, Table 13-27 says
//!   1050-1500 MHz. The code takes the NOTE's range: the board's own Linux
//!   runs the PLL at 12 MHz x 711 / 5 = 1706.4 MHz (golden dump PLLCTRL
//!   0x00816C74, 2026-09-21), and 426.6 Mbit/s per lane cannot be reached
//!   inside 1050-1500 at all (S = 1 needs a VCO of 853 MHz, S = 2 one of
//!   1706 MHz). The conflict is the RM's; the board decides.
//! - `PLLCTRL[PllEn]` bit 23 and `PMS` bits 19:1 (13.6.9.1.25). `PllStable`
//!   is set "when the timer value in PLL timer register reads 0x00000000"
//!   (13.6.5): it is a timer, not a lock detector, so `PLLTMR` must cover
//!   the lock time. The lock time is "3000 x tp" (Figure 13-69, "PLL Locking
//!   Time"). The timer counts "System clock cycle\[s\]" (13.6.9.1.28); the only
//!   clock Table 13-24 lists for the block is PCLK, the APB clock, whose
//!   root (MEDIA_APB) runs at most 200 MHz (Table 5-1).
//! - `CLKCTRL` (13.6.9.1.6): `ByteClkSrc` "must be 2'b00" (D-PHY PLL, "PLL_out
//!   clock is used to generate ByteClk by dividing 8"), `PLLBypass` "must be
//!   set to 0", `Dphy_sel` 0 = the 1.5 Gbps D-PHY (the i.MX 8M Plus D-PHY:
//!   80-1500 Mbps, 13.7.1.2), EscClk = ByteClk / EscPrescaler, "up to
//!   20MHz"; `LaneEscClkEn[0]` the clock lane, `[4:1]` data lanes 0-3.
//! - Software reset (Table 13-26 case 16): "all clocks must be turned on
//!   because software reset is a synchronous reset": PLLTMR, CLKCTRL
//!   {EscClkEn, EscPrescaler}, PLLCTRL {PllEn, PMS}, wait for PLL stable,
//!   then `SwRst`, wait for the release (`STATUS[SwRstRls]`, 13.6.9.1.3),
//!   then "re-configure all registers" -- `SwRst` resets every register but
//!   STATUS, SWRST, CLKCTRL, PLLCTRL, PLLTMR (13.6.9.1.5).
//! - `CONFIG` (13.6.9.1.8): `VideoMode`, `BurstMode` (RGB data only in the
//!   RGB area), `SyncInform` 0 = event mode (pulse mode is non-burst only),
//!   `MainPixFormat` 111 = 24-bit RGB, `NumOfDatLane` lanes - 1, `LaneEn[0]`
//!   clock lane, `[4:1]` data lanes; `Mflush_VS` 0 = the main FIFO is flushed
//!   by VSYNC ("0 = Enable (default)"), `EoT_r03` 0 = EoT packets sent.
//!   Which of these a link needs is the device's ([`Link::flags`]), set bit
//!   for bit as both Linux drivers of this block do: NXP's
//!   `sec_mipi_dsim_config_dpi` (nxp-imx/linux-imx tag lf-6.18.20-2.0.0,
//!   drivers/gpu/drm/bridge/sec-dsim.c:947-963) and samsung-dsim.c (v6.12
//!   :892-920). `HseDisableMode` bit 23 is set to send the HSE packets: its
//!   name says the opposite of its description, "0 = Disables transfer, 1 =
//!   Enables transfer" (quoted in samsung-dsim.c:74-89).
//! - `MDRESOL` (13.6.9.1.10): resolutions 1-2047; "In Video mode, if
//!   \[MainStandby\] is 0, data is not transferred". `MVPORCH` (13.6.9.1.11):
//!   `CmdAllow` lines where command packets may go after the stable VFP,
//!   `StableVfp` lines after the active region where they may not, `MainVbp`
//!   in lines. `MSYNC` (13.6.9.1.13): `MainVsa` in lines.
//! - `ESCMODE[ForceStopstate]` bit 20 "Forces Stopstate for D-PHY"
//!   (13.6.9.1.9); the programming model releases it after the
//!   configuration (Table 13-26 case 1 step 11, which names DSI_CONFIG but
//!   the field is ESCMODE's) and waits for the stop state.
//! - `STATUS` (13.6.9.1.3): `StopstateDat` bits 3:0, `StopstateClk` 8,
//!   `TxReadyHsClk` 10, `SwRstRls` 20, `PllStable` 31.
//! - `FIFOCTRL` bits 4:0 are the active-low FIFO pointer initialisations
//!   (`nInitRx` .. `nInitMain`, 13.6.9.1.21).
//!
//! Not stated in IMX8MPRM Rev. 3, and where the code takes it from:
//!
//! - The split of `PMS` into P, M and S. The widths follow from Table 13-27
//!   (P 1-63: six bits, M 64-1023: ten, S 0-3: three bits of an S field, 6 +
//!   10 + 3 = 19 = `PMS[19:1]`). The order, P in 19:14, M in 13:4, S in 3:1,
//!   is the only one that decodes the golden dump's 0x00816C74 into a valid
//!   setting: P 5, M 711, S 2, 426.6 MHz from the 12 MHz reference -- the
//!   rate the bridge's `CHA_DSI_CLK_RANGE` 42 (210-215 MHz DSI clock, i.e.
//!   420-430 Mbit/s) in the same dump confirms.
//! - The unit of `PHYTIMING*` (13.6.9.1.33-35 give "M_TLPXCTL\[7:0\] to D-PHY"
//!   and nothing more): byte clocks. Of the clocks the DSIM has, only the
//!   byte clock makes the golden values a working D-PHY timing (in UI,
//!   CLK_ZERO 18 would be 42 ns against 300 ns - CLK_PREPARE; in escape
//!   clocks, CLK_PREPARE 3 would be 169 ns against a 95 ns maximum).
//! - How `MHPORCH` / `MSYNC`'s "word counts for blank packet" relate to the
//!   pixel porches. The code gives each blanking interval's duration in byte
//!   clocks (pixels x byte clock / pixel clock) less the 6 bytes of a long
//!   packet's header and checksum (4 + 2), which is what the board's Linux
//!   has for HFP and HSA (21, 12); its HBP is one lower (42 against 43), with
//!   no RM basis for either.
//! - The length of the FIFO pointer initialisation (1 ms each way here:
//!   thousands of cycles of every clock the block has), the bound of the
//!   software-reset release (1 ms) and of the lane stop state (10 ms), and
//!   the self-clearing of `SwRst` (the board's Linux leaves SWRST 0 after
//!   writing 1, golden dump; the code waits for both SWRST 0 and SwRstRls 1).
//! - `TIMEOUT` is left at its reset value 0x00FF_FFFF (the longest BTA and
//!   LP-receive timeouts, 13.6.9.1.7): both apply to bus turn-around and
//!   low-power reads, which this driver never starts.
//! - `PHYCTRL_B1` (B_DPHYCTL, "refer to ... Media Block Control") is left at
//!   its reset value 0, as on the board's Linux.

use crate::env::Env;
use crate::errno::{EINVAL, EIO, ETIMEDOUT};
use crate::ip::dphy_timing::{self, Timing};
use crate::ip::dsi_flags;
use crate::mmio::{field, Mmio};
use crate::soc::imx8mp::regs::mipi_dsi as r;
use crate::video::VideoMode;

/// Table 13-27.
pub const FIN_MIN: u32 = 6_000_000;
pub const FIN_MAX: u32 = 300_000_000;
pub const FIN_PLL_MIN: u32 = 2_000_000;
pub const FIN_PLL_MAX: u32 = 30_000_000;
pub const P_MAX: u32 = 63;
pub const M_MIN: u32 = 64;
pub const M_MAX: u32 = 1023;
pub const S_MAX: u32 = 3;
pub const FOUT_MIN: u64 = 32_812_500;
pub const FOUT_MAX: u64 = 1_500_000_000;
/// 13.7.2.4 NOTE (see the module text for the conflict with Table 13-27).
pub const VCO_MIN: u64 = 1_050_000_000;
pub const VCO_MAX: u64 = 2_100_000_000;
/// 13.6.9.1.6: "The escape clock frequency range varies up to 20MHz".
pub const ESC_MAX: u32 = 20_000_000;
/// The PLL timer's clock at its fastest: PCLK = MEDIA_APB, at most 200 MHz
/// (Table 13-24, Table 5-1).
pub const PCLK_MAX: u64 = 200_000_000;
/// Figure 13-69: the PLL locks within 3000 periods of its input.
pub const LOCK_PERIODS: u64 = 3000;

/// Bounds of the waits (see the module text).
pub const PLL_WAIT_US: u32 = 20_000;
pub const SWRST_WAIT_US: u32 = 1_000;
pub const LANE_WAIT_US: u32 = 10_000;
const POLL_US: u32 = 10;

/// A PLL setting: Fout = fin x m / (p x 2^s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pms {
    pub p: u32,
    pub m: u32,
    pub s: u32,
    pub fout_hz: u32,
}

impl Pms {
    /// `PLLCTRL[PMS]`'s 19 bits: P 18:13, M 12:3, S 2:0 of the field (P
    /// 19:14, M 13:4, S 3:1 of the register; see the module text).
    pub const fn field(&self) -> u32 {
        (self.p << 13) | (self.m << 3) | self.s
    }

    pub const fn from_field(v: u32) -> Pms {
        Pms { p: (v >> 13) & 0x3f, m: (v >> 3) & 0x3ff, s: v & 0x7, fout_hz: 0 }
    }
}

/// Every PLL setting [`pll_pms`] weighs for `want` Hz from `fin` Hz: for each
/// p with fin / p inside Fin_pll and each s, the m nearest want x p x 2^s /
/// fin and its neighbour, kept when m, the VCO (the NOTE's range) and Fout are
/// inside their Table 13-27 windows. In the order p, then s, then m. An m that
/// makes `want` exactly (fin x m == want x p x 2^s) is always among them.
/// `fin` is the reference (the i.MX 8M Plus's or another SoC's); a `fin`
/// outside 6-300 MHz is the caller's to refuse.
pub fn pll_candidates(fin: u32, want: u32) -> impl Iterator<Item = Pms> {
    let (fin64, want64) = (u64::from(fin), u64::from(want));
    // FIN_PLL_MIN <= fin / p <= FIN_PLL_MAX, exactly (so fin > 0 below)
    (1..=P_MAX)
        .filter(move |&p| {
            (u64::from(FIN_PLL_MIN) * u64::from(p)..=u64::from(FIN_PLL_MAX) * u64::from(p)).contains(&fin64)
        })
        .flat_map(move |p| {
            (0..=S_MAX).flat_map(move |s| {
                // the m nearest want x p x 2^s / fin, and its neighbour
                let lo = ((want64 * u64::from(p)) << s) / fin64;
                [lo, lo + 1].into_iter().filter_map(move |m| {
                    if !(u64::from(M_MIN)..=u64::from(M_MAX)).contains(&m) {
                        return None;
                    }
                    let vco = fin64 * m / u64::from(p);
                    if !(VCO_MIN..=VCO_MAX).contains(&vco) {
                        return None;
                    }
                    let fout = (fin64 * m) / (u64::from(p) << s);
                    if !(FOUT_MIN..=FOUT_MAX).contains(&fout) {
                        return None;
                    }
                    Some(Pms { p, m: m as u32, s, fout_hz: fout as u32 })
                })
            })
        })
}

/// The PLL setting nearest `want` Hz from `fin` Hz inside every Table 13-27
/// window (VCO: the NOTE's). Ties go to the smaller p, then the smaller s.
pub fn pll_pms(fin: u32, want: u32) -> Result<Pms, i32> {
    if !(FIN_MIN..=FIN_MAX).contains(&fin) || !(FOUT_MIN..=FOUT_MAX).contains(&u64::from(want)) {
        return Err(-EINVAL);
    }
    let mut best: Option<(u64, Pms)> = None;
    for pms in pll_candidates(fin, want) {
        let err = u64::from(pms.fout_hz).abs_diff(u64::from(want));
        if best.is_none_or(|(e, _)| err < e) {
            best = Some((err, pms));
        }
    }
    best.map(|(_, pms)| pms).ok_or(-EINVAL)
}

/// The slowest PLL setting at or above `min` Hz (a lane rate that must carry
/// a given stream), inside the same windows as [`pll_pms`].
pub fn pll_pms_at_least(fin: u32, min: u32) -> Result<Pms, i32> {
    if !(FIN_MIN..=FIN_MAX).contains(&fin) || u64::from(min) > FOUT_MAX {
        return Err(-EINVAL);
    }
    let mut best: Option<Pms> = None;
    for p in 1..=P_MAX {
        let (lo, hi) = (u64::from(FIN_PLL_MIN) * u64::from(p), u64::from(FIN_PLL_MAX) * u64::from(p));
        if !(lo..=hi).contains(&u64::from(fin)) {
            continue;
        }
        for s in 0..=S_MAX {
            // the smallest m with fin x m / (p x 2^s) >= min
            let m = ((u64::from(min) * u64::from(p)) << s).div_ceil(u64::from(fin)).max(u64::from(M_MIN));
            if m > u64::from(M_MAX) {
                continue;
            }
            let vco = u64::from(fin) * m / u64::from(p);
            let fout = (u64::from(fin) * m) / (u64::from(p) << s);
            if !(VCO_MIN..=VCO_MAX).contains(&vco) || !(FOUT_MIN..=FOUT_MAX).contains(&fout) || fout < u64::from(min) {
                continue;
            }
            if best.is_none_or(|b| fout < u64::from(b.fout_hz)) {
                best = Some(Pms { p, m: m as u32, s, fout_hz: fout as u32 });
            }
        }
    }
    best.ok_or(-EINVAL)
}

/// `PLLTMR` for a PLL whose PFD runs at fin / p: 3000 PFD periods counted at
/// the fastest PCLK, rounded up.
pub fn pll_timer(fin: u32, p: u32) -> u32 {
    let t = (LOCK_PERIODS * u64::from(p) * PCLK_MAX).div_ceil(u64::from(fin.max(1)));
    t.min(u64::from(u32::MAX)) as u32
}

/// What the link needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// The mode, with the pixel clock the LCDIF really runs at.
    pub mode: VideoMode,
    /// Data lanes, 1-4.
    pub lanes: u32,
    /// The PLL's reference (MEDIA_MIPI_PHY1_REF).
    pub pll_ref_hz: u32,
    /// The lane bit rate to run (the nearest the PLL makes); 0 = the slowest
    /// rate the PLL makes at or above [`min_lane_rate`]. Either way a rate
    /// without [`LINK_MARGIN_PERMILLE`] of headroom over pixel clock x 24 /
    /// lanes is refused.
    pub lane_rate_hz: u32,
    /// The escape clock not to exceed (capped at 20 MHz).
    pub esc_max_hz: u32,
    /// What the device on the link asks for ([`dsi_flags`]): video, and burst,
    /// sync pulses or (neither) sync events; no EoT packet; HSE packets.
    pub flags: u32,
}

/// What [`plan`] computed, and what [`attach`] programmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub pms: Pms,
    pub plltmr: u32,
    pub byte_hz: u32,
    pub esc_div: u32,
    pub esc_hz: u32,
    pub timing: Timing,
    pub hfp: u32,
    pub hbp: u32,
    pub hsa: u32,
}

/// A long packet's header and checksum, bytes (DSI: 4 + 2).
const PACKET_OVERHEAD: u32 = 6;

/// The headroom a video-mode link needs above the bare pixel stream, per
/// mille of pixel clock x 24 / lanes: the room for every line's packet
/// overhead (the headers and checksums of the sync, blanking and pixel
/// packets, and the HS exit and entry around the low-power stretch of a
/// burst-mode line).
///
/// Not derived: how `MHPORCH` / `MSYNC`'s blanking word counts map onto the
/// line has no RM basis (module text), so the line's real overhead cannot
/// be summed from the data sheet. The figure is the board's, measured on the
/// Verdin's SN65DSI84 link at four lanes:
///
/// | pixel clock | lane rate     | headroom   | panel                          |
/// |-------------|---------------|------------|--------------------------------|
/// | 71.43 MHz   | 428.6 Mbit/s  | 0          | broke up (2026-09-23)          |
/// | 71.1 MHz    | 426.6 Mbit/s  | 0          | 1.5 copies a line (2026-10-06) |
/// | 69.3 MHz    | 426.6 Mbit/s  | 25.97 ‰    | right (2026-09-24, and Linux)  |
///
/// 25 is the working figure rounded down to the per mille. Between 0 and
/// 25.97 nothing is measured, so a plan in there is refused rather than
/// guessed at.
pub const LINK_MARGIN_PERMILLE: u64 = 25;

/// The lowest lane rate that carries `pixel_clock_hz` over `lanes` lanes with
/// [`LINK_MARGIN_PERMILLE`] of headroom: pixel x 24 / lanes x 1.025, rounded
/// up.
pub fn min_lane_rate(pixel_clock_hz: u32, lanes: u32) -> u64 {
    min_lane_rate_for(&IMX8MP, pixel_clock_hz, lanes)
}

/// [`min_lane_rate`] with `v`'s headroom.
pub fn min_lane_rate_for(v: &Variant, pixel_clock_hz: u32, lanes: u32) -> u64 {
    (u64::from(pixel_clock_hz) * 24 * (1000 + v.margin_permille)).div_ceil(u64::from(lanes.max(1)) * 1000)
}

/// What differs between the SoCs' DSIM blocks, chosen by the caller (no
/// Cargo feature). The register map, the PMS split (P at 14), the PLL
/// windows, the D-PHY and the bring-up order are one block's: Linux's
/// drivers/gpu/drm/bridge/samsung-dsim.c (tag v6.12) serves the i.MX 8M
/// Mini, Nano and Plus with one `imx8mm_dsi_driver_data` (`reg_ofs`
/// exynos5433, `plltmr_reg` 0xa0, `pll_p_offset` 14, P 2-30 MHz after
/// division, M 64-1023, VCO 1050-2100 MHz, `has_clklane_stop`). What is left
/// is what the board and the sink decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The block's base address (RM Table 2-6: 8MP 0x32E6_0000, 8MN
    /// 0x32E1_0000). [`attach`] takes `base` from its caller; this is the
    /// address to give it.
    pub base: usize,
    /// Headroom over the bare pixel stream, per mille ([`LINK_MARGIN_PERMILLE`]
    /// for the 8MP: measured on a SN65DSI84 link). The 8MN's is 0: NXP's
    /// driver runs the lane at exactly 24 x pixel clock / lanes into the
    /// ADV7535 (sec-dsim.c:1262-1263), and the plan's PLL is mode_fit's exact
    /// one. Not measured on the 8MN board.
    pub margin_permille: u64,
    /// The escape clock to stay under when [`Link::esc_max_hz`] is 0 (always
    /// capped at [`ESC_MAX`]). 8MN: 20 MHz, as the board's own kernel runs it:
    /// NXP's sec-dsim.c takes the prescaler from `MAX_ESC_CLK_FREQ` (20000
    /// kHz) and the byte clock (nxp-imx/linux-imx tag lf-6.18.20-2.0.0,
    /// drivers/gpu/drm/bridge/sec-dsim.c:238,1103-1108); mainline's 10 MHz
    /// (`samsung,esc-clock-frequency`, v6.12 imx8mn-evk.dtsi:358) is not
    /// what the board runs (docs/notes/imx8mn-display-800x800.md, section 5).
    pub esc_default_hz: u32,
    /// D-PHY timings the variant takes as the board's own kernel writes them,
    /// for the rows of the table ([`dphy_timing_for`]); a rate with no row gets
    /// [`dphy_timing::compute`]'s. Empty for the 8MP.
    pub dphy_rows: &'static [DphyRow],
}

/// The `PHYTIMING*` words of one lane rate, as a kernel writes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DphyRow {
    /// The rate the words are for, Mbit/s.
    pub mbps: u32,
    pub timing: Timing,
}

/// The 360 Mbit/s words NXP's Linux writes on the i.MX 8M Nano (nxp-imx/
/// linux-imx tag lf-6.18.20-2.0.0, the board's kernel):
/// `sec_mipi_dsim_config_dphy` (drivers/gpu/drm/bridge/sec-dsim.c:1006-1054)
/// looks the rate up in `dphy_timing_ln14lpp_v1p2`
/// (drivers/gpu/drm/imx/sec_mipi_dsim-imx.c:291-293), keyed by the lane rate
/// in MHz rounded to nearest, any row within 5 MHz
/// (include/drm/bridge/sec_mipi_dsim.h `dphy_timing_default_cmp`). The
/// panel's 59.4 MHz on four lanes is 356.4 Mbit/s, key 356: the 360 row,
/// `DSIM_DPHY_TIMING(360, 2, 15, 9, 3, 3, 4, 6, 2, 4)`
/// (drivers/gpu/drm/imx/sec_mipi_dphy_ln14lpp.h:196), the only row within 5.
/// The D-PHY minimums rounded up give 3/5 for LPX/HS_EXIT, 2/12/10/3 for the
/// clock lane and 3/5/4 for HS there; mainline's samsung-dsim.c
/// (`phy_mipi_dphy_get_default_config_for_hsclk` rounded to nearest byte
/// clocks) 2/4, 2/12/9/3, 2/5/5. NXP's table follows neither rule, so the
/// row is taken as it stands. It is the 360 row of [`NXP_LN14LPP_V1P2`], from
/// which [`IMX8MN`] takes the row of every lane rate, not the panel's alone.
pub const NXP_LN14LPP_360: DphyRow = DphyRow {
    mbps: 360,
    timing: Timing {
        lpx: 2,
        hs_exit: 4,
        clk_prepare: 2,
        clk_zero: 15,
        clk_post: 9,
        clk_trail: 3,
        hs_prepare: 3,
        hs_zero: 4,
        hs_trail: 6,
    },
};

/// NXP's `dphy_timing_ln14lpp_v1p2` (nxp-imx/linux-imx tag lf-6.18.20-2.0.0,
/// drivers/gpu/drm/imx/sec_mipi_dphy_ln14lpp.h:20-223, 203 rows, 2100 down to 80
/// Mbit/s in steps of 10, descending as there). Each row is `DSIM_DPHY_TIMING(bit_clk,
/// clk_prepare, clk_zero, clk_post, clk_trail, hs_prepare, hs_zero, hs_trail, lpx,
/// hs_exit)` (sec_mipi_dsim.h:70-82), in byte clocks. Generated from the file, not
/// edited; [`NXP_LN14LPP_360`] is its 360 row.
#[rustfmt::skip]
pub const NXP_LN14LPP_V1P2: [DphyRow; 203] = [
    DphyRow { mbps: 2100, timing: Timing { lpx: 15, hs_exit: 26, clk_prepare: 19, clk_zero: 91, clk_post: 22, clk_trail: 19, hs_prepare: 20, hs_zero: 35, hs_trail: 22 } },
    DphyRow { mbps: 2090, timing: Timing { lpx: 15, hs_exit: 26, clk_prepare: 19, clk_zero: 91, clk_post: 22, clk_trail: 19, hs_prepare: 19, hs_zero: 35, hs_trail: 22 } },
    DphyRow { mbps: 2080, timing: Timing { lpx: 15, hs_exit: 26, clk_prepare: 19, clk_zero: 91, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 35, hs_trail: 22 } },
    DphyRow { mbps: 2070, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 90, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 35, hs_trail: 22 } },
    DphyRow { mbps: 2060, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 90, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 22 } },
    DphyRow { mbps: 2050, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 89, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 22 } },
    DphyRow { mbps: 2040, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 89, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 21 } },
    DphyRow { mbps: 2030, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 88, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 21 } },
    DphyRow { mbps: 2020, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 88, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 21 } },
    DphyRow { mbps: 2010, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 87, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 34, hs_trail: 21 } },
    DphyRow { mbps: 2000, timing: Timing { lpx: 15, hs_exit: 25, clk_prepare: 18, clk_zero: 87, clk_post: 21, clk_trail: 18, hs_prepare: 19, hs_zero: 33, hs_trail: 21 } },
    DphyRow { mbps: 1990, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 18, clk_zero: 87, clk_post: 21, clk_trail: 18, hs_prepare: 18, hs_zero: 33, hs_trail: 21 } },
    DphyRow { mbps: 1980, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 18, clk_zero: 86, clk_post: 21, clk_trail: 18, hs_prepare: 18, hs_zero: 33, hs_trail: 21 } },
    DphyRow { mbps: 1970, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 86, clk_post: 21, clk_trail: 17, hs_prepare: 18, hs_zero: 33, hs_trail: 21 } },
    DphyRow { mbps: 1960, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 85, clk_post: 21, clk_trail: 17, hs_prepare: 18, hs_zero: 33, hs_trail: 21 } },
    DphyRow { mbps: 1950, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 85, clk_post: 21, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 21 } },
    DphyRow { mbps: 1940, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 84, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 21 } },
    DphyRow { mbps: 1930, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 84, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 20 } },
    DphyRow { mbps: 1920, timing: Timing { lpx: 14, hs_exit: 24, clk_prepare: 17, clk_zero: 84, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 20 } },
    DphyRow { mbps: 1910, timing: Timing { lpx: 14, hs_exit: 23, clk_prepare: 17, clk_zero: 83, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 20 } },
    DphyRow { mbps: 1900, timing: Timing { lpx: 14, hs_exit: 23, clk_prepare: 17, clk_zero: 83, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 32, hs_trail: 20 } },
    DphyRow { mbps: 1890, timing: Timing { lpx: 14, hs_exit: 23, clk_prepare: 17, clk_zero: 82, clk_post: 20, clk_trail: 17, hs_prepare: 18, hs_zero: 31, hs_trail: 20 } },
    DphyRow { mbps: 1880, timing: Timing { lpx: 14, hs_exit: 23, clk_prepare: 17, clk_zero: 82, clk_post: 20, clk_trail: 17, hs_prepare: 17, hs_zero: 31, hs_trail: 20 } },
    DphyRow { mbps: 1870, timing: Timing { lpx: 14, hs_exit: 23, clk_prepare: 17, clk_zero: 81, clk_post: 20, clk_trail: 17, hs_prepare: 17, hs_zero: 31, hs_trail: 20 } },
    DphyRow { mbps: 1860, timing: Timing { lpx: 13, hs_exit: 23, clk_prepare: 16, clk_zero: 81, clk_post: 20, clk_trail: 17, hs_prepare: 17, hs_zero: 31, hs_trail: 20 } },
    DphyRow { mbps: 1850, timing: Timing { lpx: 13, hs_exit: 23, clk_prepare: 16, clk_zero: 80, clk_post: 20, clk_trail: 16, hs_prepare: 17, hs_zero: 31, hs_trail: 20 } },
    DphyRow { mbps: 1840, timing: Timing { lpx: 13, hs_exit: 23, clk_prepare: 16, clk_zero: 80, clk_post: 20, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 20 } },
    DphyRow { mbps: 1830, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 80, clk_post: 20, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 20 } },
    DphyRow { mbps: 1820, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 79, clk_post: 20, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 19 } },
    DphyRow { mbps: 1810, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 79, clk_post: 19, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 19 } },
    DphyRow { mbps: 1800, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 78, clk_post: 19, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 19 } },
    DphyRow { mbps: 1790, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 78, clk_post: 19, clk_trail: 16, hs_prepare: 17, hs_zero: 30, hs_trail: 19 } },
    DphyRow { mbps: 1780, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 77, clk_post: 19, clk_trail: 16, hs_prepare: 16, hs_zero: 29, hs_trail: 19 } },
    DphyRow { mbps: 1770, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 77, clk_post: 19, clk_trail: 16, hs_prepare: 16, hs_zero: 29, hs_trail: 19 } },
    DphyRow { mbps: 1760, timing: Timing { lpx: 13, hs_exit: 22, clk_prepare: 16, clk_zero: 77, clk_post: 19, clk_trail: 16, hs_prepare: 16, hs_zero: 29, hs_trail: 19 } },
    DphyRow { mbps: 1750, timing: Timing { lpx: 13, hs_exit: 21, clk_prepare: 15, clk_zero: 76, clk_post: 19, clk_trail: 16, hs_prepare: 16, hs_zero: 29, hs_trail: 19 } },
    DphyRow { mbps: 1740, timing: Timing { lpx: 13, hs_exit: 21, clk_prepare: 15, clk_zero: 76, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 29, hs_trail: 19 } },
    DphyRow { mbps: 1730, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 75, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 19 } },
    DphyRow { mbps: 1720, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 75, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 19 } },
    DphyRow { mbps: 1710, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 74, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 18 } },
    DphyRow { mbps: 1700, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 74, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 18 } },
    DphyRow { mbps: 1690, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 73, clk_post: 19, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 18 } },
    DphyRow { mbps: 1680, timing: Timing { lpx: 12, hs_exit: 21, clk_prepare: 15, clk_zero: 73, clk_post: 18, clk_trail: 15, hs_prepare: 16, hs_zero: 28, hs_trail: 18 } },
    DphyRow { mbps: 1670, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 15, clk_zero: 73, clk_post: 18, clk_trail: 15, hs_prepare: 15, hs_zero: 27, hs_trail: 18 } },
    DphyRow { mbps: 1660, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 15, clk_zero: 72, clk_post: 18, clk_trail: 15, hs_prepare: 15, hs_zero: 27, hs_trail: 18 } },
    DphyRow { mbps: 1650, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 72, clk_post: 18, clk_trail: 15, hs_prepare: 15, hs_zero: 27, hs_trail: 18 } },
    DphyRow { mbps: 1640, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 71, clk_post: 18, clk_trail: 15, hs_prepare: 15, hs_zero: 27, hs_trail: 18 } },
    DphyRow { mbps: 1630, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 71, clk_post: 18, clk_trail: 15, hs_prepare: 15, hs_zero: 27, hs_trail: 18 } },
    DphyRow { mbps: 1620, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 70, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 18 } },
    DphyRow { mbps: 1610, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 70, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 17 } },
    DphyRow { mbps: 1600, timing: Timing { lpx: 12, hs_exit: 20, clk_prepare: 14, clk_zero: 70, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 17 } },
    DphyRow { mbps: 1590, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 14, clk_zero: 69, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 17 } },
    DphyRow { mbps: 1580, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 14, clk_zero: 69, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 17 } },
    DphyRow { mbps: 1570, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 14, clk_zero: 68, clk_post: 18, clk_trail: 14, hs_prepare: 15, hs_zero: 26, hs_trail: 17 } },
    DphyRow { mbps: 1560, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 14, clk_zero: 68, clk_post: 18, clk_trail: 14, hs_prepare: 14, hs_zero: 25, hs_trail: 17 } },
    DphyRow { mbps: 1550, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 14, clk_zero: 67, clk_post: 18, clk_trail: 14, hs_prepare: 14, hs_zero: 25, hs_trail: 17 } },
    DphyRow { mbps: 1540, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 13, clk_zero: 67, clk_post: 17, clk_trail: 14, hs_prepare: 14, hs_zero: 25, hs_trail: 17 } },
    DphyRow { mbps: 1530, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 13, clk_zero: 66, clk_post: 17, clk_trail: 14, hs_prepare: 14, hs_zero: 25, hs_trail: 17 } },
    DphyRow { mbps: 1520, timing: Timing { lpx: 11, hs_exit: 19, clk_prepare: 13, clk_zero: 66, clk_post: 17, clk_trail: 14, hs_prepare: 14, hs_zero: 25, hs_trail: 17 } },
    DphyRow { mbps: 1510, timing: Timing { lpx: 11, hs_exit: 18, clk_prepare: 13, clk_zero: 66, clk_post: 17, clk_trail: 13, hs_prepare: 14, hs_zero: 24, hs_trail: 17 } },
    DphyRow { mbps: 1500, timing: Timing { lpx: 11, hs_exit: 18, clk_prepare: 13, clk_zero: 65, clk_post: 17, clk_trail: 13, hs_prepare: 14, hs_zero: 24, hs_trail: 16 } },
    DphyRow { mbps: 1490, timing: Timing { lpx: 11, hs_exit: 18, clk_prepare: 13, clk_zero: 65, clk_post: 17, clk_trail: 13, hs_prepare: 14, hs_zero: 24, hs_trail: 16 } },
    DphyRow { mbps: 1480, timing: Timing { lpx: 11, hs_exit: 18, clk_prepare: 13, clk_zero: 64, clk_post: 17, clk_trail: 13, hs_prepare: 14, hs_zero: 24, hs_trail: 16 } },
    DphyRow { mbps: 1470, timing: Timing { lpx: 11, hs_exit: 18, clk_prepare: 13, clk_zero: 64, clk_post: 17, clk_trail: 13, hs_prepare: 14, hs_zero: 24, hs_trail: 16 } },
    DphyRow { mbps: 1460, timing: Timing { lpx: 10, hs_exit: 18, clk_prepare: 13, clk_zero: 63, clk_post: 17, clk_trail: 13, hs_prepare: 13, hs_zero: 24, hs_trail: 16 } },
    DphyRow { mbps: 1450, timing: Timing { lpx: 10, hs_exit: 18, clk_prepare: 13, clk_zero: 63, clk_post: 17, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1440, timing: Timing { lpx: 10, hs_exit: 18, clk_prepare: 13, clk_zero: 63, clk_post: 17, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1430, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 62, clk_post: 17, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1420, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 62, clk_post: 17, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1410, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 61, clk_post: 16, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1400, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 61, clk_post: 16, clk_trail: 13, hs_prepare: 13, hs_zero: 23, hs_trail: 16 } },
    DphyRow { mbps: 1390, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 60, clk_post: 16, clk_trail: 12, hs_prepare: 13, hs_zero: 22, hs_trail: 15 } },
    DphyRow { mbps: 1380, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 60, clk_post: 16, clk_trail: 12, hs_prepare: 13, hs_zero: 22, hs_trail: 15 } },
    DphyRow { mbps: 1370, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 59, clk_post: 16, clk_trail: 12, hs_prepare: 13, hs_zero: 22, hs_trail: 15 } },
    DphyRow { mbps: 1360, timing: Timing { lpx: 10, hs_exit: 17, clk_prepare: 12, clk_zero: 59, clk_post: 16, clk_trail: 12, hs_prepare: 13, hs_zero: 22, hs_trail: 15 } },
    DphyRow { mbps: 1350, timing: Timing { lpx: 10, hs_exit: 16, clk_prepare: 12, clk_zero: 59, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 22, hs_trail: 15 } },
    DphyRow { mbps: 1340, timing: Timing { lpx: 10, hs_exit: 16, clk_prepare: 12, clk_zero: 58, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1330, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 58, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1320, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 57, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1310, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 57, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1300, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 56, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1290, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 56, clk_post: 16, clk_trail: 12, hs_prepare: 12, hs_zero: 21, hs_trail: 15 } },
    DphyRow { mbps: 1280, timing: Timing { lpx: 9, hs_exit: 16, clk_prepare: 11, clk_zero: 56, clk_post: 15, clk_trail: 11, hs_prepare: 12, hs_zero: 20, hs_trail: 14 } },
    DphyRow { mbps: 1270, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 11, clk_zero: 55, clk_post: 15, clk_trail: 11, hs_prepare: 12, hs_zero: 20, hs_trail: 14 } },
    DphyRow { mbps: 1260, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 11, clk_zero: 55, clk_post: 15, clk_trail: 11, hs_prepare: 12, hs_zero: 20, hs_trail: 14 } },
    DphyRow { mbps: 1250, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 11, clk_zero: 54, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 20, hs_trail: 14 } },
    DphyRow { mbps: 1240, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 11, clk_zero: 54, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 20, hs_trail: 14 } },
    DphyRow { mbps: 1230, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 11, clk_zero: 53, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 14 } },
    DphyRow { mbps: 1220, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 10, clk_zero: 53, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 14 } },
    DphyRow { mbps: 1210, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 10, clk_zero: 52, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 14 } },
    DphyRow { mbps: 1200, timing: Timing { lpx: 9, hs_exit: 15, clk_prepare: 10, clk_zero: 52, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 14 } },
    DphyRow { mbps: 1190, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 52, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 14 } },
    DphyRow { mbps: 1180, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 51, clk_post: 15, clk_trail: 11, hs_prepare: 11, hs_zero: 19, hs_trail: 13 } },
    DphyRow { mbps: 1170, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 51, clk_post: 15, clk_trail: 10, hs_prepare: 11, hs_zero: 18, hs_trail: 13 } },
    DphyRow { mbps: 1160, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 50, clk_post: 15, clk_trail: 10, hs_prepare: 11, hs_zero: 18, hs_trail: 13 } },
    DphyRow { mbps: 1150, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 50, clk_post: 15, clk_trail: 10, hs_prepare: 11, hs_zero: 18, hs_trail: 13 } },
    DphyRow { mbps: 1140, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 49, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 18, hs_trail: 13 } },
    DphyRow { mbps: 1130, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 49, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 18, hs_trail: 13 } },
    DphyRow { mbps: 1120, timing: Timing { lpx: 8, hs_exit: 14, clk_prepare: 10, clk_zero: 49, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 13 } },
    DphyRow { mbps: 1110, timing: Timing { lpx: 8, hs_exit: 13, clk_prepare: 9, clk_zero: 48, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 13 } },
    DphyRow { mbps: 1100, timing: Timing { lpx: 8, hs_exit: 13, clk_prepare: 9, clk_zero: 48, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 13 } },
    DphyRow { mbps: 1090, timing: Timing { lpx: 8, hs_exit: 13, clk_prepare: 9, clk_zero: 47, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 13 } },
    DphyRow { mbps: 1080, timing: Timing { lpx: 8, hs_exit: 13, clk_prepare: 9, clk_zero: 47, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 13 } },
    DphyRow { mbps: 1070, timing: Timing { lpx: 8, hs_exit: 13, clk_prepare: 9, clk_zero: 46, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 17, hs_trail: 12 } },
    DphyRow { mbps: 1060, timing: Timing { lpx: 7, hs_exit: 13, clk_prepare: 9, clk_zero: 46, clk_post: 14, clk_trail: 10, hs_prepare: 10, hs_zero: 16, hs_trail: 12 } },
    DphyRow { mbps: 1050, timing: Timing { lpx: 7, hs_exit: 13, clk_prepare: 9, clk_zero: 45, clk_post: 14, clk_trail: 9, hs_prepare: 10, hs_zero: 16, hs_trail: 12 } },
    DphyRow { mbps: 1040, timing: Timing { lpx: 7, hs_exit: 13, clk_prepare: 9, clk_zero: 45, clk_post: 14, clk_trail: 9, hs_prepare: 10, hs_zero: 16, hs_trail: 12 } },
    DphyRow { mbps: 1030, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 9, clk_zero: 45, clk_post: 14, clk_trail: 9, hs_prepare: 9, hs_zero: 16, hs_trail: 12 } },
    DphyRow { mbps: 1020, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 9, clk_zero: 44, clk_post: 14, clk_trail: 9, hs_prepare: 9, hs_zero: 16, hs_trail: 12 } },
    DphyRow { mbps: 1010, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 44, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 12 } },
    DphyRow { mbps: 1000, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 43, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 12 } },
    DphyRow { mbps: 990, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 43, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 12 } },
    DphyRow { mbps: 980, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 42, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 12 } },
    DphyRow { mbps: 970, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 42, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 12 } },
    DphyRow { mbps: 960, timing: Timing { lpx: 7, hs_exit: 12, clk_prepare: 8, clk_zero: 42, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 15, hs_trail: 11 } },
    DphyRow { mbps: 950, timing: Timing { lpx: 7, hs_exit: 11, clk_prepare: 8, clk_zero: 41, clk_post: 13, clk_trail: 9, hs_prepare: 9, hs_zero: 14, hs_trail: 11 } },
    DphyRow { mbps: 940, timing: Timing { lpx: 7, hs_exit: 11, clk_prepare: 8, clk_zero: 41, clk_post: 13, clk_trail: 8, hs_prepare: 9, hs_zero: 14, hs_trail: 11 } },
    DphyRow { mbps: 930, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 8, clk_zero: 40, clk_post: 13, clk_trail: 8, hs_prepare: 8, hs_zero: 14, hs_trail: 11 } },
    DphyRow { mbps: 920, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 8, clk_zero: 40, clk_post: 13, clk_trail: 8, hs_prepare: 8, hs_zero: 14, hs_trail: 11 } },
    DphyRow { mbps: 910, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 8, clk_zero: 39, clk_post: 13, clk_trail: 8, hs_prepare: 8, hs_zero: 14, hs_trail: 11 } },
    DphyRow { mbps: 900, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 7, clk_zero: 39, clk_post: 13, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 11 } },
    DphyRow { mbps: 890, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 7, clk_zero: 38, clk_post: 13, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 11 } },
    DphyRow { mbps: 880, timing: Timing { lpx: 6, hs_exit: 11, clk_prepare: 7, clk_zero: 38, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 11 } },
    DphyRow { mbps: 870, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 38, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 11 } },
    DphyRow { mbps: 860, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 37, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 11 } },
    DphyRow { mbps: 850, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 37, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 13, hs_trail: 10 } },
    DphyRow { mbps: 840, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 36, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 12, hs_trail: 10 } },
    DphyRow { mbps: 830, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 36, clk_post: 12, clk_trail: 8, hs_prepare: 8, hs_zero: 12, hs_trail: 10 } },
    DphyRow { mbps: 820, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 35, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 12, hs_trail: 10 } },
    DphyRow { mbps: 810, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 35, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 12, hs_trail: 10 } },
    DphyRow { mbps: 800, timing: Timing { lpx: 6, hs_exit: 10, clk_prepare: 7, clk_zero: 35, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 12, hs_trail: 10 } },
    DphyRow { mbps: 790, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 34, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 10 } },
    DphyRow { mbps: 780, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 34, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 10 } },
    DphyRow { mbps: 770, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 33, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 10 } },
    DphyRow { mbps: 760, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 33, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 10 } },
    DphyRow { mbps: 750, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 32, clk_post: 12, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 9 } },
    DphyRow { mbps: 740, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 32, clk_post: 11, clk_trail: 7, hs_prepare: 7, hs_zero: 11, hs_trail: 9 } },
    DphyRow { mbps: 730, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 31, clk_post: 11, clk_trail: 7, hs_prepare: 7, hs_zero: 10, hs_trail: 9 } },
    DphyRow { mbps: 720, timing: Timing { lpx: 5, hs_exit: 9, clk_prepare: 6, clk_zero: 31, clk_post: 11, clk_trail: 7, hs_prepare: 6, hs_zero: 10, hs_trail: 9 } },
    DphyRow { mbps: 710, timing: Timing { lpx: 5, hs_exit: 8, clk_prepare: 6, clk_zero: 31, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 10, hs_trail: 9 } },
    DphyRow { mbps: 700, timing: Timing { lpx: 5, hs_exit: 8, clk_prepare: 6, clk_zero: 30, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 10, hs_trail: 9 } },
    DphyRow { mbps: 690, timing: Timing { lpx: 5, hs_exit: 8, clk_prepare: 5, clk_zero: 30, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 10, hs_trail: 9 } },
    DphyRow { mbps: 680, timing: Timing { lpx: 5, hs_exit: 8, clk_prepare: 5, clk_zero: 29, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 9 } },
    DphyRow { mbps: 670, timing: Timing { lpx: 5, hs_exit: 8, clk_prepare: 5, clk_zero: 29, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 9 } },
    DphyRow { mbps: 660, timing: Timing { lpx: 4, hs_exit: 8, clk_prepare: 5, clk_zero: 28, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 9 } },
    DphyRow { mbps: 650, timing: Timing { lpx: 4, hs_exit: 8, clk_prepare: 5, clk_zero: 28, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 9 } },
    DphyRow { mbps: 640, timing: Timing { lpx: 4, hs_exit: 8, clk_prepare: 5, clk_zero: 28, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 8 } },
    DphyRow { mbps: 630, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 5, clk_zero: 27, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 9, hs_trail: 8 } },
    DphyRow { mbps: 620, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 5, clk_zero: 27, clk_post: 11, clk_trail: 6, hs_prepare: 6, hs_zero: 8, hs_trail: 8 } },
    DphyRow { mbps: 610, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 5, clk_zero: 26, clk_post: 10, clk_trail: 6, hs_prepare: 5, hs_zero: 8, hs_trail: 8 } },
    DphyRow { mbps: 600, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 5, clk_zero: 26, clk_post: 10, clk_trail: 6, hs_prepare: 5, hs_zero: 8, hs_trail: 8 } },
    DphyRow { mbps: 590, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 5, clk_zero: 25, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 8, hs_trail: 8 } },
    DphyRow { mbps: 580, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 4, clk_zero: 25, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 8, hs_trail: 8 } },
    DphyRow { mbps: 570, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 4, clk_zero: 24, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 8 } },
    DphyRow { mbps: 560, timing: Timing { lpx: 4, hs_exit: 7, clk_prepare: 4, clk_zero: 24, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 8 } },
    DphyRow { mbps: 550, timing: Timing { lpx: 4, hs_exit: 6, clk_prepare: 4, clk_zero: 24, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 8 } },
    DphyRow { mbps: 540, timing: Timing { lpx: 4, hs_exit: 6, clk_prepare: 4, clk_zero: 23, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 8 } },
    DphyRow { mbps: 530, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 23, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 7 } },
    DphyRow { mbps: 520, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 22, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 7, hs_trail: 7 } },
    DphyRow { mbps: 510, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 22, clk_post: 10, clk_trail: 5, hs_prepare: 5, hs_zero: 6, hs_trail: 7 } },
    DphyRow { mbps: 500, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 21, clk_post: 10, clk_trail: 5, hs_prepare: 4, hs_zero: 6, hs_trail: 7 } },
    DphyRow { mbps: 490, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 21, clk_post: 10, clk_trail: 5, hs_prepare: 4, hs_zero: 6, hs_trail: 7 } },
    DphyRow { mbps: 480, timing: Timing { lpx: 3, hs_exit: 6, clk_prepare: 4, clk_zero: 21, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 6, hs_trail: 7 } },
    DphyRow { mbps: 470, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 20, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 6, hs_trail: 7 } },
    DphyRow { mbps: 460, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 20, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 7 } },
    DphyRow { mbps: 450, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 19, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 7 } },
    DphyRow { mbps: 440, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 19, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 7 } },
    DphyRow { mbps: 430, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 18, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 7 } },
    DphyRow { mbps: 420, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 18, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 6 } },
    DphyRow { mbps: 410, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 17, clk_post: 9, clk_trail: 4, hs_prepare: 4, hs_zero: 5, hs_trail: 6 } },
    DphyRow { mbps: 400, timing: Timing { lpx: 3, hs_exit: 5, clk_prepare: 3, clk_zero: 17, clk_post: 9, clk_trail: 4, hs_prepare: 3, hs_zero: 4, hs_trail: 6 } },
    DphyRow { mbps: 390, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 3, clk_zero: 17, clk_post: 9, clk_trail: 4, hs_prepare: 3, hs_zero: 4, hs_trail: 6 } },
    DphyRow { mbps: 380, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 3, clk_zero: 16, clk_post: 9, clk_trail: 4, hs_prepare: 3, hs_zero: 4, hs_trail: 6 } },
    DphyRow { mbps: 370, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 16, clk_post: 9, clk_trail: 3, hs_prepare: 3, hs_zero: 4, hs_trail: 6 } },
    DphyRow { mbps: 360, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 15, clk_post: 9, clk_trail: 3, hs_prepare: 3, hs_zero: 4, hs_trail: 6 } },
    DphyRow { mbps: 350, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 15, clk_post: 9, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 6 } },
    DphyRow { mbps: 340, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 14, clk_post: 8, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 6 } },
    DphyRow { mbps: 330, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 14, clk_post: 8, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 6 } },
    DphyRow { mbps: 320, timing: Timing { lpx: 2, hs_exit: 4, clk_prepare: 2, clk_zero: 14, clk_post: 8, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 5 } },
    DphyRow { mbps: 310, timing: Timing { lpx: 2, hs_exit: 3, clk_prepare: 2, clk_zero: 13, clk_post: 8, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 5 } },
    DphyRow { mbps: 300, timing: Timing { lpx: 2, hs_exit: 3, clk_prepare: 2, clk_zero: 13, clk_post: 8, clk_trail: 3, hs_prepare: 3, hs_zero: 3, hs_trail: 5 } },
    DphyRow { mbps: 290, timing: Timing { lpx: 2, hs_exit: 3, clk_prepare: 2, clk_zero: 12, clk_post: 8, clk_trail: 3, hs_prepare: 2, hs_zero: 2, hs_trail: 5 } },
    DphyRow { mbps: 280, timing: Timing { lpx: 2, hs_exit: 3, clk_prepare: 2, clk_zero: 12, clk_post: 8, clk_trail: 3, hs_prepare: 2, hs_zero: 2, hs_trail: 5 } },
    DphyRow { mbps: 270, timing: Timing { lpx: 2, hs_exit: 3, clk_prepare: 2, clk_zero: 11, clk_post: 8, clk_trail: 3, hs_prepare: 2, hs_zero: 2, hs_trail: 5 } },
    DphyRow { mbps: 260, timing: Timing { lpx: 1, hs_exit: 3, clk_prepare: 1, clk_zero: 11, clk_post: 8, clk_trail: 3, hs_prepare: 2, hs_zero: 2, hs_trail: 5 } },
    DphyRow { mbps: 250, timing: Timing { lpx: 1, hs_exit: 3, clk_prepare: 1, clk_zero: 10, clk_post: 8, clk_trail: 2, hs_prepare: 2, hs_zero: 2, hs_trail: 5 } },
    DphyRow { mbps: 240, timing: Timing { lpx: 1, hs_exit: 3, clk_prepare: 1, clk_zero: 9, clk_post: 8, clk_trail: 2, hs_prepare: 2, hs_zero: 1, hs_trail: 5 } },
    DphyRow { mbps: 230, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 8, clk_post: 8, clk_trail: 2, hs_prepare: 2, hs_zero: 1, hs_trail: 5 } },
    DphyRow { mbps: 220, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 8, clk_post: 8, clk_trail: 2, hs_prepare: 2, hs_zero: 1, hs_trail: 5 } },
    DphyRow { mbps: 210, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 7, clk_post: 7, clk_trail: 2, hs_prepare: 2, hs_zero: 1, hs_trail: 4 } },
    DphyRow { mbps: 200, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 7, clk_post: 7, clk_trail: 2, hs_prepare: 2, hs_zero: 1, hs_trail: 4 } },
    DphyRow { mbps: 190, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 7, clk_post: 7, clk_trail: 2, hs_prepare: 1, hs_zero: 1, hs_trail: 4 } },
    DphyRow { mbps: 180, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 6, clk_post: 7, clk_trail: 2, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 170, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 6, clk_post: 7, clk_trail: 2, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 160, timing: Timing { lpx: 1, hs_exit: 2, clk_prepare: 1, clk_zero: 6, clk_post: 7, clk_trail: 2, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 150, timing: Timing { lpx: 1, hs_exit: 1, clk_prepare: 0, clk_zero: 5, clk_post: 7, clk_trail: 2, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 140, timing: Timing { lpx: 1, hs_exit: 1, clk_prepare: 0, clk_zero: 5, clk_post: 7, clk_trail: 1, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 130, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 4, clk_post: 7, clk_trail: 1, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 120, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 4, clk_post: 7, clk_trail: 1, hs_prepare: 1, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 110, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 3, clk_post: 7, clk_trail: 1, hs_prepare: 0, hs_zero: 0, hs_trail: 4 } },
    DphyRow { mbps: 100, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 3, clk_post: 7, clk_trail: 1, hs_prepare: 0, hs_zero: 0, hs_trail: 3 } },
    DphyRow { mbps: 90, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 2, clk_post: 7, clk_trail: 1, hs_prepare: 0, hs_zero: 0, hs_trail: 3 } },
    DphyRow { mbps: 80, timing: Timing { lpx: 0, hs_exit: 1, clk_prepare: 0, clk_zero: 2, clk_post: 6, clk_trail: 1, hs_prepare: 0, hs_zero: 0, hs_trail: 3 } },
];

/// The i.MX 8M Plus's DSIM (the behaviour before the variants).
pub const IMX8MP: Variant =
    Variant { base: 0x32E6_0000, margin_permille: LINK_MARGIN_PERMILLE, esc_default_hz: ESC_MAX, dphy_rows: &[] };

/// The i.MX 8M Nano's DSIM; the PLL reference is the caller's
/// (`mode_fit::IMX8MN_DSIM_REF_HZ`, 12 MHz, for NXP's clock plan).
pub const IMX8MN: Variant =
    Variant { base: 0x32E1_0000, margin_permille: 0, esc_default_hz: 20_000_000, dphy_rows: &NXP_LN14LPP_V1P2 };

/// The D-PHY timings `v` runs at a lane rate of `rate` bit/s: a row of
/// [`Variant::dphy_rows`] found the way NXP's `sec_mipi_dsim_config_dphy`
/// finds it (sec-dsim.c:1006-1035): the key is the rate in kHz rounded up
/// (`bit_clk`), then in MHz to nearest; the table, descending, is searched
/// with the kernel's `bsearch` and `dphy_timing_default_cmp` (a row within 5
/// MHz matches; sec_mipi_dsim.h:83-100), so a key exactly 5 MHz from two rows
/// gets the one the search probes first, as there.
///
/// A rate outside [`dphy_timing::RATE_MIN`]..=[`dphy_timing::RATE_MAX`]
/// (80-1500 Mbit/s) is refused with `-EINVAL` before the table is searched.
/// An accepted rate with no row gets [`dphy_timing::compute`]'s minimums: that
/// is every rate for an empty table ([`IMX8MP`]), and none for
/// [`NXP_LN14LPP_V1P2`], whose rows match keys of 75-2105 MHz.
///
/// Not taken over: NXP's halving of the key for 1280x720@60 on two lanes
/// (sec-dsim.c:1019-1033), a fine tuning for that one mode.
pub fn dphy_timing_for(v: &Variant, rate: u32) -> Result<Timing, i32> {
    if !(dphy_timing::RATE_MIN..=dphy_timing::RATE_MAX).contains(&rate) {
        return Err(-EINVAL);
    }
    let key = (rate.div_ceil(1000) + 500) / 1000;
    // the kernel's bsearch (lib/bsearch.c) over a descending table
    let (mut base, mut num) = (0usize, v.dphy_rows.len());
    while num > 0 {
        let pivot = base + (num >> 1);
        let row = &v.dphy_rows[pivot];
        if row.mbps.abs_diff(key) <= 5 {
            return Ok(row.timing);
        }
        if key < row.mbps {
            base = pivot + 1;
            num -= 1;
        }
        num >>= 1;
    }
    dphy_timing::compute(rate)
}

fn blank_wc(pixels: u32, byte_hz: u32, pixel_hz: u32) -> u32 {
    let bytes = u64::from(pixels) * u64::from(byte_hz) / u64::from(pixel_hz);
    (bytes as u32).saturating_sub(PACKET_OVERHEAD)
}

/// Everything [`attach`] writes, computed and range-checked before any write.
pub fn plan(l: &Link) -> Result<Plan, i32> {
    plan_for(&IMX8MP, l)
}

/// [`plan`] for `v`'s DSIM.
pub fn plan_for(v: &Variant, l: &Link) -> Result<Plan, i32> {
    let m = &l.mode;
    m.check()?;
    // a video link, and burst or sync pulses, not both (`SyncInform`: "pulse
    // mode is non-burst only"; sec-dsim.c:458-463 refuses the pair too)
    let both = dsi_flags::MODE_VIDEO_BURST | dsi_flags::MODE_VIDEO_SYNC_PULSE;
    if l.flags & dsi_flags::MODE_VIDEO == 0 || l.flags & both == both {
        return Err(-EINVAL);
    }
    if !(1..=4).contains(&l.lanes) || m.hactive > 2047 || m.vactive > 2047 {
        return Err(-EINVAL);
    }
    // MVPORCH / MSYNC line fields: VBP and the stable VFP 11 bits, VSA 10
    if m.vback > 0x7ff || m.vfront > 0x7ff || m.vsync > 0x3ff {
        return Err(-EINVAL);
    }
    // 24 bits a pixel over `lanes` lanes, and the packet overhead's margin
    let need = min_lane_rate_for(v, m.pixel_clock_hz, l.lanes);
    let pms = if l.lane_rate_hz != 0 {
        pll_pms(l.pll_ref_hz, l.lane_rate_hz)?
    } else {
        pll_pms_at_least(l.pll_ref_hz, u32::try_from(need).map_err(|_| -EINVAL)?)?
    };
    let timing = dphy_timing_for(v, pms.fout_hz)?;
    let byte_hz = pms.fout_hz / 8;
    let esc_max = if l.esc_max_hz == 0 { v.esc_default_hz } else { l.esc_max_hz }.min(ESC_MAX);
    let esc_div = byte_hz.div_ceil(esc_max);
    if esc_div == 0 || esc_div > 0xffff {
        return Err(-EINVAL);
    }
    // the link must carry the pixels and every line's packet overhead
    if u64::from(pms.fout_hz) < need {
        return Err(-EINVAL);
    }
    Ok(Plan {
        pms,
        plltmr: pll_timer(l.pll_ref_hz, pms.p),
        byte_hz,
        esc_div,
        esc_hz: byte_hz / esc_div,
        timing,
        hfp: blank_wc(m.hfront, byte_hz, m.pixel_clock_hz),
        hbp: blank_wc(m.hback, byte_hz, m.pixel_clock_hz),
        hsa: blank_wc(m.hsync, byte_hz, m.pixel_clock_hz),
    })
}

/// [`attach`]'s steps, for a failure report and the C side's `stage`.
pub mod step {
    pub const PLAN: u32 = 1;
    pub const PLL: u32 = 2;
    pub const RESET: u32 = 3;
    pub const LANES: u32 = 4;
    /// Configured, clock lane in HS, data lanes held in stop state.
    pub const HELD: u32 = 5;
    /// `ForceStopstate` released: video flows when the LCDIF sends it.
    pub const VIDEO: u32 = 6;
}

/// A failure and the step it happened in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub step: u32,
    pub errno: i32,
}

fn rd(m: &impl Mmio, base: usize, off: u32) -> u32 {
    m.read32(base + off as usize)
}

fn wr(m: &impl Mmio, base: usize, off: u32, v: u32) {
    m.write32(base + off as usize, v)
}

fn poll(
    m: &impl Mmio,
    base: usize,
    env: &impl Env,
    limit_us: u32,
    mut ok: impl FnMut(&dyn Fn(u32) -> u32) -> bool,
) -> bool {
    let mut waited = 0;
    loop {
        if ok(&|off| rd(m, base, off)) {
            return true;
        }
        if waited >= limit_us {
            return false;
        }
        env.busy_wait_us(POLL_US);
        waited += POLL_US;
    }
}

fn lane_bits(lanes: u32) -> u32 {
    (1 << lanes) - 1
}

/// `CLKCTRL` with every clock this link needs and the HS clock request.
pub fn clkctrl(p: &Plan, lanes: u32) -> u32 {
    r::dsi_clkctrl::TXREQUESTHSCLK_MASK
        | r::dsi_clkctrl::ESCCLKEN_MASK
        | r::dsi_clkctrl::BYTECLKEN_MASK
        | field(r::dsi_clkctrl::LANEESCCLKEN_MASK, (lane_bits(lanes) << 1) | 1)
        | field(r::dsi_clkctrl::ESCPRESCALER_MASK, p.esc_div)
}

/// `CONFIG` for a 24-bit RGB link to a device that asks for `flags`
/// ([`dsi_flags`]).
pub fn config(lanes: u32, flags: u32) -> u32 {
    let set = |flag, mask| if flags & flag != 0 { mask } else { 0 };
    set(dsi_flags::MODE_VIDEO, r::dsi_config::VIDEOMODE_MASK)
        | set(dsi_flags::MODE_VIDEO_BURST, r::dsi_config::BURSTMODE_MASK)
        | set(dsi_flags::MODE_VIDEO_SYNC_PULSE, r::dsi_config::SYNCINFORM_MASK)
        | set(dsi_flags::MODE_NO_EOT_PACKET, r::dsi_config::EOT_R03_MASK)
        | set(dsi_flags::MODE_VIDEO_HSE, r::dsi_config::HSEDISABLEMODE_MASK)
        | field(r::dsi_config::MAINPIXFORMAT_MASK, 0b111)
        | field(r::dsi_config::NUMOFDATLANE_MASK, lanes - 1)
        | field(r::dsi_config::LANEEN_MASK, (lane_bits(lanes) << 1) | 1)
}

/// Bring the link up to the point where the clock lane runs in HS and the
/// data lanes are held in stop state (`ForceStopstate`), with the mode
/// programmed and `MainStandby` set: everything but video. [`video_start`]
/// releases the data lanes. The PLL's reference clock (MEDIA_MIPI_PHY1_REF),
/// MIPI_PHY1's power and the block's clocks and resets are the caller's
/// (soc::imx8mp::media), and the pixel clock must run (RM Table 13-26 case
/// 16: the software reset is synchronous).
pub fn attach(m: &impl Mmio, base: usize, env: &impl Env, l: &Link) -> Result<Plan, Failed> {
    attach_for(&IMX8MP, m, base, env, l)
}

/// [`attach`] for `v`'s DSIM (`base` is `v.base` or the test model's).
pub fn attach_for(v: &Variant, m: &impl Mmio, base: usize, env: &impl Env, l: &Link) -> Result<Plan, Failed> {
    let at = |step| move |errno| Failed { step, errno };
    let p = plan_for(v, l).map_err(at(step::PLAN))?;

    // Table 13-26 case 16: the PLL with the escape prescaler, then reset.
    wr(m, base, r::DSI_PLLTMR, p.plltmr);
    wr(m, base, r::DSI_CLKCTRL, r::dsi_clkctrl::ESCCLKEN_MASK | field(r::dsi_clkctrl::ESCPRESCALER_MASK, p.esc_div));
    wr(m, base, r::DSI_PLLCTRL, r::dsi_pllctrl::PLLEN_MASK | field(r::dsi_pllctrl::PMS_MASK, p.pms.field()));
    if !poll(m, base, env, PLL_WAIT_US, |rd| rd(r::DSI_STATUS) & r::dsi_status::PLLSTABLE_MASK != 0) {
        return Err(Failed { step: step::PLL, errno: -ETIMEDOUT });
    }
    wr(m, base, r::DSI_SWRST, r::dsi_swrst::SWRST_MASK);
    if !poll(m, base, env, SWRST_WAIT_US, |rd| {
        rd(r::DSI_SWRST) & r::dsi_swrst::SWRST_MASK == 0 && rd(r::DSI_STATUS) & r::dsi_status::SWRSTRLS_MASK != 0
    }) {
        return Err(Failed { step: step::RESET, errno: -ETIMEDOUT });
    }
    // INTSRC: write one to clear (Table 13-26 case 13)
    let pending = rd(m, base, r::DSI_INTSRC);
    wr(m, base, r::DSI_INTSRC, pending);

    // "re-configure all registers"
    let t = &p.timing;
    wr(
        m,
        base,
        r::DSI_PHYTIMING,
        field(r::dsi_phytiming::M_TLPXCTL_MASK, t.lpx) | field(r::dsi_phytiming::M_THSEXITCTL_MASK, t.hs_exit),
    );
    wr(
        m,
        base,
        r::DSI_PHYTIMING1,
        field(r::dsi_phytiming1::M_TCLKPRPRCTL_MASK, t.clk_prepare)
            | field(r::dsi_phytiming1::M_TCLKZEROCTL_MASK, t.clk_zero)
            | field(r::dsi_phytiming1::M_TCLKPOSTCTL_MASK, t.clk_post)
            | field(r::dsi_phytiming1::M_TCLKTRAILCTL_MASK, t.clk_trail),
    );
    wr(
        m,
        base,
        r::DSI_PHYTIMING2,
        field(r::dsi_phytiming2::M_THSPRPRCTL_MASK, t.hs_prepare)
            | field(r::dsi_phytiming2::M_THSZEROCTL_MASK, t.hs_zero)
            | field(r::dsi_phytiming2::M_THSTRAILCTL_MASK, t.hs_trail),
    );
    wr(m, base, r::DSI_CLKCTRL, clkctrl(&p, l.lanes));
    let ninit = r::dsi_fifoctrl::NINITRX_MASK
        | r::dsi_fifoctrl::NINITSFR_MASK
        | r::dsi_fifoctrl::NINITI80_MASK
        | r::dsi_fifoctrl::NINITSUB_MASK
        | r::dsi_fifoctrl::NINITMAIN_MASK;
    let fifo = rd(m, base, r::DSI_FIFOCTRL) & !ninit;
    wr(m, base, r::DSI_FIFOCTRL, fifo);
    env.sleep_ms(1);
    wr(m, base, r::DSI_FIFOCTRL, fifo | ninit);
    env.sleep_ms(1);

    // the lanes on; every data lane and the clock lane in stop state (or the
    // clock lane already in HS: TxRequestHsClk is set)
    wr(m, base, r::DSI_CONFIG, config(l.lanes, l.flags));
    let dat = field(r::dsi_status::STOPSTATEDAT_MASK, lane_bits(l.lanes));
    if !poll(m, base, env, LANE_WAIT_US, |rd| {
        let s = rd(r::DSI_STATUS);
        s & dat == dat && s & (r::dsi_status::STOPSTATECLK_MASK | r::dsi_status::TXREADYHSCLK_MASK) != 0
    }) {
        return Err(Failed { step: step::LANES, errno: -EIO });
    }
    // hold the data lanes until the receiver is ready (risk R5): no command
    // lines in the VFP, the stop-state count 0 (it only times the automatic
    // BTA after a read, which is never sent)
    wr(m, base, r::DSI_ESCMODE, r::dsi_escmode::FORCESTOPSTATE__MASK);

    let md = &l.mode;
    wr(
        m,
        base,
        r::DSI_MVPORCH,
        field(r::dsi_mvporch::CMDALLOW_MASK, 0)
            | field(r::dsi_mvporch::STABLEVFP_MASK, md.vfront)
            | field(r::dsi_mvporch::MAINVBP_MASK, md.vback),
    );
    wr(
        m,
        base,
        r::DSI_MHPORCH,
        field(r::dsi_mhporch::MAINHFP_MASK, p.hfp) | field(r::dsi_mhporch::MAINHBP_MASK, p.hbp),
    );
    wr(m, base, r::DSI_MSYNC, field(r::dsi_msync::MAINVSA_MASK, md.vsync) | field(r::dsi_msync::MAINHSA_MASK, p.hsa));
    let res = field(r::dsi_mdresol::MAINVRESOL_MASK, md.vactive) | field(r::dsi_mdresol::MAINHRESOL_MASK, md.hactive);
    wr(m, base, r::DSI_MDRESOL, res);
    wr(m, base, r::DSI_MDRESOL, res | r::dsi_mdresol::MAINSTANDBY_MASK);
    Ok(p)
}

/// Release the data lanes: video packets go out as the LCDIF sends lines.
pub fn video_start(m: &impl Mmio, base: usize) {
    let v = rd(m, base, r::DSI_ESCMODE);
    wr(m, base, r::DSI_ESCMODE, v & !r::dsi_escmode::FORCESTOPSTATE__MASK);
}

/// True while the data lanes are held ([`attach`] done, [`video_start`] not).
pub fn is_held(m: &impl Mmio, base: usize) -> bool {
    rd(m, base, r::DSI_ESCMODE) & r::dsi_escmode::FORCESTOPSTATE__MASK != 0
}

/// Stop: lanes held, no standby, clocks and HS request off, PLL off.
pub fn disable(m: &impl Mmio, base: usize) {
    let e = rd(m, base, r::DSI_ESCMODE);
    wr(m, base, r::DSI_ESCMODE, e | r::dsi_escmode::FORCESTOPSTATE__MASK);
    let md = rd(m, base, r::DSI_MDRESOL);
    wr(m, base, r::DSI_MDRESOL, md & !r::dsi_mdresol::MAINSTANDBY_MASK);
    let c = rd(m, base, r::DSI_CLKCTRL);
    wr(
        m,
        base,
        r::DSI_CLKCTRL,
        c & !(r::dsi_clkctrl::TXREQUESTHSCLK_MASK
            | r::dsi_clkctrl::ESCCLKEN_MASK
            | r::dsi_clkctrl::BYTECLKEN_MASK
            | r::dsi_clkctrl::LANEESCCLKEN_MASK),
    );
    let pl = rd(m, base, r::DSI_PLLCTRL);
    wr(m, base, r::DSI_PLLCTRL, pl & !r::dsi_pllctrl::PLLEN_MASK);
}

/// `STATUS` as it stands.
pub fn status(m: &impl Mmio, base: usize) -> u32 {
    rd(m, base, r::DSI_STATUS)
}

pub fn pll_is_stable(m: &impl Mmio, base: usize) -> bool {
    status(m, base) & r::dsi_status::PLLSTABLE_MASK != 0
}

pub fn hs_clock_is_ready(m: &impl Mmio, base: usize) -> bool {
    status(m, base) & r::dsi_status::TXREADYHSCLK_MASK != 0
}

/// The PLL setting programmed now (`PLLCTRL`), with its output at `fin`.
pub fn programmed_pms(m: &impl Mmio, base: usize, fin: u32) -> Option<Pms> {
    let v = rd(m, base, r::DSI_PLLCTRL);
    if v & r::dsi_pllctrl::PLLEN_MASK == 0 {
        return None;
    }
    let mut p = Pms::from_field(crate::mmio::get(r::dsi_pllctrl::PMS_MASK, v));
    if p.p == 0 || p.m == 0 {
        return None;
    }
    p.fout_hz = (u64::from(fin) * u64::from(p.m) / (u64::from(p.p) << p.s)) as u32;
    Some(p)
}

#[cfg(test)]
mod imx8mn_tests;
#[cfg(any(feature = "imx8mn", test))]
pub mod mode_fit;
#[cfg(test)]
mod tests;
