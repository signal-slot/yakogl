// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano EVK's display chain put together: eLCDIF -> Samsung DSIM
//! -> ADV7535 -> HDMI, from the pieces that drive each block
//! ([`super::disp_clk`], [`super::video_pll`], [`crate::ip::elcdif`],
//! [`crate::ip::samsung_dsim`] with [`IMX8MN`], [`crate::ip::imx_i2c`],
//! [`crate::ip::adv7535`], [`crate::ip::edid`], `samsung_dsim::mode_fit`).
//! This module adds the order, the mode choice and the two power domains;
//! it writes no register of those blocks itself.
//!
//! Two calls, so that the caller can draw a framebuffer of the chosen size
//! between them (the eLCDIF has no stride register: the buffer is exactly
//! the mode's size, `ip::elcdif` rule 4):
//!
//! [`prepare`]:
//! 1. Clocks: VIDEO_PLL1 and the display roots for the fallback mode's
//!    148.5 MHz, CCGR93 ([`disp_clk::enable_display_roots`]).
//! 2. Block control: the GPC's DISPMIX domain up with its ADB400 handshake
//!    ([`gpc`]); then the eLCDIF's release ([`disp_clk::lcdif_release`],
//!    whose `power_up` step is DISPMIX again, already up: Linux powers the
//!    `lcdif` blk-ctrl domain's GPC domain `pgc_dispmix` there and only
//!    counts a reference, K:dts/imx8mn.dtsi:1210-1216); then the DSIM's
//!    ([`dsim_release`]) with the GPC's MIPI domain at the same point.
//! 3. I2C2's root and gate ([`disp_clk::enable_i2c2`]), the controller at
//!    400 kHz (the caller's `i2c_init`; `imx8mn-evk.dtsi:273`), the ADV7535's
//!    probe ([`Bridge::init`]) and EDID block 0 ([`Bridge::read_edid_block`]).
//! 4. The mode ([`choose`]): the EDID's preferred mode if `mode_fit` accepts
//!    it at the lanes the bridge will run it on and it fits the caller's
//!    buffer; else 1920x1080@60 (CEA VIC 16). One console line:
//!    `display: mode WxH@<pixel clock Hz> from edid|fallback, fit <verdict>`.
//!
//! [`start`]:
//! 5. VIDEO_PLL1 and the pixel root for the chosen pixel clock (again
//!    [`disp_clk::enable_display_roots`], which writes only what changed).
//! 6. The eLCDIF: reset, timing, framebuffer (XRGB8888, stride = width x 4).
//! 7. The DSIM: [`samsung_dsim::attach_for`] with [`IMX8MN`], the lane rate
//!    `mode_fit` found, the 12 MHz reference, non-burst; data lanes held.
//! 8. The eLCDIF's `enable()`, then [`samsung_dsim::video_start`].
//! 9. The ADV7535 ([`Bridge::start`]): the timing generator, lanes, HDMI.
//!
//! The lanes. The EVK's DT gives `adi,dsi-lanes = <4>` and NXP's kernel keeps
//! 4 for every mode (`mode_fit` module text, "The lane count"). The tree's
//! ADV7535 port ([`Bridge::start`]) follows mainline Linux's
//! `adv7533_mode_fixup` and programs 3 lanes into the part for a mode of
//! 80 MHz or less ([`adv7535::dsi_lanes`]). The DSIM must send on the lanes
//! the part listens on, so the DSIM runs [`Fit::fixup_lanes`]: 4 for
//! 1080p, 3 for the 800x800 modes (47.25 and 59.4 MHz). `mode_fit` is asked
//! at 4 lanes (the DT's count, its verdict) and again at the fixup count;
//! both must accept. Which of the two the board's ADV7535 really wants is
//! not measured.
//!
//! GPC (base 0x303A_0000). The 8M Nano's GPCv2 layout is Linux's
//! `imx8m_pgc_regs` (K:drivers/pmdomain/imx/gpcv2.c, v6.12: A53 mapping
//! 0x0EC, power-up request 0x0F8, ADB400 handshake 0x1FC; `GPC_PGC_CTRL(n)`
//! at 0x800 + 0x40 n, `PCR` bit 0), the same numbers the board's devicetree
//! names for the GPU (`imx8mn-soc-vs-imx8mp.md`, 1.3). The i.MX 8M Plus's
//! `soc::imx8mp::gpc` has the request at 0x0D8, so it is not reused. The two
//! display domains (`docs/notes/imx8mn-display-path.md`, (d)): DISPMIX, PGC
//! 26 (0xE80), request bit 10, mapping bit 12, handshake request bit 7 and
//! acknowledge bit 25; MIPI, PGC 16 (0xC00), request bit 0, mapping bit 2,
//! no handshake. The power-up is `imx_pgc_power_up` (gpcv2.c): mapping set
//! (done at probe there), request set and polled clear (1 ms), `PCR`
//! cleared, 5 us, then the handshake request set and its acknowledge polled
//! set (1 ms).
//!
//! The DSIM's block-control release (`dsim_release`) is the generic
//! power-on of K:drivers/pmdomain/imx/imx8m-blk-ctrl.c:128-186 for the
//! `mipi-dsi` domain (:711-719): reset bits 0 and 1 and the D-PHY master
//! reset `GPR_MIPI_RESET_DIV` bit 17 asserted, clock bits 0 and 1 set, the
//! GPC domain (MIPI) up, 5 us, the reset bits and bit 17 released. The bus
//! bit 8 is [`disp_clk::lcdif_release`]'s, which runs first.
//!
//! Not here: the I2C2 pads (the caller's pin mux), the framebuffer's memory
//! and cache maintenance, GPU rendering, a second EDID block (the parser
//! reads the base block only), hot-plug. Nothing here has run on the board.

use super::disp_clk::{self, CLK_EN_CSR, SFT_RSTN_CSR};
use super::video_pll;
use crate::env::Env;
use crate::errno::{EINVAL, ETIMEDOUT};
use crate::ip::adv7535::{self, Bridge, Config, Sink, EDID_BLOCK};
use crate::ip::edid;
use crate::ip::elcdif::{self, Convention, Elcdif, Format, Polarity, Timing};
use crate::ip::samsung_dsim::mode_fit::{self, Fit, Rule, IMX8MN_DSIM_REF_HZ};
use crate::ip::samsung_dsim::{self, Link, IMX8MN};
use crate::mmio::Mmio;
use crate::video::{VideoMode, FHD1080_60};
use crate::ylog;
use core::fmt;

/// The EVK's `adi,dsi-lanes` (K:dts/imx8mn-evk.dtsi:285).
pub const DT_LANES: u32 = 4;
/// I2C2's rate (K:dts/imx8mn-evk.dtsi:273).
pub const I2C_HZ: u32 = 400_000;
/// Bytes a pixel in the framebuffer (XRGB8888).
pub const FB_BPP: u32 = 4;
/// The mode used when the EDID gives none that fits.
pub const FALLBACK: VideoMode = FHD1080_60;

