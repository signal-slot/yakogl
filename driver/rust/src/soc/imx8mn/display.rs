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
//! 2. Block control: the GPC's DISPMIX domain up, with DISPLAY_BLK_CTRL's bus
//!    clock and reset released between the ADB400 handshake's request and the
//!    wait for its acknowledge ([`gpc`], [`disp_clk::bus_release`]); then the
//!    eLCDIF's release ([`disp_clk::lcdif_release`],
//!    whose `power_up` step is DISPMIX again, already up: Linux powers the
//!    `lcdif` blk-ctrl domain's GPC domain `pgc_dispmix` there and only
//!    counts a reference, K:dts/imx8mn.dtsi:1210-1216); then the DSIM's
//!    ([`dsim_release`]) with the GPC's MIPI domain at the same point.
//! 3. I2C2's root and gate ([`disp_clk::enable_i2c2`]), the controller at
//!    400 kHz (the caller's `i2c_init`; `imx8mn-evk.dtsi:273`), the ADV7535's
//!    probe ([`Bridge::init`]) and EDID block 0 ([`read_edid`]: once HPD is
//!    stable, retried), then its first extension block when it has one.
//! 4. The mode ([`choose`]): the EDID's preferred mode if `mode_fit` accepts
//!    it on the board's four lanes and it fits the caller's
//!    buffer; else 1920x1080@60 (CEA VIC 16). One console line:
//!    `display: mode WxH@<pixel clock Hz> from edid|fallback, fit <verdict>`,
//!    and before it, for a fallback, a warning that the sink did not offer
//!    the mode ([`log_line`]).
//!    [`prepare_forced`] reads the EDID the same way and then takes
//!    1920x1080@60 whatever it prefers ([`choose_forced`]); its line says
//!    `forced` for `from edid|fallback`.
//!
//! [`start`]:
//! 5. The eLCDIF's reset, which stops one that already scans out at entry
//!    (`ip::elcdif` rule 1), while its clock is still step 1's. On the EVK
//!    that is most likely the work of NXP's U-Boot: every run that found it
//!    running came after its "Video Link 0 (1920 x 1080)" through
//!    `lcdif@32e00000` (docs/notes/imx8mn-display-800x800.md, 4.9). Then
//!    VIDEO_PLL1 and the pixel root for the chosen pixel clock (again
//!    [`disp_clk::enable_display_roots`], which writes only what changed).
//!    Linux has the same order (v6.12 mxsfb_kms.c `mxsfb_crtc_mode_set_nofb`:
//!    the block's reset, then the clock's rate).
//! 6. The eLCDIF: timing, framebuffer (stride = width x 4). [`start`] takes
//!    XRGB8888 (bytes B, G, R, X); [`start_format`] also XBGR8888 (bytes R, G,
//!    B, X: a GL RGBA8888 window). `ip::elcdif` rule 7 has the byte orders.
//! 7. The DSIM: [`samsung_dsim::attach_for`] with [`IMX8MN`], the lane rate
//!    `mode_fit` found, the 12 MHz reference, the video mode the bridge asks for
//!    ([`adv7535::DSI_MODE_FLAGS`]: sync pulses); data lanes held.
//! 8. The eLCDIF's `enable()`, then [`samsung_dsim::video_start`].
//! 9. The ADV7535 ([`Bridge::start_nxp`]): NXP's enable, register for
//!    register (lanes, timing generator, GC packet, HDMI or DVI, sync
//!    polarity, the timing generator again, infoframes).
//!
//! Then [`flip`] shows another buffer from the next frame on, and
//! [`flip_done`] says whether the controller has taken it (`ip::elcdif`
//! rule 6).
//!
//! The HDMI side is NXP's Linux's, the kernel the board runs (nxp-imx/
//! linux-imx tag lf-6.18.20-2.0.0), not ST's r3.1, which `ip::adv7535` was
//! ported from for the STM32MP257F-DK: on 2026-12-27 the NanoKVM lost its
//! capture on our 800x800 signal and kept Linux's for the same mode
//! (tools/cts/log/2026-12-27-imx8mn-display-9310851d), and each difference
//! between the two is listed with its source in
//! docs/notes/imx8mn-display-800x800.md, section 5. Whether the sink is HDMI
//! (infoframes) or DVI (none) is the EDID's CTA-861 extension's word, as in
//! Linux ([`Choice::caps`]); no EDID is DVI.
//!
//! The lanes. Every mode runs on the four the EVK wires ([`DT_LANES`]), as
//! NXP's kernel and mainline Linux since 2022 do ([`adv7535::LaneRule`]).
//! [`Choice::lanes`] is the one count: `mode_fit` is asked at it, and the DSIM
//! and the ADV7535 are both started with it. The chain first took the 3 lanes
//! ST's Linux gives a mode of 80 MHz or less; the 800x800 panel stayed dark
//! (2026-12-27, issue #33916), and shows its picture on four.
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
//! no handshake. The power-up is `imx_pgc_power_up` (gpcv2.c:350-407):
//! mapping set (done at probe there), request set and polled clear (1 ms),
//! `PCR` cleared, 5 us, then the handshake request set. The acknowledge comes
//! only with DISPLAY_BLK_CTRL's bus clock on (gpcv2.c:384-395, where Linux
//! therefore does not wait for it and leaves the bus bits to the block
//! control's notifier). So the bus bits come next, then 5 us, and only then is
//! the acknowledge polled set (1 ms). NXP's BL31 also sets the bus bits after
//! the request has cleared and before it polls the acknowledge (imx-atf
//! 0779f89a5, plat/imx/imx8m/imx8mn/gpc.c:61-87). The block control is not
//! accessed before the request has cleared: with the domain off, a read of it
//! hung the board.
//!
//! The DSIM's block-control release (`dsim_release`) is the generic
//! power-on of K:drivers/pmdomain/imx/imx8m-blk-ctrl.c:128-186 for the
//! `mipi-dsi` domain (:711-719): reset bits 0 and 1 and the D-PHY master
//! reset `GPR_MIPI_RESET_DIV` bit 17 asserted, clock bits 0 and 1 set, the
//! GPC domain (MIPI) up, 5 us, the reset bits and bit 17 released. The bus
//! bit 8 is on since DISPMIX's power-up.
//!
//! Not here: the I2C2 pads (the caller's pin mux), the framebuffer's memory
//! and cache maintenance, GPU rendering, a second EDID block (the parser
//! reads the base block only), hot-plug. The chain has run on the board after
//! NXP's U-Boot had brought the display up (2026-12-27), and twice from a cold
//! start with the DISPMIX power-up order above (2026-12-29,
//! tools/cts/log/2026-12-29-imx8mn-display-06f8cfba).