/// The blocks' bases: the physical addresses, or where the caller mapped them.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bases {
    pub ccm: usize,
    pub anatop: usize,
    pub gpc: usize,
    pub blk: usize,
    pub lcdif: usize,
    pub dsim: usize,
    pub i2c2: usize,
}

/// The physical bases (IMX8MNRM memory map; the modules' constants).
pub const PHYS: Bases = Bases {
    ccm: disp_clk::CCM_BASE,
    anatop: video_pll::ANATOP_BASE,
    gpc: gpc::BASE,
    blk: disp_clk::DISPLAY_BLK_CTRL_BASE,
    lcdif: 0x32E0_0000,
    dsim: IMX8MN.base,
    i2c2: 0x30A3_0000,
};

/// The i.MX 8M Nano's GPCv2: the two display domains (module text).
pub mod gpc {
    use crate::env::Env;
    use crate::errno::ETIMEDOUT;
    use crate::mmio::Mmio;

    pub const BASE: usize = 0x303A_0000;
    /// `GPC_PGC_CPU_0_1_MAPPING` (A53 domain mapping).
    pub const A53_MAPPING: usize = 0x0EC;
    /// `GPC_PU_PGC_SW_PUP_REQ`.
    pub const PUP_REQ: usize = 0x0F8;
    /// `GPC_PU_PWRHSK`.
    pub const PU_PWRHSK: usize = 0x1FC;
    /// `GPC_PGC_CTRL(n)`'s `PCR`.
    pub const PGC_PCR: u32 = 1 << 0;
    /// Bound of each wait (gpcv2.c: `USEC_PER_MSEC`), us.
    pub const POLL_US: u32 = 1000;
    /// After the request (gpcv2.c: "delay for reset to propagate"), us.
    pub const SETTLE_US: u32 = 5;

    pub const fn pgc_ctrl(n: u32) -> usize {
        0x800 + 0x40 * n as usize
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Domain {
        pub name: &'static str,
        pub pup: u32,
        pub map: u32,
        pub pgc: u32,
        /// ADB400 handshake (request, acknowledge) bits.
        pub hsk: Option<(u32, u32)>,
    }

    pub const DISPMIX: Domain =
        Domain { name: "dispmix", pup: 1 << 10, map: 1 << 12, pgc: 26, hsk: Some((1 << 7, 1 << 25)) };
    pub const MIPI: Domain = Domain { name: "mipi", pup: 1 << 0, map: 1 << 2, pgc: 16, hsk: None };

    fn poll(m: &impl Mmio, env: &impl Env, a: usize, mask: u32, want: u32) -> bool {
        for _ in 0..POLL_US {
            if m.read32(a) & mask == want {
                return true;
            }
            env.busy_wait_us(1);
        }
        m.read32(a) & mask == want
    }

    /// Power `d` up (module text). `-ETIMEDOUT` when the request does not
    /// clear or the handshake is not acknowledged.
    pub fn power_up(m: &impl Mmio, base: usize, env: &impl Env, d: &Domain) -> Result<(), i32> {
        m.modify32(base + A53_MAPPING, d.map, d.map);
        m.modify32(base + PUP_REQ, d.pup, d.pup);
        if !poll(m, env, base + PUP_REQ, d.pup, 0) {
            return Err(-ETIMEDOUT);
        }
        m.modify32(base + pgc_ctrl(d.pgc), PGC_PCR, 0);
        env.busy_wait_us(SETTLE_US);
        if let Some((req, ack)) = d.hsk {
            m.modify32(base + PU_PWRHSK, req, req);
            if !poll(m, env, base + PU_PWRHSK, ack, ack) {
                return Err(-ETIMEDOUT);
            }
        }
        Ok(())
    }

    /// True when `d`'s handshake is acknowledged (a domain without one: its
    /// power-up request is not pending).
    pub fn is_up(m: &impl Mmio, base: usize, d: &Domain) -> bool {
        match d.hsk {
            Some((_, ack)) => m.read32(base + PU_PWRHSK) & ack != 0,
            None => m.read32(base + PUP_REQ) & d.pup == 0,
        }
    }
}

/// DISPLAY_BLK_CTRL's DSIM bits: `SFT_EN_MIPI_DSI_PCLK` 0, `_CLKREF` 1.
pub const DSIM_BITS: u32 = (1 << 0) | (1 << 1);
/// `GPR_MIPI_RESET_DIV` and its `GPR_MIPI_M_RESETN` (the D-PHY master).
pub const GPR_MIPI_RESET_DIV: usize = 0x08;
pub const MIPI_M_RESETN: u32 = 1 << 17;

/// Release the DSIM and its D-PHY in DISPLAY_BLK_CTRL (module text); the
/// bus bit must be up ([`disp_clk::lcdif_release`]). `power_up`'s error is
/// returned with the block still in reset.
pub fn dsim_release(
    m: &impl Mmio,
    blk: usize,
    env: &impl Env,
    power_up: impl FnOnce() -> Result<(), i32>,
) -> Result<(), i32> {
    m.modify32(blk + SFT_RSTN_CSR, DSIM_BITS, 0);
    m.modify32(blk + GPR_MIPI_RESET_DIV, MIPI_M_RESETN, 0);
    m.modify32(blk + CLK_EN_CSR, DSIM_BITS, DSIM_BITS);
    power_up()?;
    env.busy_wait_us(disp_clk::RESET_PROPAGATE_US);
    m.modify32(blk + SFT_RSTN_CSR, DSIM_BITS, DSIM_BITS);
    m.modify32(blk + GPR_MIPI_RESET_DIV, MIPI_M_RESETN, MIPI_M_RESETN);
    Ok(())
}

/// Where the mode came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Edid,
    Fallback,
}

/// What was said of the EDID's preferred mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// `mode_fit` accepts it (it is the mode).
    Ok,
    /// `mode_fit` refuses it at `lanes` lanes for `rule`.
    Refused { lanes: u32, rule: Rule },
    /// No EDID or no preferred mode in it (the read's or parser's errno).
    NoEdid(i32),
    /// It fits the chain but not the caller's framebuffer.
    TooBig { width: u32, height: u32 },
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Verdict::Ok => f.write_str("ok"),
            Verdict::Refused { lanes, rule } => write!(f, "refused {:?} at {} lanes", rule, lanes),
            Verdict::NoEdid(e) => write!(f, "no-edid {}", e),
            Verdict::TooBig { width, height } => write!(f, "too-big {}x{}", width, height),
        }
    }
}

/// The mode and what carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub mode: VideoMode,
    pub source: Source,
    pub verdict: Verdict,
    /// The lanes the DSIM and the ADV7535 run (module text, "The lanes").
    pub lanes: u32,
    /// `mode_fit` at [`Choice::lanes`].
    pub fit: Fit,
}

/// `mode_fit` at the DT's lanes, then at the lanes the bridge will run.
fn fit_both(m: &VideoMode) -> Result<(u32, Fit), (u32, Rule)> {
    let f4 = mode_fit::fit(m, DT_LANES, IMX8MN_DSIM_REF_HZ).map_err(|r| (DT_LANES, r))?;
    let lanes = u32::from(f4.fixup_lanes);
    if lanes == DT_LANES {
        return Ok((lanes, f4));
    }
    mode_fit::fit(m, lanes, IMX8MN_DSIM_REF_HZ).map(|f| (lanes, f)).map_err(|r| (lanes, r))
}

/// The mode for `edid` (the bytes read, or the read's errno) and a
/// framebuffer of `fb_bytes`.
pub fn choose(edid: Result<&[u8], i32>, fb_bytes: usize) -> Result<Choice, i32> {
    let verdict = match edid.and_then(edid::preferred) {
        Err(e) => Verdict::NoEdid(e),
        Ok(m) => match fit_both(&m) {
            Err((lanes, rule)) => Verdict::Refused { lanes, rule },
            Ok(_) if m.hactive as usize * m.vactive as usize * FB_BPP as usize > fb_bytes => {
                Verdict::TooBig { width: m.hactive, height: m.vactive }
            }
            Ok((lanes, fit)) => {
                return Ok(Choice { mode: m, source: Source::Edid, verdict: Verdict::Ok, lanes, fit });
            }
        },
    };
    let m = FALLBACK;
    if m.hactive as usize * m.vactive as usize * FB_BPP as usize > fb_bytes {
        return Err(-EINVAL);
    }
    let (lanes, fit) = fit_both(&m).map_err(|_| -EINVAL)?;
    Ok(Choice { mode: m, source: Source::Fallback, verdict, lanes, fit })
}

/// The console line of [`prepare`].
pub fn log_line(env: &impl Env, c: &Choice) {
    let from = match c.source {
        Source::Edid => "edid",
        Source::Fallback => "fallback",
    };
    ylog!(
        env,
        Inf,
        "display: mode {}x{}@{} from {}, fit {}",
        c.mode.hactive,
        c.mode.vactive,
        c.mode.pixel_clock_hz,
        from,
        c.verdict
    );
}

/// The steps of [`prepare`] and [`start`], for a failure report.
pub mod stage {
    pub const CLOCKS: u32 = 1;
    pub const DISPMIX: u32 = 2;
    pub const LCDIF_RELEASE: u32 = 3;
    pub const DSIM_RELEASE: u32 = 4;
    pub const I2C: u32 = 5;
    pub const BRIDGE_PROBE: u32 = 6;
    pub const MODE: u32 = 7;
    pub const PIXEL_CLOCK: u32 = 8;
    pub const LCDIF: u32 = 9;
    pub const DSIM: u32 = 10;
    pub const BRIDGE_START: u32 = 11;
}

/// A failure and the stage it happened in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub stage: u32,
    pub errno: i32,
}

fn at(stage: u32) -> impl Fn(i32) -> Failed {
    move |errno| Failed { stage, errno }
}

/// Steps 1-4 (module text). `os` is the OS's services, `bus` the ADV7535's
/// four I2C maps (`imx_i2c::Adv7535Bus` on the board), `i2c_init` brings
/// the I2C controller up at the root rate it is given. An EDID that cannot
/// be read is a fallback, not a failure.
pub fn prepare<M: Mmio, E: Env, B: Env>(
    m: &M,
    os: &E,
    bus: &B,
    b: &Bases,
    i2c_init: impl FnOnce(u32) -> Result<(), i32>,
    fb_bytes: usize,
) -> Result<Choice, Failed> {
    disp_clk::enable_display_roots(m, b.ccm, b.anatop, os, FALLBACK.pixel_clock_hz).map_err(at(stage::CLOCKS))?;
    gpc::power_up(m, b.gpc, os, &gpc::DISPMIX).map_err(at(stage::DISPMIX))?;
    disp_clk::lcdif_release(
        m,
        b.blk,
        os,
        || {
            if gpc::is_up(m, b.gpc, &gpc::DISPMIX) {
                Ok(())
            } else {
                Err(-ETIMEDOUT)
            }
        },
    )
    .map_err(at(stage::LCDIF_RELEASE))?;
    dsim_release(m, b.blk, os, || gpc::power_up(m, b.gpc, os, &gpc::MIPI)).map_err(at(stage::DSIM_RELEASE))?;
    let rate = disp_clk::enable_i2c2(m, b.ccm).map_err(at(stage::I2C))?;
    i2c_init(rate).map_err(at(stage::I2C))?;
    let bridge = Bridge::new(bus);
    bridge.init(&Config::new(DT_LANES as u8)).map_err(at(stage::BRIDGE_PROBE))?;
    let mut block = [0u8; EDID_BLOCK];
    let read = bridge.read_edid_block(0, &mut block);
    let c = choose(read.map(|()| &block[..]), fb_bytes).map_err(at(stage::MODE))?;
    log_line(os, &c);
    Ok(c)
}

/// The eLCDIF timing for `m` (front, sync, back porches as they are; the
/// polarity flags are the mode's, which [`Convention::Nxp`] inverts).
pub fn lcdif_timing(m: &VideoMode) -> Timing {
    Timing {
        pixel_clock_hz: m.pixel_clock_hz,
        h_active: m.hactive,
        h_front: m.hfront,
        h_sync: m.hsync,
        h_back: m.hback,
        v_active: m.vactive,
        v_front: m.vfront,
        v_sync: m.vsync,
        v_back: m.vback,
        pol: Polarity { hsync_low: !m.hsync_high, vsync_low: !m.vsync_high, de_low: !m.de_high, pxck_falling: false },
    }
}

/// What the ADV7535 is told of the sink: HDMI, the VIC of 1080p60 when
/// that is the mode (none otherwise), the aspect from the active size.
pub fn sink_for(m: &VideoMode) -> Sink {
    Sink {
        hdmi: true,
        vic: if *m == FHD1080_60 { 16 } else { 0 },
        aspect_16_9: m.hactive * 9 >= m.vactive * 16,
        refresh_hz: (m.refresh_mhz(m.pixel_clock_hz) + 500) / 1000,
    }
}

/// Steps 5-9 (module text): scan out `fb_phys` (a buffer of the chosen
/// mode's size, XRGB8888, already written and cleaned from the caches).
pub fn start<M: Mmio, E: Env, B: Env>(
    m: &M,
    os: &E,
    bus: &B,
    b: &Bases,
    c: &Choice,
    fb_phys: u64,
) -> Result<(), Failed> {
    let md = &c.mode;
    let plan =
        disp_clk::enable_display_roots(m, b.ccm, b.anatop, os, md.pixel_clock_hz).map_err(at(stage::PIXEL_CLOCK))?;
    let real = plan.pll_hz / plan.div;
    if real != md.pixel_clock_hz {
        ylog!(os, Wrn, "display: pixel clock {} Hz for a {} Hz mode", real, md.pixel_clock_hz);
    }
    let mut lcd = Elcdif::new(m, os, b.lcdif, Convention::Nxp);
    lcd.reset().map_err(at(stage::LCDIF))?;
    lcd.configure(&lcdif_timing(md), Format::Xrgb8888).map_err(at(stage::LCDIF))?;
    lcd.set_framebuffer(fb_phys, md.hactive * FB_BPP, Format::Xrgb8888).map_err(at(stage::LCDIF))?;
    let link = Link {
        mode: *md,
        lanes: c.lanes,
        pll_ref_hz: IMX8MN_DSIM_REF_HZ,
        lane_rate_hz: c.fit.lane_rate_hz,
        esc_max_hz: 0,
        burst: false,
    };
    samsung_dsim::attach_for(&IMX8MN, m, b.dsim, os, &link)
        .map_err(|f| Failed { stage: stage::DSIM, errno: f.errno })?;
    lcd.enable().map_err(at(stage::LCDIF))?;
    samsung_dsim::video_start(m, b.dsim);
    let cfg = Config::new(DT_LANES as u8);
    Bridge::new(bus).start(&cfg, md, &sink_for(md)).map_err(at(stage::BRIDGE_START))?;
    Ok(())
}