use super::disp_clk::{self, CLK_EN_CSR, SFT_RSTN_CSR};
use super::video_pll;
use crate::env::Env;
use crate::errno::{EINVAL, ENODEV, ETIMEDOUT};
use crate::ip::adv7535::{self, Bridge, Config, Sink, SinkCaps, EDID_BLOCK};
use crate::ip::edid;
use crate::ip::elcdif::{self, Elcdif, Format, Polarity, Timing};
use crate::ip::samsung_dsim::mode_fit::{self, Fit, Rule, IMX8MN_DSIM_REF_HZ};
use crate::ip::samsung_dsim::{self, Link, IMX8MN};
use crate::mmio::Mmio;
use crate::video::{edid_block_ok, VideoMode, FHD1080_60};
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
    use crate::ylog;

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

    /// Name the wait that expired, with the GPC's registers. Only the GPC is
    /// read: the domain may be off, and then its own blocks hang the bus.
    fn timed_out(m: &impl Mmio, base: usize, env: &impl Env, d: &Domain, what: &str) -> i32 {
        ylog!(
            env,
            Err,
            "display: {} {} in {} us: MAPPING {:#010x} PUP_REQ {:#010x} PWRHSK {:#010x} PGC_CTRL {:#010x}",
            d.name,
            what,
            POLL_US,
            m.read32(base + A53_MAPPING),
            m.read32(base + PUP_REQ),
            m.read32(base + PU_PWRHSK),
            m.read32(base + pgc_ctrl(d.pgc))
        );
        -ETIMEDOUT
    }

    /// Power `d` up (module text). `bus_on` releases the bus the handshake
    /// needs, inside the domain: it runs after the request has cleared and
    /// before the acknowledge is awaited, and not at all for a domain without
    /// a handshake. `-ETIMEDOUT`, with a line naming the wait, when the
    /// request does not clear or the handshake is not acknowledged.
    pub fn power_up(m: &impl Mmio, base: usize, env: &impl Env, d: &Domain, bus_on: impl FnOnce()) -> Result<(), i32> {
        m.modify32(base + A53_MAPPING, d.map, d.map);
        m.modify32(base + PUP_REQ, d.pup, d.pup);
        if !poll(m, env, base + PUP_REQ, d.pup, 0) {
            return Err(timed_out(m, base, env, d, "power-up request not cleared"));
        }
        m.modify32(base + pgc_ctrl(d.pgc), PGC_PCR, 0);
        env.busy_wait_us(SETTLE_US);
        if let Some((req, ack)) = d.hsk {
            m.modify32(base + PU_PWRHSK, req, req);
            bus_on();
            if !poll(m, env, base + PU_PWRHSK, ack, ack) {
                return Err(timed_out(m, base, env, d, "handshake not acknowledged"));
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
/// bus bit must be up ([`disp_clk::bus_release`]). `power_up`'s error is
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
    /// [`choose_forced`]: 1920x1080@60 whatever the EDID prefers.
    Forced,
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
    /// What the EDID's CTA-861 extension says of the sink
    /// ([`adv7535::sink_caps`]); none without an EDID or an extension, so the
    /// part runs DVI, as NXP's Linux does (module text, "The HDMI side").
    pub caps: SinkCaps,
}

/// [`SinkCaps`] of `edid` (the bytes read): its first extension block, when
/// the base block counts one and it was read with a good checksum.
pub fn caps_of(edid: &[u8]) -> SinkCaps {
    match edid.get(EDID_BLOCK..2 * EDID_BLOCK) {
        Some(ext) if edid[126] >= 1 && ext.iter().fold(0u8, |a, &b| a.wrapping_add(b)) == 0 => adv7535::sink_caps(ext),
        _ => SinkCaps::default(),
    }
}

/// The mode for `edid` (the bytes read, or the read's errno) and a
/// framebuffer of `fb_bytes`.
pub fn choose(edid: Result<&[u8], i32>, fb_bytes: usize) -> Result<Choice, i32> {
    let caps = match edid {
        Ok(e) if edid::preferred(e).is_ok() => caps_of(e),
        _ => SinkCaps::default(),
    };
    let verdict = match edid.and_then(edid::preferred) {
        Err(e) => Verdict::NoEdid(e),
        Ok(m) => match mode_fit::fit(&m, DT_LANES, IMX8MN_DSIM_REF_HZ) {
            Err(rule) => Verdict::Refused { lanes: DT_LANES, rule },
            Ok(_) if m.hactive as usize * m.vactive as usize * FB_BPP as usize > fb_bytes => {
                Verdict::TooBig { width: m.hactive, height: m.vactive }
            }
            Ok(fit) => {
                return Ok(Choice { mode: m, source: Source::Edid, verdict: Verdict::Ok, lanes: DT_LANES, fit, caps });
            }
        },
    };
    let fit = fallback_fit(fb_bytes)?;
    Ok(Choice { mode: FALLBACK, source: Source::Fallback, verdict, lanes: DT_LANES, fit, caps })
}

/// [`FALLBACK`] carried: `-EINVAL` when it does not fit `fb_bytes`.
fn fallback_fit(fb_bytes: usize) -> Result<Fit, i32> {
    let m = FALLBACK;
    if m.hactive as usize * m.vactive as usize * FB_BPP as usize > fb_bytes {
        return Err(-EINVAL);
    }
    mode_fit::fit(&m, DT_LANES, IMX8MN_DSIM_REF_HZ).map_err(|_| -EINVAL)
}

/// [`FALLBACK`] (1920x1080@60) whatever `edid` prefers. The verdict and the
/// sink's caps (HDMI or DVI) are still what [`choose`] reads from `edid`.
pub fn choose_forced(edid: Result<&[u8], i32>, fb_bytes: usize) -> Result<Choice, i32> {
    let c = choose(edid, fb_bytes)?;
    let fit = fallback_fit(fb_bytes)?;
    Ok(Choice { mode: FALLBACK, source: Source::Forced, fit, ..c })
}

/// The console line of [`prepare`].
pub fn log_line(env: &impl Env, c: &Choice) {
    if c.source == Source::Fallback {
        ylog!(
            env,
            Wrn,
            "display: no usable mode from the sink's EDID, using the fixed fallback; a panel that shows only its own mode stays dark"
        );
    }
    let from = match c.source {
        Source::Edid => "from edid",
        Source::Fallback => "from fallback",
        Source::Forced => "forced",
    };
    ylog!(
        env,
        Inf,
        "display: mode {}x{}@{} {}, fit {}",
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

/// HPD must have been high this long before the EDID is read. A read 100 ms
/// after the rising edge worked with the 800x800 panel (issue #33916).
pub const HPD_STABLE_MS: u32 = 100;
/// How long one try waits for that: the panel drops HPD for about 0.5 s every
/// 20 s for as long as it gets no picture it accepts, so a drop that
/// has just begun and the stable time fit.
pub const HPD_TIMEOUT_MS: u32 = 1000;
/// Reads of the EDID before the fallback.
pub const EDID_TRIES: u32 = 3;

/// EDID block 0 into `edid[..128]`, read with HPD stable and with a good
/// header and checksum; [`EDID_TRIES`] tries. A sink whose HPD does not become
/// stable is `-ENODEV` at once: nothing is connected. Then its first
/// extension into `edid[128..]` when the base block counts one (the same
/// segment, from the bridge's cache); the length of what was read. An
/// extension that cannot be read, or has a bad checksum, is left out, as
/// Linux drops an invalid block (the sink is then not HDMI, [`caps_of`]).
fn read_edid<E: Env, B: Env>(os: &E, bridge: &Bridge<B>, edid: &mut [u8; 2 * EDID_BLOCK]) -> Result<usize, i32> {
    let (base, ext) = edid.split_at_mut(EDID_BLOCK);
    let (base, ext): (&mut [u8; EDID_BLOCK], &mut [u8; EDID_BLOCK]) =
        (base.try_into().map_err(|_| -EINVAL)?, ext.try_into().map_err(|_| -EINVAL)?);
    read_base(os, bridge, base)?;
    if base[126] == 0 {
        return Ok(EDID_BLOCK);
    }
    match bridge.read_edid_block(1, ext) {
        Ok(()) if ext.iter().fold(0u8, |a, &b| a.wrapping_add(b)) == 0 => Ok(2 * EDID_BLOCK),
        r => {
            ylog!(os, Wrn, "display: EDID extension not read ({:?}), the sink is taken for DVI", r.err());
            Ok(EDID_BLOCK)
        }
    }
}

fn read_base<E: Env, B: Env>(os: &E, bridge: &Bridge<B>, block: &mut [u8; EDID_BLOCK]) -> Result<(), i32> {
    let mut last = -ENODEV;
    for n in 1..=EDID_TRIES {
        let read = match bridge.wait_hpd(HPD_STABLE_MS, HPD_TIMEOUT_MS) {
            Ok(true) => bridge.read_edid_block(0, block),
            Ok(false) => {
                ylog!(os, Wrn, "display: no sink, HPD not stable in {} ms", HPD_TIMEOUT_MS);
                return Err(-ENODEV);
            }
            Err(e) => Err(e),
        };
        match read {
            Ok(()) if edid_block_ok(block) => return Ok(()),
            Ok(()) => last = -EINVAL,
            Err(e) => last = e,
        }
        ylog!(os, Wrn, "display: EDID read {} of {} failed ({})", n, EDID_TRIES, last);
    }
    Err(last)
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
    prepare_with(m, os, bus, b, i2c_init, fb_bytes, choose)
}

/// [`prepare`] with [`choose_forced`] for the mode: 1920x1080@60.
pub fn prepare_forced<M: Mmio, E: Env, B: Env>(
    m: &M,
    os: &E,
    bus: &B,
    b: &Bases,
    i2c_init: impl FnOnce(u32) -> Result<(), i32>,
    fb_bytes: usize,
) -> Result<Choice, Failed> {
    prepare_with(m, os, bus, b, i2c_init, fb_bytes, choose_forced)
}

/// [`choose`] or [`choose_forced`].
type Chooser = fn(Result<&[u8], i32>, usize) -> Result<Choice, i32>;

fn prepare_with<M: Mmio, E: Env, B: Env>(
    m: &M,
    os: &E,
    bus: &B,
    b: &Bases,
    i2c_init: impl FnOnce(u32) -> Result<(), i32>,
    fb_bytes: usize,
    pick: Chooser,
) -> Result<Choice, Failed> {
    disp_clk::enable_display_roots(m, b.ccm, b.anatop, os, FALLBACK.pixel_clock_hz).map_err(at(stage::CLOCKS))?;
    gpc::power_up(m, b.gpc, os, &gpc::DISPMIX, || disp_clk::bus_release(m, b.blk, os)).map_err(at(stage::DISPMIX))?;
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
    dsim_release(m, b.blk, os, || gpc::power_up(m, b.gpc, os, &gpc::MIPI, || ())).map_err(at(stage::DSIM_RELEASE))?;
    let rate = disp_clk::enable_i2c2(m, b.ccm).map_err(at(stage::I2C))?;
    i2c_init(rate).map_err(at(stage::I2C))?;
    let bridge = Bridge::new(bus);
    bridge.init(&Config::as_wired(DT_LANES as u8)).map_err(at(stage::BRIDGE_PROBE))?;
    let mut edid = [0u8; 2 * EDID_BLOCK];
    let read = read_edid(os, &bridge, &mut edid);
    let c = pick(read.map(|n| &edid[..n]), fb_bytes).map_err(at(stage::MODE))?;
    log_line(os, &c);
    Ok(c)
}

/// What the DSIM takes from the eLCDIF on this SoC, whatever the mode: HSYNC,
/// VSYNC and DE all active low at the eLCDIF. The DSIM's own inputs are active
/// high (IMX8MNRM 13.6.2.7.2, "Vsync, Hsync, and VDEN are active high
/// signals") and the glue between the two blocks on the 8M Mini and Nano
/// inverts them (Linux v6.12 drivers/gpu/drm/bridge/samsung-dsim.c:1587-1603,
/// which quotes the manual and forces negative syncs for these two SoCs). NXP's
/// tree gets the same register value in two steps: the DSIM turns the mode
/// into +h +v, DE high (K:drivers/gpu/drm/bridge/sec-dsim.c:1568-1590), and the
/// controller inverts that (`imx8mm_pdata`, K:drivers/gpu/imx/lcdif/
/// lcdif-common.c:69-73,470-494). The sink's polarity goes nowhere near here: a
/// DSI link carries sync packets, not levels, and the ADV7535 gives HSYNC and
/// VSYNC the mode's polarity on the HDMI side ([`Bridge::start`], main map
/// 0x17).
pub const DSIM_INPUT: Polarity = Polarity { hsync_low: true, vsync_low: true, de_low: true, pxck_falling: false };

/// The eLCDIF timing for `m`: the porches and syncs as they are, the
/// polarities the DSIM's ([`DSIM_INPUT`]).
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
        pol: DSIM_INPUT,
    }
}

/// What the ADV7535 is told of the mode: the VIC of 1080p60 when that is the
/// mode (none otherwise, as Linux's CEA match finds for the 800x800 modes),
/// the aspect from the active size (used with a VIC only), the frame rate.
/// `hdmi` is not read by [`Bridge::start_nxp`]: [`Choice::caps`] is.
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
    start_format(m, os, bus, b, c, fb_phys, Format::Xrgb8888)
}

/// [`start`] for a buffer, and later flips, of `format`.
pub fn start_format<M: Mmio, E: Env, B: Env>(
    m: &M,
    os: &E,
    bus: &B,
    b: &Bases,
    c: &Choice,
    fb_phys: u64,
    format: Format,
) -> Result<(), Failed> {
    let md = &c.mode;
    let mut lcd = Elcdif::new(m, os, b.lcdif);
    lcd.reset().map_err(at(stage::LCDIF))?;
    let plan =
        disp_clk::enable_display_roots(m, b.ccm, b.anatop, os, md.pixel_clock_hz).map_err(at(stage::PIXEL_CLOCK))?;
    let real = plan.pll_hz / plan.div;
    if real != md.pixel_clock_hz {
        ylog!(os, Wrn, "display: pixel clock {} Hz for a {} Hz mode", real, md.pixel_clock_hz);
    }
    lcd.configure(&lcdif_timing(md), format).map_err(at(stage::LCDIF))?;
    lcd.set_framebuffer(fb_phys, md.hactive * format.bytes(), format).map_err(at(stage::LCDIF))?;
    let link = Link {
        mode: *md,
        lanes: c.lanes,
        pll_ref_hz: IMX8MN_DSIM_REF_HZ,
        lane_rate_hz: c.fit.lane_rate_hz,
        esc_max_hz: 0,
        flags: adv7535::DSI_MODE_FLAGS,
    };
    samsung_dsim::attach_for(&IMX8MN, m, b.dsim, os, &link)
        .map_err(|f| Failed { stage: stage::DSIM, errno: f.errno })?;
    lcd.enable().map_err(at(stage::LCDIF))?;
    samsung_dsim::video_start(m, b.dsim);
    // the count the DSIM was attached with, no second rule; NXP's enable
    let cfg = Config::as_wired(c.lanes as u8);
    Bridge::new(bus).start_nxp(&cfg, md, &sink_for(md), c.caps).map_err(at(stage::BRIDGE_START))?;
    Ok(())
}

/// The scan-out's [`elcdif::Status`] now.
pub fn lcdif_status<M: Mmio, E: Env>(m: &M, os: &E, b: &Bases) -> elcdif::Status {
    Elcdif::new(m, os, b.lcdif).status()
}

/// [`Elcdif::flip`] of the scan-out [`start`] left running.
pub fn flip<M: Mmio, E: Env>(m: &M, os: &E, b: &Bases, fb_phys: u64) -> Result<(), i32> {
    Elcdif::new(m, os, b.lcdif).flip(fb_phys)
}

/// [`Elcdif::flip_done`] of that scan-out.
pub fn flip_done<M: Mmio, E: Env>(m: &M, os: &E, b: &Bases) -> Result<bool, i32> {
    Elcdif::new(m, os, b.lcdif).flip_done()
}

/// The C side (`include/yakogl_drivers.h` has the twins of these structs and
/// pins their sizes): driver/samples/imx8mn_display800.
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
        /// Bit 0 hsync high, 1 vsync high, 2 DE high; 3 the sink is HDMI, 4
        /// it takes the HDMI vendor infoframe ([`Choice::caps`]).
        pub flags: u32,
        pub lanes: u32,
        pub lane_rate_hz: u32,
        /// 1 from the EDID, 0 the fallback or forced.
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
            flags: u32::from(m.hsync_high)
                | u32::from(m.vsync_high) << 1
                | u32::from(m.de_high) << 2
                | u32::from(c.caps.is_hdmi) << 3
                | u32::from(c.caps.hdmi_infoframe) << 4,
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
        let caps = SinkCaps { is_hdmi: c.flags & 8 != 0, hdmi_infoframe: c.flags & 16 != 0 };
        Ok(Choice { mode, source, verdict: Verdict::Ok, lanes: c.lanes, fit, caps })
    }

    /// `YD_IMX8MN_DISPLAY_FMT_*` of yakogl_drivers.h; None for another value.
    pub fn format_from_c(format: u32) -> Option<Format> {
        match format {
            0 => Some(Format::Xrgb8888),
            1 => Some(Format::Xbgr8888),
            _ => None,
        }
    }

    #[cfg(any(feature = "imx8mn", test))]
    pub mod entry {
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
            // SAFETY: the caller's contract.
            unsafe { prepare_c(env, bases, fb_bytes, out, choose) }
        }

        /// [`yd_imx8mn_display_prepare`] with the mode forced to 1920x1080@60
        /// ([`choose_forced`]).
        ///
        /// # Safety
        /// As [`yd_imx8mn_display_prepare`].
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_prepare_1080p(
            env: *const YdEnv,
            bases: *const Bases,
            fb_bytes: usize,
            out: *mut YdImx8mnMode,
        ) -> i32 {
            // SAFETY: the caller's contract.
            unsafe { prepare_c(env, bases, fb_bytes, out, choose_forced) }
        }

        /// # Safety
        /// As [`yd_imx8mn_display_prepare`].
        unsafe fn prepare_c(
            env: *const YdEnv,
            bases: *const Bases,
            fb_bytes: usize,
            out: *mut YdImx8mnMode,
            pick: Chooser,
        ) -> i32 {
            if env.is_null() || bases.is_null() || out.is_null() {
                return -EINVAL;
            }
            // SAFETY: the caller's contract.
            let (env, b, out) = unsafe { (&*env, &*bases, &mut *out) };
            // SAFETY: every address used is one of `b`'s mapped ranges.
            let hw = unsafe { Hw::new() };
            let bus = Adv7535Bus { i2c: ImxI2c::new(&hw, b.i2c2), os: env };
            let i2c_init = |rate| bus.i2c.init(rate, I2C_HZ).map(|_| ());
            match prepare_with(&hw, env, &bus, b, i2c_init, fb_bytes, pick) {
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
            // SAFETY: the caller's contract.
            unsafe { start_c(env, bases, mode, fb_phys, Format::Xrgb8888) }
        }

        /// [`yd_imx8mn_display_start`] for a buffer of `format`
        /// ([`format_from_c`]); `-EINVAL` for another value, nothing written.
        ///
        /// # Safety
        /// As [`yd_imx8mn_display_start`].
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_start_format(
            env: *const YdEnv,
            bases: *const Bases,
            mode: *mut YdImx8mnMode,
            fb_phys: u64,
            format: u32,
        ) -> i32 {
            match format_from_c(format) {
                // SAFETY: the caller's contract.
                Some(f) => unsafe { start_c(env, bases, mode, fb_phys, f) },
                None => -EINVAL,
            }
        }

        /// Show the buffer at `fb_phys` from the next frame boundary on
        /// ([`flip`]); does not wait. 0, `-EINVAL` or `-ENODEV` (not running).
        ///
        /// # Safety
        /// `env` and `bases` are valid, `bases.lcdif` is the mapped eLCDIF;
        /// `fb_phys` is a buffer as [`yd_imx8mn_display_start`]'s, of the
        /// format given at the start; the caller serialises the calls.
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_flip(env: *const YdEnv, bases: *const Bases, fb_phys: u64) -> i32 {
            if env.is_null() || bases.is_null() {
                return -EINVAL;
            }
            // SAFETY: the caller's contract.
            let (env, b, hw) = unsafe { (&*env, &*bases, Hw::new()) };
            flip(&hw, env, b, fb_phys).map_or_else(|e| e, |()| 0)
        }

        /// Whether the last flip is on the screen ([`flip_done`]): 1 yes, 0
        /// not yet, `-EINVAL` or `-ENODEV` (not running).
        ///
        /// # Safety
        /// `env` and `bases` as for [`yd_imx8mn_display_flip`].
        #[no_mangle]
        pub unsafe extern "C" fn yd_imx8mn_display_flip_done(env: *const YdEnv, bases: *const Bases) -> i32 {
            if env.is_null() || bases.is_null() {
                return -EINVAL;
            }
            // SAFETY: the caller's contract.
            let (env, b, hw) = unsafe { (&*env, &*bases, Hw::new()) };
            flip_done(&hw, env, b).map_or_else(|e| e, i32::from)
        }

        /// # Safety
        /// As [`yd_imx8mn_display_start`].
        unsafe fn start_c(
            env: *const YdEnv,
            bases: *const Bases,
            mode: *mut YdImx8mnMode,
            fb_phys: u64,
            format: Format,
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
            match start_format(&hw, env, &bus, b, &c, fb_phys, format) {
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
#[path = "display_tests.rs"]
mod display_tests;

#[cfg(test)]
mod tests {
    //! The chain against one fake register file (the PLL locks; the GPC's
    //! requests self-clear; DISPMIX's handshake is acknowledged only while the
    //! domain has power, its request bit 7 is set and DISPLAY_BLK_CTRL's bus
    //! clock and reset bits are both set; an access to DISPLAY_BLK_CTRL with
    //! the domain off panics, where the board hangs; the eLCDIF has its `_SET`/`_CLR` aliases and a reset `CTRL` of
    //! 0xC000_0000, the DSIM is always ready) and a fake ADV7535 on its four
    //! I2C maps (HPD high, an EDID that is ready once its segment is
    //! written). Both log into one event list, so the order across MMIO and
    //! I2C is checked.
    use super::*;
    use crate::env::Level;
    use crate::errno::ENODEV;
    use crate::ip::adv7535::{reg, BUS_DSI_CEC, BUS_EDID, BUS_MAIN, BUS_PACKET};
    use crate::ip::edid::wsd034;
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
        /// The handshake is never acknowledged.
        no_ack: bool,
        /// DISPMIX's power-up request never clears; the domain stays off.
        no_pup: bool,
        /// DISPMIX has power.
        dispmix: Cell<bool>,
        /// Accesses to DISPLAY_BLK_CTRL, reads included.
        blk_accesses: Cell<u32>,
    }

    /// `GPC_PU_PWRHSK` at U-Boot's prompt after a cold start: request bit 7
    /// set, acknowledge bit 25 clear (2026-12-28-imx8mn-display-b5b51ed7).
    const COLD_PWRHSK: u32 = 0x00ff_ffff;

    impl Hw {
        fn new(log: &Log) -> Hw {
            let h = Hw {
                regs: RefCell::new(BTreeMap::new()),
                log: log.clone(),
                no_ack: false,
                no_pup: false,
                dispmix: Cell::new(false),
                blk_accesses: Cell::new(0),
            };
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
        fn see_blk(&self, a: usize) {
            if (B.blk..B.blk + 0x1000).contains(&a) {
                self.blk_accesses.set(self.blk_accesses.get() + 1);
                assert!(self.dispmix.get(), "DISPLAY_BLK_CTRL {a:#x} with DISPMIX off: the board hangs");
            }
        }
        /// The acknowledge bit, as it is now.
        fn hsk_ack(&self) -> u32 {
            let bus = self.peek(B.blk + CLK_EN_CSR) & self.peek(B.blk + SFT_RSTN_CSR) & disp_clk::BUS_BIT != 0;
            let req = self.peek(B.gpc + gpc::PU_PWRHSK) & (1 << 7) != 0;
            u32::from(self.dispmix.get() && req && bus && !self.no_ack) << 25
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
            if a == B.gpc + gpc::PU_PWRHSK {
                return self.peek(a) | self.hsk_ack();
            }
            self.see_blk(a);
            self.peek(a)
        }
        fn write32(&self, a: usize, v: u32) {
            self.see_blk(a);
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
                let mapped = self.peek(B.gpc + gpc::A53_MAPPING) & (1 << 12) != 0;
                if v & (1 << 10) != 0 && mapped && !self.no_pup {
                    self.dispmix.set(true);
                }
                // a request self-clears
                self.poke(a, if self.no_pup { v & (1 << 10) } else { 0 });
            } else if a == B.gpc + gpc::PU_PWRHSK {
                self.poke(a, v & !(1 << 25)); // the acknowledge is read only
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
        /// HPD is low until this many ms of sleep have passed.
        hpd_from_ms: Cell<u32>,
        slept_ms: Cell<u32>,
        /// This many EDID fetches end in a DDC error.
        ddc_errors: Cell<u32>,
        log: Log,
    }

    impl Adv {
        fn new(log: &Log, edid: &[u8]) -> Adv {
            let mut maps = [[0u8; 256]; 4];
            maps[0][0] = 0x14;
            maps[0][usize::from(reg::POWER)] = 0x50;
            let mut e = edid.to_vec();
            e.resize(512, 0);
            Adv {
                maps: RefCell::new(maps),
                edid: e,
                hpd: Cell::new(true),
                hpd_from_ms: Cell::new(0),
                slept_ms: Cell::new(0),
                ddc_errors: Cell::new(0),
                log: log.clone(),
            }
        }
        fn get(&self, bus: u32, r: u8) -> u8 {
            self.maps.borrow()[bus as usize][usize::from(r)]
        }
    }

    impl Env for Adv {
        fn busy_wait_us(&self, _: u32) {}
        fn sleep_ms(&self, ms: u32) {
            self.slept_ms.set(self.slept_ms.get() + ms);
        }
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
                    match self.ddc_errors.get() {
                        0 => map[usize::from(reg::INT0)] |= reg::INT0_EDID_READY,
                        n => {
                            self.ddc_errors.set(n - 1);
                            map[usize::from(reg::INT1)] |= reg::INT1_DDC_ERROR;
                        }
                    }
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
            let hpd = self.hpd.get() && self.slept_ms.get() >= self.hpd_from_ms.get();
            if bus == BUS_MAIN && at == usize::from(reg::STATUS) && hpd {
                rd[0] |= reg::STATUS_HPD;
            }
            Ok(())
        }
        fn gpio_set(&self, _: u32, _: bool) -> Result<(), i32> {
            Ok(())
        }
    }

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
        // a fallback has its warning first
        assert_eq!(l.len(), 1 + usize::from(c.source == Source::Fallback));
        let (level, text) = l.last().unwrap();
        assert_eq!(*level, Level::Inf);
        text.clone()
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
    fn the_panels_edid_gives_800x800_on_four_lanes() {
        let e = wsd034::EDID;
        let c = choose(Ok(&e), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.verdict), (wsd034::MODE, Source::Edid, Verdict::Ok));
        assert_eq!(c.lanes, 4, "under 80 MHz too");
        assert_eq!(c.fit, mode_fit::fit(&wsd034::MODE, 4, IMX8MN_DSIM_REF_HZ).unwrap());
        assert_eq!(c.fit.lane_rate_hz, 356_400_000);
        assert_eq!(line(&c), "display: mode 800x800@59400000 from edid, fit ok");
        // the 800x800 buffer is enough for it
        assert_eq!(choose(Ok(&e), 800 * 800 * 4).unwrap().mode, wsd034::MODE);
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
            .map(|c| VideoMode { pixel_clock_hz: c * 10_000, ..wsd034::MODE })
            .find(|m| mode_fit::fit(m, DT_LANES, IMX8MN_DSIM_REF_HZ).is_err())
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
        assert!(mode_fit::fit(&big, DT_LANES, IMX8MN_DSIM_REF_HZ).is_ok());
        let c = choose(Ok(&edid_with(&big)), FB_1080).unwrap();
        assert_eq!((c.mode, c.verdict), (FHD1080_60, Verdict::TooBig { width: 2040, height: 1040 }));
        // a buffer too small for the fallback is an error
        assert_eq!(choose(Err(-ENODEV), 800 * 800 * 4), Err(-EINVAL));
    }

    #[test]
    fn prepare_forced_reads_the_edid_and_starts_1080p() {
        let log = Log::default();
        let (hw, adv, os) = (Hw::new(&log), Adv::new(&log, &wsd034::EDID), TestEnv::default());
        let c = prepare_forced(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!((c.mode, c.source, c.verdict), (FHD1080_60, Source::Forced, Verdict::Ok));
        // HDMI from the panel's extension block, so the EDID was read
        assert!(c.caps.is_hdmi);
        let lines = os.lines.borrow();
        assert!(lines.iter().any(|(_, t)| t == "display: mode 1920x1080@148500000 forced, fit ok"), "{lines:?}");
        assert!(lines.iter().all(|(l, _)| *l != Level::Wrn), "{lines:?}");
        drop(lines);
        let c = ffi::from_c(&ffi::to_c(&c)).unwrap();
        assert_eq!((c.mode, c.fit.lane_rate_hz), (FHD1080_60, 891_000_000));
        start(&hw, &os, &adv, &B, &c, 0x4000_0000).unwrap();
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
        let bus_out = pos(&l, |e| matches!(e, Ev::W(a, v) if *a == blk + SFT_RSTN_CSR && v & disp_clk::BUS_BIT != 0));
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
            pll, axi, pixel, gate, dispmix, hsk, bus, bus_out, lcdif_out, dsim_clk, mipi, dsim_out, phy_out, i2c_root,
            i2c_gate, init, first_i2c, segment,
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
        let adv = Adv::new(&log, &wsd034::EDID);
        adv.hpd.set(false);
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!((c.source, c.verdict), (Source::Fallback, Verdict::NoEdid(-ENODEV)));
        let want = format!("display: mode 1920x1080@148500000 from fallback, fit no-edid {}", -ENODEV);
        assert_eq!(os.lines.borrow().last().unwrap().1, want);
    }

    fn prepared(adv: &Adv) -> (Choice, Vec<(Level, String)>) {
        let os = TestEnv::default();
        let c = prepare(&Hw::new(&adv.log), &os, adv, &B, |_| Ok(()), FB_1080).unwrap();
        let lines = os.lines.borrow().clone();
        (c, lines)
    }

    /// Without a sink the wait is bounded, and the fallback says what it is.
    #[test]
    fn a_fallback_is_a_warning_before_the_mode_line() {
        let adv = Adv::new(&Rc::default(), &wsd034::EDID);
        adv.hpd.set(false);
        let (_, lines) = prepared(&adv);
        assert_eq!(adv.slept_ms.get(), HPD_TIMEOUT_MS);
        let (level, text) = &lines[lines.len() - 2];
        assert!(*level == Level::Wrn && text.contains("fixed fallback"), "{text}");
    }

    /// The read falls into one of the panel's HPD drops (0.5 s): it waits for
    /// HPD to come back and to stay, then gets the panel's mode.
    #[test]
    fn an_hpd_drop_is_waited_out() {
        let adv = Adv::new(&Rc::default(), &wsd034::EDID);
        adv.hpd_from_ms.set(500);
        let (c, lines) = prepared(&adv);
        assert_eq!((c.mode, c.source), (wsd034::MODE, Source::Edid));
        assert!((500 + HPD_STABLE_MS..HPD_TIMEOUT_MS).contains(&adv.slept_ms.get()), "{}", adv.slept_ms.get());
        assert!(!lines.iter().any(|l| l.0 == Level::Wrn));
    }

    /// Failed reads are retried, a bounded number of times, each with a line.
    #[test]
    fn a_failed_edid_read_is_retried() {
        let failed = |lines: &[(Level, String)]| lines.iter().filter(|l| l.1.contains("EDID read")).count() as u32;
        let adv = Adv::new(&Rc::default(), &wsd034::EDID);
        adv.ddc_errors.set(EDID_TRIES - 1);
        let (c, lines) = prepared(&adv);
        assert_eq!((c.mode, c.source, failed(&lines)), (wsd034::MODE, Source::Edid, EDID_TRIES - 1));

        let adv = Adv::new(&Rc::default(), &wsd034::EDID);
        adv.ddc_errors.set(u32::MAX);
        let (c, lines) = prepared(&adv);
        assert_eq!((c.mode, c.verdict, failed(&lines)), (FALLBACK, Verdict::NoEdid(-crate::errno::EIO), EDID_TRIES));

        // a block whose checksum is wrong is no EDID either
        let mut bad = wsd034::EDID;
        bad[127] ^= 1;
        let (c, lines) = prepared(&Adv::new(&Rc::default(), &bad));
        assert_eq!((c.verdict, failed(&lines)), (Verdict::NoEdid(-EINVAL), EDID_TRIES));
    }

    /// The acknowledge never comes: the bus bits were released before the wait
    /// and nothing else of the block control was touched, the eLCDIF's and the
    /// DSIM's bits included; the line names the handshake.
    #[test]
    fn a_dispmix_without_handshake_stops_after_the_bus_release() {
        let log: Log = Rc::default();
        let mut hw = Hw::new(&log);
        hw.no_ack = true;
        hw.poke(B.gpc + gpc::A53_MAPPING, 0xffff);
        hw.poke(B.gpc + gpc::PU_PWRHSK, COLD_PWRHSK);
        let adv = Adv::new(&log, &[]);
        let os = TestEnv::default();
        let r = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080);
        assert_eq!(r, Err(Failed { stage: stage::DISPMIX, errno: -ETIMEDOUT }));
        let blk: Vec<Ev> =
            log.borrow().iter().filter(|e| matches!(e, Ev::W(a, _) if a & !0xfff == B.blk)).cloned().collect();
        assert_eq!(blk, [Ev::W(B.blk + CLK_EN_CSR, 0x100), Ev::W(B.blk + SFT_RSTN_CSR, 0x100)]);
        assert_eq!(hw.blk_accesses.get(), 4, "the two read-modify-writes, no read for the report");
        assert_eq!(
            *os.lines.borrow(),
            [(
                Level::Err,
                "display: dispmix handshake not acknowledged in 1000 us: MAPPING 0x0000ffff PUP_REQ 0x00000000 \
                 PWRHSK 0x00ffffff PGC_CTRL 0x00000000"
                    .to_string()
            )]
        );
    }

    /// The power-up request never clears, so the domain may be off: the block
    /// control is neither read nor written, the handshake is not requested,
    /// and the line names the request.
    #[test]
    fn a_dispmix_power_up_that_never_clears_leaves_the_block_control_alone() {
        let log: Log = Rc::default();
        let mut hw = Hw::new(&log);
        hw.no_pup = true;
        let adv = Adv::new(&log, &[]);
        let os = TestEnv::default();
        let r = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080);
        assert_eq!(r, Err(Failed { stage: stage::DISPMIX, errno: -ETIMEDOUT }));
        assert_eq!(hw.blk_accesses.get(), 0);
        assert!(!log.borrow().iter().any(w(B.gpc + gpc::PU_PWRHSK)));
        assert_eq!(
            *os.lines.borrow(),
            [(
                Level::Err,
                "display: dispmix power-up request not cleared in 1000 us: MAPPING 0x00001000 PUP_REQ 0x00000400 \
                 PWRHSK 0x00000000 PGC_CTRL 0x00000000"
                    .to_string()
            )]
        );
    }

    /// The cold start of 2026-12-28, from the registers read there. Without
    /// both bus bits (the order before the fix released neither until after
    /// the wait) the handshake is not acknowledged, as on the board; with
    /// them, it is.
    #[test]
    fn a_cold_dispmix_is_acknowledged_only_with_both_bus_bits() {
        let up = |bits: &[usize]| {
            let hw = Hw::new(&Log::default());
            hw.poke(B.gpc + gpc::A53_MAPPING, 0xffff);
            hw.poke(B.gpc + gpc::PU_PWRHSK, COLD_PWRHSK);
            let r = gpc::power_up(&hw, B.gpc, &TestEnv::default(), &gpc::DISPMIX, || {
                for r in bits {
                    hw.modify32(B.blk + r, disp_clk::BUS_BIT, disp_clk::BUS_BIT);
                }
            });
            assert_eq!(gpc::is_up(&hw, B.gpc, &gpc::DISPMIX), r.is_ok());
            r
        };
        assert_eq!(up(&[]), Err(-ETIMEDOUT));
        assert_eq!(up(&[CLK_EN_CSR]), Err(-ETIMEDOUT));
        assert_eq!(up(&[SFT_RSTN_CSR]), Err(-ETIMEDOUT));
        assert_eq!(up(&[CLK_EN_CSR, SFT_RSTN_CSR]), Ok(()));
    }

    /// A warm start: DISPMIX is up and acknowledged, the block control as a
    /// running display has it. The power-up passes without a line and without
    /// clearing a bit of the block control.
    #[test]
    fn a_warm_dispmix_stays_up_and_keeps_the_block_controls_bits() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        hw.dispmix.set(true);
        hw.poke(B.gpc + gpc::A53_MAPPING, 0xffff);
        hw.poke(B.gpc + gpc::PU_PWRHSK, COLD_PWRHSK);
        hw.poke(B.blk + CLK_EN_CSR, 0x133);
        hw.poke(B.blk + SFT_RSTN_CSR, 0x133);
        assert!(gpc::is_up(&hw, B.gpc, &gpc::DISPMIX));
        let os = TestEnv::default();
        gpc::power_up(&hw, B.gpc, &os, &gpc::DISPMIX, || disp_clk::bus_release(&hw, B.blk, &os)).unwrap();
        assert!(os.lines.borrow().is_empty());
        assert!(log.borrow().iter().all(|e| !matches!(e, Ev::W(a, v) if a & !0xfff == B.blk && *v != 0x133)));
        // and the whole of steps 1-4 on top of it
        let adv = Adv::new(&log, &wsd034::EDID);
        assert_eq!(prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap().mode, wsd034::MODE);
        assert_eq!((hw.peek(B.blk + CLK_EN_CSR), hw.peek(B.blk + SFT_RSTN_CSR)), (0x133, 0x133));
    }

    #[test]
    fn start_runs_lcdif_reset_pixel_clock_lcdif_dsim_then_the_bridge() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, &wsd034::EDID);
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        assert_eq!(c.mode, wsd034::MODE);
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
        let order = [lcd_reset, pixel, timing, cur, pll, standby, run, video, lanes];
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        // 59.4 MHz from 594 MHz / 10; the framebuffer and its 800-pixel line
        assert_eq!(hw.peek(B.ccm + 0xa500), 0x1100_0009);
        assert_eq!(hw.peek(B.lcdif + lr::CUR_BUF), fb as u32);
        assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (800 << 16) | 800);
        assert_eq!(hw.peek(B.lcdif + lr::VDCTRL2) & 0x3_ffff, 1100);
        // ENABLE_PRESENT, both units in lines, every polarity bit clear, 4
        // lines of vsync: the value of the board's Linux (issue #33916)
        assert_eq!(hw.peek(B.lcdif + lr::VDCTRL0), 1 << 28 | 1 << 21 | 1 << 20 | 4);
        assert_eq!(hw.peek(B.lcdif + lr::VDCTRL0), 0x1030_0004);
        // the sink still gets -h -v: the ADV7535 inverts both syncs
        assert_eq!(adv.get(BUS_MAIN, reg::SYNC_POLARITY), 0x60);
        // the DSIM and the ADV7535 (0x1c lanes, 0x16 clock divider) agree on
        // 4 lanes
        let cfg = hw.peek(B.dsim + dr::DSI_CONFIG as usize);
        assert_eq!(crate::mmio::get(dr::dsi_config::NUMOFDATLANE_MASK, cfg), 3);
        // and the DSIM sends the sync pulses the ADV7535 asks for
        assert_ne!(cfg & dr::dsi_config::SYNCINFORM_MASK, 0);
        assert_eq!((adv.get(BUS_DSI_CEC, 0x1c), adv.get(BUS_DSI_CEC, 0x16)), (4 << 4, 3 << 3));
        // the link's words, all equal to the board's Linux (issue #33916)
        let dsim = |off: u32| hw.peek(B.dsim + off as usize);
        assert_eq!(cfg, 0x1a80_707f);
        assert_eq!(dsim(dr::DSI_PLLCTRL), 0x0081_6524);
        assert_eq!(dsim(dr::DSI_MHPORCH), 0x002d_0090);
        assert_eq!(dsim(dr::DSI_MSYNC), 0x0100_0012);
        let pms = samsung_dsim::programmed_pms(&hw, B.dsim, IMX8MN_DSIM_REF_HZ).unwrap();
        assert_eq!(pms.fout_hz, 356_400_000);
        assert!(!samsung_dsim::is_held(&hw, B.dsim));
        assert!(lcdif_status(&hw, &os, &B).running);
    }

    /// A GL window's byte order differs from `start`'s in the eLCDIF's line
    /// patterns alone; a flip after it is one register write.
    #[test]
    fn start_format_changes_only_the_line_patterns_and_a_flip_follows() {
        let run = |format| {
            let log: Log = Rc::default();
            let (hw, adv, os) = (Hw::new(&log), Adv::new(&log, &wsd034::EDID), TestEnv::default());
            let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
            match format {
                Some(f) => start_format(&hw, &os, &adv, &B, &c, 0x6800_0000, f).unwrap(),
                None => start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap(),
            }
            (hw, log)
        };
        let (plain, _) = run(None);
        let (hw, log) = run(Some(Format::Xbgr8888));
        let ctrl2 = B.lcdif + lr::CTRL2;
        assert_eq!((plain.peek(ctrl2), hw.peek(ctrl2)), (0x0080_0000, 0x0085_5000));
        let rest = |h: &Hw| h.regs.borrow().iter().filter(|r| *r.0 != ctrl2).map(|r| (*r.0, *r.1)).collect::<Vec<_>>();
        assert_eq!(rest(&plain), rest(&hw));

        let os = TestEnv::default();
        log.borrow_mut().clear();
        flip(&hw, &os, &B, 0x6900_0000).unwrap();
        assert_eq!(flip_done(&hw, &os, &B), Ok(false));
        hw.poke(B.lcdif + lr::CUR_BUF, 0x6900_0000);
        assert_eq!(flip_done(&hw, &os, &B), Ok(true));
        assert_eq!(*log.borrow(), [Ev::W(B.lcdif + lr::NEXT_BUF, 0x6900_0000)]);
    }

    /// The eLCDIF scans out at entry (NXP's U-Boot had its video on): the chain
    /// stops it, before the pixel clock changes, and comes up as from cold.
    #[test]
    fn start_stops_an_lcdif_left_running() {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        hw.poke(B.lcdif + lr::CTRL, 0x000a_0f21);
        hw.poke(B.lcdif + lr::VDCTRL4, lr::vdctrl4::SYNC_SIGNALS_ON | 800);
        let adv = Adv::new(&log, &wsd034::EDID);
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        log.borrow_mut().clear();
        start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap();
        let l = log.borrow();
        let clr = B.lcdif + lr::CTRL + lr::CLR;
        let stop = pos(&l, |e| *e == Ev::W(clr, lr::ctrl::DOTCLK_MODE));
        let sync_off = pos(&l, |e| *e == Ev::W(B.lcdif + lr::VDCTRL4, 800));
        let pixel = pos(&l, w(B.ccm + 0xa500));
        let timing = pos(&l, w(B.lcdif + lr::VDCTRL0));
        assert!(stop < sync_off && sync_off < pixel && pixel < timing);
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
        // +h +v at the sink: the same polarity into the DSIM, no inversion after
        assert_eq!(hw.peek(B.lcdif + lr::VDCTRL0), 0x1030_0005);
        assert_eq!(adv.get(BUS_MAIN, reg::SYNC_POLARITY), 0);
        // VIC 16 in the AVI infoframe's PB4 (0x52 + 3 + 4)
        assert_eq!(sink_for(&c.mode).vic, 16);
    }

    #[test]
    fn the_c_struct_round_trips_and_a_changed_one_is_refused() {
        let c = choose(Ok(&wsd034::EDID), FB_1080).unwrap();
        let s = ffi::to_c(&c);
        // DE high, and the panel's EDID has an HDMI VSDB (bit 3), no HDMI
        // vendor infoframe (bit 4)
        assert_eq!((s.hactive, s.vactive, s.lanes, s.from_edid, s.flags), (800, 800, 4, 1, 4 | 8));
        let back = ffi::from_c(&s).unwrap();
        assert_eq!((back.mode, back.lanes, back.fit, back.source), (c.mode, c.lanes, c.fit, c.source));
        assert_eq!(back.caps, c.caps);
        let vsi = ffi::from_c(&ffi::YdImx8mnMode { flags: s.flags | 16, ..s }).unwrap();
        assert_eq!(vsi.caps, SinkCaps { is_hdmi: true, hdmi_infoframe: true });
        assert_eq!(ffi::from_c(&ffi::YdImx8mnMode { lane_rate_hz: 1, ..s }), Err(-EINVAL));
        assert_eq!(ffi::from_c(&ffi::YdImx8mnMode { pixel_clock_hz: 200_000_000, ..s }), Err(-EINVAL));
    }

    /// The count in the C struct is the link's: whatever it says, the DSIM
    /// and the ADV7535 run the same one.
    #[test]
    fn the_dsim_and_the_bridge_take_their_lanes_from_the_choice() {
        let mut s = ffi::to_c(&choose(Ok(&wsd034::EDID), FB_1080).unwrap());
        for lanes in [4, 3] {
            s.lanes = lanes;
            s.lane_rate_hz = mode_fit::fit(&wsd034::MODE, lanes, IMX8MN_DSIM_REF_HZ).unwrap().lane_rate_hz;
            let log: Log = Rc::default();
            let hw = Hw::new(&log);
            let adv = Adv::new(&log, &wsd034::EDID);
            start(&hw, &TestEnv::default(), &adv, &B, &ffi::from_c(&s).unwrap(), 0x6800_0000).unwrap();
            let cfg = hw.peek(B.dsim + dr::DSI_CONFIG as usize);
            assert_eq!(crate::mmio::get(dr::dsi_config::NUMOFDATLANE_MASK, cfg) + 1, lanes);
            assert_eq!(adv.get(BUS_DSI_CEC, 0x1c), (lanes as u8) << 4);
        }
    }

    #[test]
    fn the_lcdif_timing_carries_the_mode() {
        let t = lcdif_timing(&FHD1080_60);
        assert_eq!((t.h_total(), t.v_total(), t.pixel_clock_hz), (2200, 1125, 148_500_000));
        // the DSIM's input polarity, not the mode's (+h +v here, -h -v there)
        assert_eq!(t.pol, DSIM_INPUT);
        let t = lcdif_timing(&wsd034::MODE);
        assert_eq!((t.h_total(), t.v_total(), t.pol), (1100, 900, DSIM_INPUT));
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

    /// The two 800x800 EDIDs end to end, the panel's and the CVT-RB one: each
    /// gives its own mode on four lanes, and the DSIM the PLL words the
    /// board's Linux ran for that clock (note 4.4; the panel's PLLCTRL,
    /// 0x00816524, was read again on 2026-12-27). The two modes differ in
    /// hsync polarity: the eLCDIF's three polarity bits are clear for both,
    /// the ADV7535 has the mode's.
    #[test]
    fn both_800x800_edids_give_the_clock_and_dsim_pll_the_board_ran() {
        let panel = (wsd034::EDID.to_vec(), wsd034::MODE, (5, 594, 2), 0x60);
        let cvt_rb = (edid_with(&CVT_RB_800).to_vec(), CVT_RB_800, (2, 189, 2), 0x40);
        for (e, m, pll, hdmi_sync) in [panel, cvt_rb] {
            let hw = Hw::new(&Log::default());
            let adv = Adv::new(&Log::default(), &e);
            let os = TestEnv::default();
            let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
            assert_eq!((c.mode, c.source, c.verdict, c.lanes), (m, Source::Edid, Verdict::Ok, 4));
            start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap();
            let pms = samsung_dsim::programmed_pms(&hw, B.dsim, IMX8MN_DSIM_REF_HZ).unwrap();
            assert_eq!((pms.p, pms.m, pms.s), pll, "{m:?}");
            assert_eq!(hw.peek(B.lcdif + lr::VDCTRL0), 0x1030_0000 | m.vsync);
            assert_eq!(adv.get(BUS_MAIN, reg::SYNC_POLARITY), hdmi_sync, "{m:?}");
        }
    }

    /// The raster of each mode as DRM writes it (active, sync start, sync end,
    /// total): the panel's "800 868 900 1100 / 800 816 820 900" and the CVT-RB
    /// mode's "800 848 880 960 / 800 803 813 823".
    #[test]
    fn the_lcdif_timing_is_the_raster_of_the_mode() {
        for (m, h, v) in [
            (wsd034::MODE, (800, 868, 900, 1100), (800, 816, 820, 900)),
            (CVT_RB_800, (800, 848, 880, 960), (800, 803, 813, 823)),
        ] {
            let t = lcdif_timing(&m);
            let raster = |active, front, sync, total| (active, active + front, active + front + sync, total);
            assert_eq!(raster(t.h_active, t.h_front, t.h_sync, t.h_total()), h);
            assert_eq!(raster(t.v_active, t.v_front, t.v_sync, t.v_total()), v);
            assert_eq!(t.pixel_clock_hz, m.pixel_clock_hz);
        }
    }

    /// NXP's Linux ran TRANSFER_COUNT H 1920 (the fbdev stride) in an
    /// 1100-pixel line and the eLCDIF stopped (note 4.6); here the line is the
    /// 800 active pixels, and the block refuses a stride of any other width.
    #[test]
    fn the_lcdif_stride_is_the_active_width_never_a_larger_one() {
        let hw = Hw::new(&Log::default());
        let os = TestEnv::default();
        let mut lcd = Elcdif::new(&hw, &os, B.lcdif);
        lcd.reset().unwrap();
        lcd.configure(&lcdif_timing(&wsd034::MODE), Format::Xrgb8888).unwrap();
        assert_eq!(lcd.set_framebuffer(0x6800_0000, 1920 * 4, Format::Xrgb8888), Err(-EINVAL));
        assert_eq!(lcd.set_framebuffer(0x6800_0000, 800 * FB_BPP, Format::Xrgb8888), Ok(()));
        assert_eq!(lcd.transfer_count(), (800, 800));
        assert_eq!(hw.peek(B.lcdif + lr::TRANSFER_COUNT), (800 << 16) | 800);
    }

    /// The panel's EDID with its CTA-861 extension, and that extension's
    /// HDMI VSDB grown to 8 payload bytes with HDMI_Video_present (byte 8 bit
    /// 5): a sink that takes the HDMI vendor infoframe.
    fn panel_edid_with_vsi() -> [u8; 256] {
        let mut e = wsd034::EDID;
        let ext = &mut e[128..];
        // the VSDB "65 03 0c 00 10 00" at the end of the data blocks
        let d = usize::from(ext[2]);
        let at = (4..d).find(|&i| ext[i] == 0x65 && ext[i + 1..i + 4] == [0x03, 0x0c, 0x00]).unwrap();
        assert_eq!(at + 6, d, "the VSDB ends the collection");
        // three more payload bytes moved in before the DTDs
        ext.copy_within(d..124, d + 3);
        ext[at] = 0x68;
        ext[d..d + 3].copy_from_slice(&[0x00, 0x00, 0x20]);
        ext[2] += 3;
        let sum = ext[..127].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        ext[127] = sum.wrapping_neg();
        e
    }

    fn started(edid: &[u8]) -> (Hw, Adv, Choice, Vec<Ev>) {
        let log: Log = Rc::default();
        let hw = Hw::new(&log);
        let adv = Adv::new(&log, edid);
        // the reset value of PACKET_ENABLE1 (adv7511_register_defaults:
        // every audio packet on)
        adv.maps.borrow_mut()[BUS_MAIN as usize][0x44] = 0x79;
        let os = TestEnv::default();
        let c = prepare(&hw, &os, &adv, &B, |_| Ok(()), FB_1080).unwrap();
        log.borrow_mut().clear();
        start(&hw, &os, &adv, &B, &c, 0x6800_0000).unwrap();
        let l = log.borrow().clone();
        (hw, adv, c, l)
    }

    /// Note section 5: the panel's 800x800 on the HDMI side as NXP's Linux
    /// (lf-6.18.20-2.0.0) sends it, register for register.
    #[test]
    fn the_800x800_hdmi_side_is_nxp_linuxs() {
        let (_, adv, c, l) = started(&wsd034::EDID);
        assert_eq!(c.caps, SinkCaps { is_hdmi: true, hdmi_infoframe: false });
        let main = |r| adv.get(BUS_MAIN, r);
        let cec = |r| adv.get(BUS_DSI_CEC, r);
        // HDMI mode with NXP's 0x16 (adv7533.c:100), the GC packet and SPD
        // on, of the second register only AVI (the audio packets of the reset
        // value off again, regcache_sync), 24-bit GC, no down dither
        assert_eq!(main(reg::HDMI_CFG), 0x16);
        assert_eq!(main(reg::PACKET_ENABLE0), 0x80 | 0x40);
        assert_eq!(main(reg::PACKET_ENABLE1), 0x10);
        assert_eq!((main(0x4c), main(0x49)), (0x04, 0x00));
        // -h -v on HDMI, the low refresh rate none
        assert_eq!((main(reg::SYNC_POLARITY), main(reg::INFOFRAME_UPDATE)), (0x60, 0));
        // AVI: RGB, A0, underscan; no picture aspect (VIC 0), active format
        // same as picture; Q full; VIC 0
        let avi: Vec<u8> = (0..16).map(|i| main(0x52 + i)).collect();
        assert_eq!(avi, [2, 13, 0x4d, 0x12, 0x08, 0x08, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // SPD in the packet map, no HDMI vendor infoframe
        let spd: Vec<u8> = (0..29).map(|i| adv.get(BUS_PACKET, i)).collect();
        assert_eq!(spd, adv7535::spd_infoframe_nxp());
        assert_eq!(&spd[4..19], b"Analog\0\0ADV7535");
        assert!((0xc0..0xc8).all(|r| adv.get(BUS_PACKET, r) == 0));
        // the DSI receiver: 4 lanes, /3, the panel's raster, the generator
        // running; CEC always active; HDMI on, test mode off
        assert_eq!((cec(0x1c), cec(0x16), cec(0x27)), (0x40, 0x18, 0xcb));
        let tg: Vec<u8> = (0x28..=0x37).map(cec).collect();
        // htotal 1100, hsw 32, hfp 68, hbp 200, vtotal 900, vsw 4, vfp 16, vbp 80
        assert_eq!(
            tg,
            [0x44, 0xc0, 0x02, 0x00, 0x04, 0x40, 0x0c, 0x80, 0x38, 0x40, 0x00, 0x40, 0x01, 0x00, 0x05, 0x00]
        );
        assert_eq!((cec(0xbe), cec(0x03), cec(0x55)), (0x3d, 0x89, 0x00));
        // the order of NXP's enable: the LP oscillator gated before the fixed
        // registers, lanes / divider / lanes, the generator (enable, porches,
        // reset); then the sync polarity, and after it the generator again,
        // so the generator's last reset follows the polarity (drv:753-760);
        // the infoframes last
        let i2c: Vec<(u32, u8, u8)> =
            l.iter().filter_map(|e| if let Ev::I2c(b, r, v) = e { Some((*b, *r, *v)) } else { None }).collect();
        let at = |e: (u32, u8, u8)| i2c.iter().position(|x| *x == e).unwrap_or_else(|| panic!("{e:?}"));
        let last = |e: (u32, u8, u8)| i2c.iter().rposition(|x| *x == e).unwrap();
        let cec_seq: Vec<(u8, u8)> = i2c.iter().filter(|e| e.0 == BUS_DSI_CEC).map(|e| (e.1, e.2)).collect();
        let first = cec_seq.iter().position(|e| e.0 == 0x03).unwrap();
        // bit 1 cleared of the 0x0B the probe's power-off left (adv7533.c:78)
        assert_eq!(cec_seq[first], (0x03, 0x09));
        assert_eq!(&cec_seq[first + 1..first + 6], &adv7535::DSI_CEC_FIXED_REGISTERS);
        assert_eq!(&cec_seq[first + 6..first + 10], &[(0x1c, 0x40), (0x16, 0x18), (0x1c, 0x40), (0x27, 0xcb)]);
        assert_eq!(cec_seq[first + 10].0, 0x28);
        assert_eq!(&cec_seq[first + 26..first + 29], &[(0x27, 0xcb), (0x27, 0x8b), (0x27, 0xcb)]);
        assert_eq!(&cec_seq[first + 29..first + 32], &[(0xbe, 0x3d), (0x03, 0x89), (0x55, 0x00)]);
        let pol = at((BUS_MAIN, reg::SYNC_POLARITY, 0x60));
        assert!(at((BUS_MAIN, reg::HDMI_CFG, 0x16)) < pol);
        assert!(pol < last((BUS_DSI_CEC, 0x27, 0x8b)));
        assert!(last((BUS_DSI_CEC, 0x27, 0xcb)) < at((BUS_MAIN, 0x52, 2)));
        assert!(at((BUS_MAIN, 0x52, 2)) < at((BUS_PACKET, 0x00, 0x83)));
    }

    /// The DSIM's CLKCTRL for the panel's mode is NXP's sec-dsim.c word, and
    /// the escape clock is under its 20 MHz.
    #[test]
    fn the_800x800_dsim_clock_word_is_nxp_linuxs() {
        let (hw, _, _, _) = started(&wsd034::EDID);
        let clk = hw.peek(B.dsim + dr::DSI_CLKCTRL as usize);
        assert_eq!(clk, 0x9 << 28 | 0x1f << 19 | 1 << 24 | 3);
    }

    /// An EDID without a CTA-861 extension (the CVT-RB one of 2026-12-24):
    /// DVI, as NXP's Linux runs it: no infoframe, the GC packet bit set by
    /// the DSI power-on all the same.
    #[test]
    fn a_sink_without_an_hdmi_vsdb_gets_dvi() {
        let (_, adv, c, l) = started(&edid_with(&CVT_RB_800));
        assert_eq!(c.caps, SinkCaps::default());
        assert_eq!(adv.get(BUS_MAIN, reg::HDMI_CFG), 0x14);
        assert_eq!(adv.get(BUS_MAIN, reg::PACKET_ENABLE0), 0x80);
        assert_eq!(adv.get(BUS_MAIN, reg::PACKET_ENABLE1), 0x00);
        assert!(!l.iter().any(|e| matches!(e, Ev::I2c(BUS_MAIN, 0x52, _) | Ev::I2c(BUS_PACKET, ..))));
        // +h -v on HDMI
        assert_eq!(adv.get(BUS_MAIN, reg::SYNC_POLARITY), 0x40);
        // no EDID at all is DVI too
        let c = choose(Err(-ENODEV), FB_1080).unwrap();
        assert_eq!(c.caps, SinkCaps::default());
    }

    /// A bad extension checksum is no extension (Linux drops the block), so
    /// the sink is taken for DVI and the mode still comes from the base block.
    #[test]
    fn an_extension_with_a_bad_checksum_is_dvi() {
        let mut e = wsd034::EDID;
        e[255] ^= 1;
        let (_, adv, c, _) = started(&e);
        assert_eq!((c.mode, c.source, c.caps), (wsd034::MODE, Source::Edid, SinkCaps::default()));
        assert_eq!(adv.get(BUS_MAIN, reg::HDMI_CFG) & 2, 0);
        assert_eq!(caps_of(&e), SinkCaps::default());
        assert_eq!(caps_of(&wsd034::EDID[..128]), SinkCaps::default());
        assert_eq!(caps_of(&wsd034::EDID), SinkCaps { is_hdmi: true, hdmi_infoframe: false });
    }

    /// A sink whose HDMI VSDB says HDMI_Video_present gets the HDMI vendor
    /// infoframe in SPARE1, as the state helper writes it.
    #[test]
    fn a_sink_that_takes_the_hdmi_vendor_infoframe_gets_it() {
        let e = panel_edid_with_vsi();
        let (_, adv, c, _) = started(&e);
        assert_eq!(c.caps, SinkCaps { is_hdmi: true, hdmi_infoframe: true });
        assert_eq!(adv.get(BUS_MAIN, reg::PACKET_ENABLE0), 0x80 | 0x40 | 0x01);
        let vsi: Vec<u8> = (0xc0..0xc8).map(|r| adv.get(BUS_PACKET, r)).collect();
        assert_eq!(vsi, adv7535::hdmi_vendor_infoframe_nxp());
        assert_eq!(vsi, [0x81, 1, 4, 0x6b, 0x03, 0x0c, 0x00, 0x00]);
    }

    /// 1080p60 (VIC 16) takes the same enable: its AVI frame carries the
    /// VIC's 16:9, Q limited (a CEA mode other than VIC 1), and NXP's PB2
    /// pre-write of 0x28 for a 16:9 raster.
    #[test]
    fn the_1080p_avi_frame_is_nxp_linuxs() {
        let mut e = edid_with(&FHD1080_60).to_vec();
        e[126] = 1;
        let sum = e[..127].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        e[127] = sum.wrapping_neg();
        e.extend_from_slice(&wsd034::EDID[128..]);
        let (_, adv, c, l) = started(&e);
        assert_eq!((c.mode, c.caps.is_hdmi), (FHD1080_60, true));
        assert!(l.contains(&Ev::I2c(BUS_MAIN, reg::AVI_PB2, 0x28)));
        let avi: Vec<u8> = (0..7).map(|i| adv.get(BUS_MAIN, 0x52 + i)).collect();
        assert_eq!(avi, [2, 13, 0x21, 0x12, 0x28, 0x04, 16]);
    }
}