/// The scan-out's [`elcdif::Status`] now.
pub fn lcdif_status<M: Mmio, E: Env>(m: &M, os: &E, b: &Bases) -> elcdif::Status {
    Elcdif::new(m, os, b.lcdif, Convention::Nxp).status()
}

/// The lanes `adv7535` itself would pick for `m` (re-exported for callers
/// that report it).
pub fn bridge_lanes(m: &VideoMode) -> u8 {
    adv7535::dsi_lanes(m)
}

/// The C side: driver/samples/imx8mn_display800 (its `src/imx8mn_display.h`
/// is the twin of these structs and pins their sizes).
pub mod ffi {
    use super::*;

    /// The chosen mode as [`prepare`] left it, handed back to [`start`].
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct YdImx8mnMode {
        pub pixel_clock_hz: u32,
        pub hactive: u32,
        pub hfront: u32,
        pub hsync: u32,
        pub hback: u32,
        pub vactive: u32,
        pub vfront: u32,
        pub vsync: u32,
        pub vback: u32,
        /// Bit 0 hsync high, 1 vsync high, 2 DE high.
        pub flags: u32,
        pub lanes: u32,
        pub lane_rate_hz: u32,
        /// 1 from the EDID, 0 the fallback.
        pub from_edid: u32,
        /// The failed stage ([`stage`]), 0 on success.
        pub stage: u32,
    }

    const _: () = assert!(core::mem::size_of::<YdImx8mnMode>() == 56);
    const _: () = assert!(core::mem::size_of::<Bases>() == 56);

    pub fn to_c(c: &Choice) -> YdImx8mnMode {
        let m = &c.mode;
        YdImx8mnMode {
            pixel_clock_hz: m.pixel_clock_hz,
            hactive: m.hactive,
            hfront: m.hfront,
            hsync: m.hsync,
            hback: m.hback,
            vactive: m.vactive,
            vfront: m.vfront,
            vsync: m.vsync,
            vback: m.vback,
            flags: u32::from(m.hsync_high) | u32::from(m.vsync_high) << 1 | u32::from(m.de_high) << 2,
            lanes: c.lanes,
            lane_rate_hz: c.fit.lane_rate_hz,
            from_edid: u32::from(c.source == Source::Edid),
            stage: 0,
        }
    }

    /// Back from C: the mode is checked again by `mode_fit` at the lanes
    /// given, so a changed struct cannot program an unchecked link.
    pub fn from_c(c: &YdImx8mnMode) -> Result<Choice, i32> {
        let mode = VideoMode {
            pixel_clock_hz: c.pixel_clock_hz,
            hactive: c.hactive,
            hfront: c.hfront,
            hsync: c.hsync,
            hback: c.hback,
            vactive: c.vactive,
            vfront: c.vfront,
            vsync: c.vsync,
            vback: c.vback,
            hsync_high: c.flags & 1 != 0,
            vsync_high: c.flags & 2 != 0,
            de_high: c.flags & 4 != 0,
        };
        let fit = mode_fit::fit(&mode, c.lanes, IMX8MN_DSIM_REF_HZ).map_err(|_| -EINVAL)?;
        if fit.lane_rate_hz != c.lane_rate_hz {
            return Err(-EINVAL);
        }
        let source = if c.from_edid != 0 { Source::Edid } else { Source::Fallback };
        Ok(Choice { mode, source, verdict: Verdict::Ok, lanes: c.lanes, fit })
    }

    #[cfg(feature = "imx8mn")]
    mod entry {
        use super::*;
        use crate::env::YdEnv;
        use crate::ip::imx_i2c::{Adv7535Bus, ImxI2c};
        use crate::mmio::Hw;

        /// Steps 1-4 on the hardware at `bases` (mapped by the caller).
        /// Fills `out` (its `stage` names a failure); 0 or a negative errno.
        ///
        /// # Safety
        /// `env`, `bases` and `out` are valid; every base is a mapped
        /// register range of its block; the caller serialises the calls.
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_prepare(
            env: *const YdEnv,
            bases: *const Bases,
            fb_bytes: usize,
            out: *mut YdImx8mnMode,
        ) -> i32 {
            if env.is_null() || bases.is_null() || out.is_null() {
                return -EINVAL;
            }
            // SAFETY: the caller's contract.
            let (env, b, out) = unsafe { (&*env, &*bases, &mut *out) };
            // SAFETY: every address used is one of `b`'s mapped ranges.
            let hw = unsafe { Hw::new() };
            let bus = Adv7535Bus { i2c: ImxI2c::new(&hw, b.i2c2), os: env };
            match prepare(&hw, env, &bus, b, |rate| bus.i2c.init(rate, I2C_HZ).map(|_| ()), fb_bytes) {
                Ok(c) => {
                    *out = to_c(&c);
                    0
                }
                Err(f) => {
                    *out = YdImx8mnMode { stage: f.stage, ..Default::default() };
                    f.errno
                }
            }
        }

        /// Steps 5-9 for `mode` (from [`yd_imx8mn_display_prepare`]),
        /// scanning out `fb_phys`. 0 or a negative errno; `mode.stage` names
        /// a failure.
        ///
        /// # Safety
        /// As [`yd_imx8mn_display_prepare`]; `fb_phys` is the physical
        /// address of a buffer of the mode's size, cleaned from the caches.
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_start(
            env: *const YdEnv,
            bases: *const Bases,
            mode: *mut YdImx8mnMode,
            fb_phys: u64,
        ) -> i32 {
            if env.is_null() || bases.is_null() || mode.is_null() {
                return -EINVAL;
            }
            // SAFETY: the caller's contract.
            let (env, b, mode) = unsafe { (&*env, &*bases, &mut *mode) };
            let c = match from_c(mode) {
                Ok(c) => c,
                Err(e) => {
                    mode.stage = stage::MODE;
                    return e;
                }
            };
            // SAFETY: as above.
            let hw = unsafe { Hw::new() };
            let bus = Adv7535Bus { i2c: ImxI2c::new(&hw, b.i2c2), os: env };
            match start(&hw, env, &bus, b, &c, fb_phys) {
                Ok(()) => {
                    mode.stage = 0;
                    0
                }
                Err(f) => {
                    mode.stage = f.stage;
                    f.errno
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The chain against one fake register file (the PLL locks, the GPC's
    //! requests self-clear and its handshake follows the request, the
    //! eLCDIF has its `_SET`/`_CLR` aliases and a reset `CTRL` of
    //! 0xC000_0000, the DSIM is always ready) and a fake ADV7535 on its four
    //! I2C maps (HPD high, an EDID that is ready once its segment is
    //! written). Both log into one event list, so the order across MMIO and
    //! I2C is checked.
    use super::*;
    use crate::env::Level;
    use crate::errno::ENODEV;
    use crate::ip::adv7535::{reg, BUS_DSI_CEC, BUS_EDID, BUS_MAIN};
    use crate::ip::elcdif::r as lr;
    use crate::model::TestEnv;
    use crate::soc::imx8mp::regs::mipi_dsi as dr;
    use crate::video::WUXGA_60_RB;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;
    use std::rc::Rc;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Ev {
        W(usize, u32),
        I2c(u32, u8, u8),
        I2cInit(u32),
    }
    type Log = Rc<RefCell<Vec<Ev>>>;

    const B: Bases = PHYS;
    const GEN: usize = PHYS.anatop + video_pll::GEN_CTRL;

    struct Hw {
        regs: RefCell<BTreeMap<usize, u32>>,
        log: Log,
        no_ack: bool,
    }

    impl Hw {
        fn new(log: &Log) -> Hw {
            let h = Hw { regs: RefCell::new(BTreeMap::new()), log: log.clone(), no_ack: false };
            h.poke(GEN, 0x2010);
            h.poke(B.lcdif + lr::CTRL, 0xc000_0000);
            h
        }
        fn poke(&self, a: usize, v: u32) {
            self.regs.borrow_mut().insert(a, v);
        }
        fn peek(&self, a: usize) -> u32 {
            self.regs.borrow().get(&a).copied().unwrap_or(0)
        }
    }

    fn lcdif_aliased(a: usize) -> Option<(usize, usize)> {
        let off = a.checked_sub(B.lcdif)?;
        let (reg, alias) = (off & !0xf, off & 0xf);
        let aliased = [lr::CTRL, lr::CTRL1, lr::CTRL2, lr::VDCTRL0].contains(&reg);
        (aliased && (alias == lr::SET || alias == lr::CLR)).then_some((B.lcdif + reg, alias))
    }

    impl Mmio for Hw {
        fn read32(&self, a: usize) -> u32 {
            if a == B.dsim + dr::DSI_STATUS as usize {
                return dr::dsi_status::PLLSTABLE_MASK
                    | dr::dsi_status::SWRSTRLS_MASK
                    | dr::dsi_status::STOPSTATECLK_MASK
                    | crate::mmio::field(dr::dsi_status::STOPSTATEDAT_MASK, 0xf);
            }
            if a == B.dsim + dr::DSI_SWRST as usize {
                return 0;
            }
            self.peek(a)
        }
        fn write32(&self, a: usize, v: u32) {
            self.log.borrow_mut().push(Ev::W(a, v));
            if let Some((reg, alias)) = lcdif_aliased(a) {
                let old = self.peek(reg);
                let mut new = if alias == lr::SET { old | v } else { old & !v };
                if reg == B.lcdif + lr::CTRL && new & lr::ctrl::DOTCLK_MODE == 0 {
                    new &= !lr::ctrl::RUN;
                }
                self.poke(reg, new);
            } else if a == GEN {
                let mut v = v & !video_pll::PLL_LOCK;
                if v & video_pll::PLL_RST != 0 {
                    v |= video_pll::PLL_LOCK;
                }
                self.poke(a, v);
            } else if a == B.gpc + gpc::PUP_REQ {
                self.poke(a, 0); // the request self-clears
            } else if a == B.gpc + gpc::PU_PWRHSK {
                let ack = if v & (1 << 7) != 0 && !self.no_ack { 1 << 25 } else { 0 };
                self.poke(a, (v & !(1 << 25)) | ack);
            } else {
                self.poke(a, v);
            }
        }
        fn read8(&self, a: usize) -> u8 {
            panic!("8-bit read at {a:#x}")
        }
        fn write8(&self, a: usize, _: u8) {
            panic!("8-bit write at {a:#x}")
        }
    }

    /// The ADV7535's four maps.
    struct Adv {
        maps: RefCell<[[u8; 256]; 4]>,
        edid: Vec<u8>,
        hpd: Cell<bool>,
        log: Log,
    }

    impl Adv {
        fn new(log: &Log, edid: &[u8]) -> Adv {
            let mut maps = [[0u8; 256]; 4];
            maps[0][0] = 0x14;
            maps[0][usize::from(reg::POWER)] = 0x50;
            let mut e = edid.to_vec();
            e.resize(512, 0);
            Adv { maps: RefCell::new(maps), edid: e, hpd: Cell::new(true), log: log.clone() }
        }
        fn get(&self, bus: u32, r: u8) -> u8 {
            self.maps.borrow()[bus as usize][usize::from(r)]
        }
    }

    impl Env for Adv {
        fn busy_wait_us(&self, _: u32) {}
        fn sleep_ms(&self, _: u32) {}
        fn log_str(&self, _: Level, _: &str) {}
        fn i2c_write(&self, bus: u32, buf: &[u8]) -> Result<(), i32> {
            let (r, v) = (buf[0], buf[1]);
            self.log.borrow_mut().push(Ev::I2c(bus, r, v));
            let mut maps = self.maps.borrow_mut();
            let map = &mut maps[bus as usize];
            match (bus, r) {
                (BUS_MAIN, reg::INT0) | (BUS_MAIN, reg::INT1) => map[usize::from(r)] &= !v,
                (BUS_MAIN, reg::EDID_SEGMENT) => {
                    map[usize::from(r)] = v;
                    map[usize::from(reg::INT0)] |= reg::INT0_EDID_READY;
                }
                _ => map[usize::from(r)] = v,
            }
            Ok(())
        }
        fn i2c_write_read(&self, bus: u32, w: &[u8], rd: &mut [u8]) -> Result<(), i32> {
            let at = usize::from(w[0]);
            if bus == BUS_EDID {
                let seg = usize::from(self.get(BUS_MAIN, reg::EDID_SEGMENT));
                rd.copy_from_slice(&self.edid[seg * 256 + at..seg * 256 + at + rd.len()]);
                return Ok(());
            }
            let maps = self.maps.borrow();
            for (i, b) in rd.iter_mut().enumerate() {
                *b = maps[bus as usize][at + i];
            }
            if bus == BUS_MAIN && at == usize::from(reg::STATUS) && self.hpd.get() {
                rd[0] |= reg::STATUS_HPD;
            }
            Ok(())
        }
        fn gpio_set(&self, _: u32, _: bool) -> Result<(), i32> {
            Ok(())
        }
    }

    /// The published Waveshare 3.4" timing as an EDID holds it: the
    /// vertical front porch 68 is over a detailed timing's 6 bits, so 5
    /// lines move to the back porch (as `ip::edid`'s test does).
    const WAVESHARE_ENC: VideoMode = VideoMode {
        pixel_clock_hz: 59_400_000,
        hactive: 800,
        hfront: 68,
        hsync: 32,
        hback: 200,
        vactive: 800,
        vfront: 63,
        vsync: 32,
        vback: 205,
        hsync_high: false,
        vsync_high: false,
        de_high: true,
    };
    const FB_1080: usize = 1920 * 1080 * 4;

    fn dtd(m: &VideoMode) -> [u8; 18] {
        let (hb, vb) = (m.hblank(), m.vblank());
        let clk = m.pixel_clock_hz / 10_000;
        let mut d = [0u8; 18];
        d[0] = clk as u8;
        d[1] = (clk >> 8) as u8;
        d[2] = m.hactive as u8;
        d[3] = hb as u8;
        d[4] = ((m.hactive >> 8) << 4 | hb >> 8) as u8;
        d[5] = m.vactive as u8;
        d[6] = vb as u8;
        d[7] = ((m.vactive >> 8) << 4 | vb >> 8) as u8;
        d[8] = m.hfront as u8;
        d[9] = m.hsync as u8;
        d[10] = ((m.vfront & 0xf) << 4 | m.vsync & 0xf) as u8;
        d[11] = ((m.hfront >> 8) << 6 | (m.hsync >> 8) << 4 | (m.vfront >> 4) << 2 | m.vsync >> 4) as u8;
        d[17] = 0x18 | u8::from(m.hsync_high) << 1 | u8::from(m.vsync_high) << 2;
        d
    }

    /// A base block with `m` as its preferred (first) detailed timing.
    fn edid_with(m: &VideoMode) -> [u8; 128] {
        let mut b = [0u8; 128];
        b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        b[54..72].copy_from_slice(&dtd(m));
        let sum = b.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        b[127] = sum.wrapping_neg();
        b
    }

    fn line(c: &Choice) -> String {
        let e = TestEnv::default();
        log_line(&e, c);
        let l = e.lines.borrow();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].0, Level::Inf);
        l[0].1.clone()
    }

    #[test]
    fn a_1080p_edid_gives_its_mode_on_four_lanes() {
        let e = edid_with(&FHD1080_60);
        let c = choose(Ok(&e), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.verdict, c.lanes), (FHD1080_60, Source::Edid, Verdict::Ok, 4));
        assert_eq!(c.fit.lane_rate_hz, 891_000_000);
        assert_eq!(line(&c), "display: mode 1920x1080@148500000 from edid, fit ok");
    }

    #[test]
    fn the_waveshare_timing_edid_gives_800x800_on_the_bridges_three_lanes() {
        let e = edid_with(&WAVESHARE_ENC);
        let c = choose(Ok(&e), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.verdict), (WAVESHARE_ENC, Source::Edid, Verdict::Ok));
        // 59.4 MHz <= 80 MHz: the tree's ADV7535 runs 3 lanes, so does the DSIM
        assert_eq!(c.lanes, 3);
        assert_eq!(u32::from(adv7535::dsi_lanes(&c.mode)), c.lanes);
        assert_eq!(c.fit, mode_fit::fit(&WAVESHARE_ENC, 3, IMX8MN_DSIM_REF_HZ).unwrap());
        assert_eq!(c.fit.lane_rate_hz, 475_200_000);
        assert!(mode_fit::fit(&WAVESHARE_ENC, 4, IMX8MN_DSIM_REF_HZ).is_ok(), "the DT's 4 lanes accept it too");
        assert_eq!(line(&c), "display: mode 800x800@59400000 from edid, fit ok");
        // the 800x800 buffer is enough for it
        assert_eq!(choose(Ok(&e), 800 * 800 * 4).unwrap().mode, WAVESHARE_ENC);
    }

    #[test]
    fn a_mode_mode_fit_refuses_falls_back_to_1080p() {
        // 1920x1200 reduced blanking, 154 MHz: over the ADV7535's 148.5 MHz
        let e = edid_with(&WUXGA_60_RB);
        assert_eq!(mode_fit::fit(&WUXGA_60_RB, 4, IMX8MN_DSIM_REF_HZ), Err(Rule::BridgeClock));
        let c = choose(Ok(&e), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.lanes), (FHD1080_60, Source::Fallback, 4));
        assert_eq!(c.verdict, Verdict::Refused { lanes: 4, rule: Rule::BridgeClock });
        assert_eq!(line(&c), "display: mode 1920x1080@148500000 from fallback, fit refused BridgeClock at 4 lanes");
        // an EDID clock (10 kHz steps) that some rule after the bridge's
        // refuses (the PLLs cannot make it exactly), the first above 60 MHz
        let odd = (6001..7000u32)
            .map(|c| VideoMode { pixel_clock_hz: c * 10_000, ..WAVESHARE_ENC })
            .find(|m| fit_both(m).is_err())
            .expect("a refused clock");
        let c = choose(Ok(&edid_with(&odd)), FB_1080).unwrap();
        assert_eq!(c.source, Source::Fallback);
        assert!(matches!(c.verdict, Verdict::Refused { .. }), "{:?}", c.verdict);
    }

    #[test]
    fn no_edid_a_bad_edid_and_a_too_big_mode_fall_back() {
        let c = choose(Err(-ENODEV), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.verdict), (FHD1080_60, Source::Fallback, Verdict::NoEdid(-ENODEV)));
        assert_eq!(line(&c), format!("display: mode 1920x1080@148500000 from fallback, fit no-edid {}", -ENODEV));
        let mut bad = edid_with(&FHD1080_60);
        bad[127] ^= 1;
        assert_eq!(choose(Ok(&bad), FB_1080).unwrap().verdict, Verdict::NoEdid(-EINVAL));
        // 2040x1040 at 148.5 MHz fits the chain but not a 1080p buffer
        let big = VideoMode { hactive: 2040, vactive: 1040, hfront: 40, hsync: 40, hback: 80, ..FHD1080_60 };
        assert!(fit_both(&big).is_ok());
        let c = choose(Ok(&edid_with(&big)), FB_1080).unwrap();
        assert_eq!((c.mode, c.verdict), (FHD1080_60, Verdict::TooBig { width: 2040, height: 1040 }));
        // a buffer too small for the fallback is an error
        assert_eq!(choose(Err(-ENODEV), 800 * 800 * 4), Err(-EINVAL));
    }

    fn pos(log: &[Ev], f: impl Fn(&Ev) -> bool) -> usize {
        log.iter().position(f).expect("event not seen")
    }
    fn rpos(log: &[Ev], f: impl Fn(&Ev) -> bool) -> usize {
        log.iter().rposition(f).expect("event not seen")
    }
    fn w(a: usize) -> impl Fn(&Ev) -> bool {
        move |e| matches!(e, Ev::W(x, _) if *x == a)
    }

    #[test]
    fn prepare_runs_clocks_power_block_control_then_the_edid() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, &edid_with(&FHD1080_60));
        let os = TestEnv::default();
        let c = prepare(
            &hw,
            &os,
            &adv,
            &B,
            |r| {
                log.borrow_mut().push(Ev::I2cInit(r));
                Ok(())
            },
            FB_1080,
        )
        .unwrap();
        assert_eq!((c.mode, c.source), (FHD1080_60, Source::Edid));
        let l = log.borrow();
        let (ccm, blk, g) = (B.ccm, B.blk, B.gpc);
        let pll = rpos(&l, w(GEN));
        let axi = pos(&l, w(ccm + 0x8a00));
        let pixel = pos(&l, w(ccm + 0xa500));
        let gate = pos(&l, w(ccm + 0x45d4));
        let dispmix = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == g + gpc::PUP_REQ && v & (1 << 10) != 0));
        let hsk = pos(&l, w(g + gpc::PU_PWRHSK));
        let bus = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + CLK_EN_CSR && v & disp_clk::BUS_BIT != 0));
        let lcdif_out = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + SFT_RSTN_CSR && v & 0x30 == 0x30));
        let dsim_clk = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + CLK_EN_CSR && v & DSIM_BITS == DSIM_BITS));
        let mipi = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == g + gpc::PUP_REQ && v & 1 != 0));
        let dsim_out = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + SFT_RSTN_CSR && v & DSIM_BITS == DSIM_BITS));
        let phy_out = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + GPR_MIPI_RESET_DIV && v & MIPI_M_RESETN != 0));
        let i2c_root = pos(&l, w(ccm + 0xad80));
        let i2c_gate = pos(&l, w(ccm + 0x4184));
        let init = pos(&l, |e| *e == Ev::I2cInit(24_000_000));
        let first_i2c = pos(&l, |e| matches!(e, Ev::I2c(..)));
        let segment = pos(&l, |e| matches!(e, Ev::I2c(BUS_MAIN, r, _) if *r == reg::EDID_SEGMENT));
        let order = [
            pll, axi, pixel, gate, dispmix, hsk, bus, lcdif_out, dsim_clk, mipi, dsim_out, phy_out, i2c_root, i2c_gate,
            init, first_i2c, segment,
        ];
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        // the block control's end state: bus, eLCDIF and DSIM out of reset, clocks on
        assert_eq!(hw.peek(blk + SFT_RSTN_CSR) & 0x133, 0x133);
        assert_eq!(hw.peek(blk + CLK_EN_CSR) & 0x133, 0x133);
        assert_eq!(hw.peek(blk + GPR_MIPI_RESET_DIV), MIPI_M_RESETN);
        assert_eq!(hw.peek(g + gpc::A53_MAPPING), (1 << 12) | (1 << 2));
        assert_eq!(hw.peek(g + gpc::pgc_ctrl(26)) & gpc::PGC_PCR, 0);
        // the fallback's 148.5 MHz: 594 MHz / 4
        assert_eq!(hw.peek(ccm + 0xa500), 0x1100_0003);
        // nothing of the eLCDIF or the DSIM is written before the mode is known
        assert!(!l.iter().any(|e| matches!(e, Ev::W(a, _) if (B.lcdif..B.lcdif + 0x1000).contains(a))));
        assert!(!l.iter().any(|e| matches!(e, Ev::W(a, _) if (B.dsim..B.dsim + 0x1000).contains(a))));
        let lines = os.lines.borrow();
        assert_eq!(lines.last().unwrap().1, "display: mode 1920x1080@148500000 from edid, fit ok");
    }

    #[test]
    fn prepare_without_a_sink_falls_back_and_says_so() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, &edid_with(&WAVESHARE_ENC));
        adv.hpd.set(false);
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!((c.source, c.verdict), (Source::Fallback, Verdict::NoEdid(-ENODEV)));
        let want = format!("display: mode 1920x1080@148500000 from fallback, fit no-edid {}", -ENODEV);
        assert_eq!(os.lines.borrow().last().unwrap().1, want);
    }

    #[test]
    fn a_dispmix_without_handshake_stops_before_the_block_control() {
        let log: Log = Rc::default();
        let mut hw = Hw::new(&log);
        hw.no_ack = true;
        let adv = Adv::new(&log, &[]);
        let os = TestEnv::default();
        let r = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080);
        assert_eq!(r, Err(Failed { stage: stage::DISPMIX, errno: -ETIMEDOUT }));
        assert!(!log.borrow().iter().any(|e| matches!(e, Ev::W(a, _) if *a == B.blk + CLK_EN_CSR)));
    }

    #[test]
    fn start_runs_pixel_clock_lcdif_dsim_then_the_bridge() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, &edid_with(&WAVESHARE_ENC));
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!(c.mode, WAVESHARE_ENC);
        log.borrow_mut().clear();
        let fb = 0x6800_0000u64;
        start(&hw, &os, &adv, &B, &c, fb).unwrap();
        let l = log.borrow();
        let pixel = pos(&l, w(B.ccm + 0xa500));
        let lcd_reset = pos(&l, w(B.lcdif + lr::CTRL + lr::CLR));
        let timing = pos(&l, w(B.lcdif + lr::VDCTRL2));
        let cur = pos(&l, w(B.lcdif + lr::CUR_BUF));
        let pll = pos(&l, w(B.dsim + dr::DSI_PLLCTRL as usize));
        let standby = rpos(&l, w(B.dsim + dr::DSI_MDRESOL as usize));
        let run = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == B.lcdif + lr::CTRL + lr::SET && *v == lr::ctrl::RUN));
        let video = rpos(&l, w(B.dsim + dr::DSI_ESCMODE as usize));
        let lanes = pos(&l, |e| matches!(e, Ev::I2c(BUS_DSI_CEC, 0x1c, _)));
        let order = [pixel, lcd_reset, timing, cur, pll, standby, run, video, lanes];
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        // 59.4 MHz from 594 MHz / 10; the framebuffer and its 800-pixel line
        assert_eq!(hw.peek(B.ccm + 0xa500), 0x1100_0009);
        assert_eq!(hw.peek(B.lcdif + lr::CUR_BUF), fb as u32);
        assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (800 << 16) | 800);
        assert_eq!(hw.peek(B.lcdif + lr::VDCTRL2) & 0x3_ffff, 1100);
        // the DSIM and the ADV7535 agree on 3 lanes
        let cfg = hw.peek(B.dsim + dr::DSI_CONFIG as usize);
        assert_eq!(crate::mmio::get(dr::dsi_config::NUMOFDATLANE_MASK, cfg), 2);
        assert_eq!(adv.get(BUS_DSI_CEC, 0x1c), 3 << 4);
        let pms = samsung_dsim::programmed_pms(&hw, B.dsim, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(pms.fout_hz, 475_200_000);
        assert!(!samsung_dsim::is_held(&hw, B.dsim));
        assert!(lcdif_status(&hw, &os, &B).running);
    }

    #[test]
    fn start_of_the_1080p_fallback_runs_four_lanes_at_891_mbits() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, &edid_with(&WUXGA_60_RB));
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!(c.source, Source::Fallback);
        start(&hw, &os, &adv, &B, &c, 0x6000_0000).unwrap();
        assert_eq!(adv.get(BUS_DSI_CEC, 0x1c), 4 << 4);
        let pms = samsung_dsim::programmed_pms(&hw, B.dsim, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(pms.fout_hz, 891_000_000);
        assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (1080 << 16) | 1920);
        // VIC 16 in the AVI infoframe's PB4 (0x52 + 3 + 4)
        assert_eq!(sink_for(&c.mode).vic, 16);
    }

    #[test]
    fn the_c_struct_round_trips_and_a_changed_one_is_refused() {
        let c = choose(Ok(&edid_with(&WAVESHARE_ENC)), FB_1080).unwrap();
        let s = ffi::to_c(&c);
        assert_eq!((s.hactive, s.vactive, s.lanes, s.from_edid, s.flags), (800, 800, 3, 1, 4));
        let back = ffi::from_c(&s).unwrap();
        assert_eq!((back.mode, back.lanes, back.fit, back.source), (c.mode, c.lanes, c.fit, c.source));
        assert_eq!(ffi::from_c(&ffi::YdImx8mnMode { lane_rate_hz: 1, ..s }), Err(-EINVAL));
        assert_eq!(ffi::from_c(&ffi::YdImx8mnMode { pixel_clock_hz: 200_000_000, ..s }), Err(-EINVAL));
    }

    #[test]
    fn the_lcdif_timing_carries_the_mode() {
        let t = lcdif_timing(&FHD1080_60);
        assert_eq!((t.h_total(), t.v_total(), t.pixel_clock_hz), (2200, 1125, 148_500_000));
        assert_eq!(t.pol, Polarity { hsync_low: false, vsync_low: false, de_low: false, pxck_falling: false });
        let t = lcdif_timing(&WAVESHARE_ENC);
        assert_eq!((t.pol.hsync_low, t.pol.vsync_low), (true, true));
    }

    /// The CVT-RB EDID of 2026-12-24's KVM test as the note's section 4.4
    /// rebuilt it: 800x800, 47.25 MHz, h 48/32/80, v 3/10/10, +h -v. The
    /// bytes are made by `edid_with` (a base block whose first detailed
    /// timing is this mode), the way `tools/cts/edid-make.py` lays one.
    const CVT_RB_800: VideoMode = VideoMode {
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

    /// The two EDIDs, the DSIM PLL and the LCDIF the board ran (note 4.4):
    /// (mode, p, m, s, h_total, v_total, hsync_low, vsync_low).
    #[allow(clippy::type_complexity)]
    fn board_cases() -> [(VideoMode, u32, u32, u32, u32, u32, bool, bool); 2] {
        [(WAVESHARE_ENC, 5, 594, 2, 1100, 1100, true, true), (CVT_RB_800, 2, 189, 2, 960, 823, false, true)]
    }

    #[test]
    fn both_800x800_edids_give_the_clock_and_dsim_pll_the_board_ran() {
        for (m, p, mm, s, ..) in board_cases() {
            let e = edid_with(&m);
            assert_eq!(edid::preferred(&e).unwrap(), m);
            let c = choose(Ok(&e), FB_1080).unwrap();
            assert_eq!((c.source, c.verdict), (Source::Edid, Verdict::Ok));
            assert_eq!((c.mode.hactive, c.mode.vactive), (800, 800));
            assert_eq!(c.mode, m);
            assert_eq!(c.mode.pixel_clock_hz, m.pixel_clock_hz);
            // NXP's Linux ran the DT's 4 lanes: mode_fit at 4 lanes gives its PLL
            let f4 = mode_fit::fit(&m, DT_LANES, IMX8MN_DSIM_REF_HZ).unwrap();
            assert_eq!((f4.pms.p, f4.pms.m, f4.pms.s), (p, mm, s), "{:?}", m);
            // this code runs the ADV7535's 3 lanes (<= 80 MHz): the same
            // lane rate times 4/3 (the same ratio of M to P, as 126/1 for
            // the CVT-RB mode's 189/2 * 4/3); reported, not a defect
            assert_eq!(c.lanes, 3);
            assert_eq!(c.fit.pms.fout_hz * 3, f4.pms.fout_hz * 4, "{:?}", m);
            assert_eq!(c.fit.pms.s, s);
            let hw = Hw::new(&Log::default());
            let adv = Adv::new(&Log::default(), &e);
            let os = TestEnv::default();
            let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
            start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap();
            let pms = samsung_dsim::programmed_pms(&hw, B.dsim, IMX8MN_DSIM_REF_HZ).unwrap();
            assert_eq!((pms.p, pms.m, pms.s), (c.fit.pms.p, c.fit.pms.m, c.fit.pms.s), "{:?}", m);
        }
    }

    #[test]
    fn the_lcdif_timing_is_the_raster_the_board_ran() {
        for (m, _, _, _, ht, vt, hl, vl) in board_cases() {
            let t = lcdif_timing(&m);
            assert_eq!((t.h_active, t.v_active), (800, 800));
            assert_eq!((t.h_total(), t.v_total(), t.pixel_clock_hz), (ht, vt, m.pixel_clock_hz));
            assert_eq!((t.pol.hsync_low, t.pol.vsync_low), (hl, vl));
        }
        // "800 868 900 1100 / 800 863 895 1100" and "800 848 880 960 / 800 803 813 823"
        let t = lcdif_timing(&WAVESHARE_ENC);
        assert_eq!((800 + t.h_front, 800 + t.h_front + t.h_sync), (868, 900));
        assert_eq!((800 + t.v_front, 800 + t.v_front + t.v_sync), (863, 895));
        let t = lcdif_timing(&CVT_RB_800);
        assert_eq!((800 + t.h_front, 800 + t.h_front + t.h_sync), (848, 880));
        assert_eq!((800 + t.v_front, 800 + t.v_front + t.v_sync), (803, 813));
    }

    #[test]
    fn the_lcdif_stride_is_the_active_width_never_a_larger_one() {
        // NXP's Linux ran TRANSFER_COUNT H 1920 (the fbdev stride) in an
        // 1100-pixel line (note 4.6); here the line is the 800 active pixels
        for (m, ..) in board_cases() {
            let log: Log = Rc::default();
            let hw = Hw::new(&log);
            let adv = Adv::new(&log, &edid_with(&m));
            let os = TestEnv::default();
            let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
            start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap();
            assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (800 << 16) | 800);
            // and the block refuses a stride of any other width
            let hw = Hw::new(&Log::default());
            let mut lcd = Elcdif::new(&hw, &os, B.lcdif, Convention::Nxp);
            lcd.reset().unwrap();
            lcd.configure(&lcdif_timing(&c.mode), Format::Xrgb8888).unwrap();
            assert_eq!(lcd.set_framebuffer(0x6800_0000, 1920 * 4, Format::Xrgb8888), Err(-EINVAL));
            assert_eq!(lcd.set_framebuffer(0x6800_0000, 800 * FB_BPP, Format::Xrgb8888), Ok(()));
            assert_eq!(lcd.transfer_count(), (800, 800));
        }
    }

    #[test]
    fn a_1080p_sized_edid_still_gives_the_1080p_path_with_its_own_stride() {
        let e = edid_with(&FHD1080_60);
        let c = choose(Ok(&e), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.lanes), (FHD1080_60, Source::Edid, 4));
        let hw = Hw::new(&Log::default());
        let adv = Adv::new(&Log::default(), &e);
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        start(&hw, &os, &adv, &B, &c, 0x6000_0000).unwrap();
        assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (1080 << 16) | 1920);
    }
}
