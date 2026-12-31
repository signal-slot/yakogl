// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The i.MX 8M Nano's display controller, the old eLCDIF (`fsl,imx8mn-lcdif`
//! over `fsl,imx6sx-lcdif`; Linux's `mxsfb` family), driven in DOTCLK mode
//! as the pixel source of the Samsung DSIM (yakogl board name imx8mn). It is
//! not the i.MX 8M Plus's LCDIFv3 (`ip::lcdifv3`): the registers differ. The
//! base address (0x32E0_0000), the pixel clock, the clock gates and
//! DISPLAY_BLK_CTRL bits 4 and 5 (`SFT_EN_LCDIF_PIXEL_CLK` / `_APB_CLK`) are
//! the caller's: the driver only touches registers of this block, and the
//! block's own clocks must already run before [`Elcdif::reset`].
//!
//! Sources. `N` is `docs/notes/imx8mn-display-path.md` section (a), written
//! from IMX8MNRM 13.3 (the manual itself was not read for this item). `L` is
//! Linux v6.12 `drivers/gpu/drm/mxsfb/mxsfb_regs.h` and `mxsfb_kms.c` (read
//! as reference only; no code is copied). `U` is U-Boot v2024.01
//! `arch/arm/include/asm/mach-imx/regs-lcdif.h`. Every field N names is used
//! as N gives it. Fields N leaves undefined and are taken from elsewhere:
//! - `CTRL1.UNDERFLOW_IRQ` bit 10, `OVERFLOW_IRQ` bit 11 and `BM_ERROR_IRQ`
//!   bit 25 (U:128-142): N names only `CUR_FRAME_DONE_IRQ`. They are the
//!   status [`Elcdif::status`] reads.
//! - `CTRL.DATA_FORMAT_24_BIT` (bit 1) is named in N but its meaning is not
//!   given; this driver does not set it (L does not either).
//! - `BM_ERROR_STAT` (0x190) is listed by N without fields: not used.
//! - The 8M Nano's `CTRL2` exists (N, 0x20; L `has_ctrl2` for the `V6`
//!   entry), so `OUTSTANDING_REQS` is set to 16 as L (`mxsfb_enable_controller`)
//!   and NXP's driver do.
//!
//! Rules this driver follows:
//! 1. Out of reset `CTRL` is 0xC000_0000: `SFTRST` (31) and `CLKGATE` (30)
//!    both set (N). [`Elcdif::reset`] clears `SFTRST` first, then `CLKGATE`,
//!    then `SFTRST` again and `CLKGATE` again, each time through the `_CLR`
//!    alias (+8) and polling the bit clear, as L (`mxsfb_reset_block`) does;
//!    then pulses `CTRL1.FIFO_CLEAR` (set through +4, then cleared through
//!    +8). Nothing else of the block is written before the reset is
//!    released: a write to a register of a block in reset is lost.
//!    A block that is already out of reset keeps running through that (after
//!    the video of NXP's U-Boot `CTRL` is out of reset with `RUN` set), and "you
//!    can't re-program the controller if it is still running" (L
//!    `mxsfb_reset_block`), so `reset` then stops it as rule 5 says, before the
//!    FIFO clear. If it does not stop in [`STOP_US`] (a scanout wedged in an
//!    underflow keeps `RUN`), the block is put through the manual's soft reset:
//!    set `SFTRST`, wait until the block sets `CLKGATE`, release both (N, RM
//!    13.3.2.6 p.2865).
//! 2. The polarity bits say how a signal leaves the block: 1 is active high
//!    (N, RM p.2880; L: `VDCTRL0_HSYNC_ACT_HIGH`). [`Polarity`] is therefore
//!    what the block it feeds wants on its input, which is not always the
//!    video mode's polarity at the sink: `soc::imx8mn::display` has the rule
//!    for the DSIM. `DOTCLK_POL` (bit 25) is [`Polarity::pxck_falling`].
//! 3. `VDCTRL0` carries `ENABLE_PRESENT`, both unit bits (`VSYNC_PERIOD_UNIT`
//!    21 and `VSYNC_PULSE_WIDTH_UNIT` 20, set to 1: count in lines, N) and
//!    the vsync width in lines (17:0). `VDCTRL1` is the frame in lines,
//!    `VDCTRL2` is hsync width (31:18) and the line in pixel clocks (17:0),
//!    `VDCTRL3` is `HORIZONTAL_WAIT_CNT` (27:16) = hsync + hback and
//!    `VERTICAL_WAIT_CNT` (15:0) = vsync + vback, `VDCTRL4` the active
//!    width (17:0). `TRANSFER_COUNT` is vactive:hactive.
//! 4. The block has no stride register: it reads `hactive * bytes` per line
//!    one line after another. [`Elcdif::set_framebuffer`] therefore refuses
//!    a stride that is not exactly that.
//! 5. Enable (N step 5, L `mxsfb_enable_controller`): `CTRL2.OUTSTANDING_REQS`
//!    16, `CTRL` set `DOTCLK_MODE`, `VDCTRL4.SYNC_SIGNALS_ON` (the sync
//!    signals first, then the DMA engine), `CTRL1.RECOVERY_ON_UNDERFLOW`,
//!    then `CTRL` set `RUN`. Disable (N step 6): clear `RUN`, clear
//!    `DOTCLK_MODE`, wait for `RUN` to read clear (the frame end), then clear
//!    `SYNC_SIGNALS_ON`.
//! 6. Flip: while the block runs, write `NEXT_BUF` alone; at the end of a frame
//!    `CUR_BUF` takes `NEXT_BUF` (N, RM 13.3.2.1.1 p.2851). L's
//!    `mxsfb_plane_primary_atomic_update` writes the same single register.
//!    [`Elcdif::flip_done`] therefore compares the two registers.
//!    `CUR_FRAME_DONE_IRQ` is not used for it: it is sticky, so one left from
//!    an earlier frame would answer for a flip that has not been taken.
//! 7. Byte orders in memory, lowest address first. A 32-bit pixel is read as
//!    a little-endian word whose low three bytes count (`BYTE_PACKING_FORMAT`
//!    0x7). `CTRL2.ODD_LINE_PATTERN` (18:16) and `EVEN_LINE_PATTERN` (14:12)
//!    give the order of the components on the bus: 0 is RGB, 5 is BGR (U,
//!    read in v2023.10).
//!    With 0 the block shows B, G, R, X ([`Format::Xrgb8888`]); with 5 in both
//!    it shows R, G, B, X ([`Format::Xbgr8888`]), which is a GL RGBA8888
//!    window as YakoGL writes it (the alpha byte is not read). NXP's
//!    `lcdif_set_pix_fmt` does this for `DRM_FORMAT_XBGR8888` (nxp-imx/linux-imx
//!    lf-6.18.20-2.0.0 drivers/gpu/imx/lcdif/lcdif-common.c:257-338); L offers
//!    no such format. The same function also takes X, B, G, R in memory
//!    (`RGBX8888`, by a shift of 8) and 16-bit formats; of those this driver
//!    has [`Format::Rgb565`] only. Neither the BGR pattern nor a flip has run on the
//!    board yet.

use crate::env::Env;
use crate::errno;
use crate::mmio::{field, get, Mmio};
use crate::ylog;

pub mod r {
    pub const CTRL: usize = 0x00;
    pub const CTRL1: usize = 0x10;
    pub const CTRL2: usize = 0x20;
    pub const TRANSFER_COUNT: usize = 0x30;
    pub const CUR_BUF: usize = 0x40;
    pub const NEXT_BUF: usize = 0x50;
    pub const VDCTRL0: usize = 0x70;
    pub const VDCTRL1: usize = 0x80;
    pub const VDCTRL2: usize = 0x90;
    pub const VDCTRL3: usize = 0xa0;
    pub const VDCTRL4: usize = 0xb0;
    /// The aliases of `CTRL`, `CTRL1`, `CTRL2` and `VDCTRL0`.
    pub const SET: usize = 4;
    pub const CLR: usize = 8;

    pub mod ctrl {
        pub const SFTRST: u32 = 1 << 31;
        pub const CLKGATE: u32 = 1 << 30;
        pub const BYPASS_COUNT: u32 = 1 << 19;
        pub const DOTCLK_MODE: u32 = 1 << 17;
        pub const LCD_DATABUS_WIDTH: u32 = 0x3 << 10;
        pub const WORD_LENGTH: u32 = 0x3 << 8;
        pub const MASTER: u32 = 1 << 5;
        pub const RUN: u32 = 1 << 0;
        /// `LCD_DATABUS_WIDTH` / `WORD_LENGTH` value: 24 bit.
        pub const W24: u32 = 3;
        /// `WORD_LENGTH` value: 16 bit.
        pub const WORD16: u32 = 0;
    }
    pub mod ctrl1 {
        pub const RECOVERY_ON_UNDERFLOW: u32 = 1 << 24;
        pub const FIFO_CLEAR: u32 = 1 << 21;
        pub const BYTE_PACKING_FORMAT: u32 = 0xf << 16;
        pub const CUR_FRAME_DONE_IRQ_EN: u32 = 1 << 13;
        pub const OVERFLOW_IRQ: u32 = 1 << 11;
        pub const UNDERFLOW_IRQ: u32 = 1 << 10;
        pub const CUR_FRAME_DONE_IRQ: u32 = 1 << 9;
        pub const BM_ERROR_IRQ: u32 = 1 << 25;
    }
    pub mod ctrl2 {
        pub const OUTSTANDING_REQS: u32 = 0x7 << 21;
        /// 16 outstanding requests.
        pub const REQS_16: u32 = 4;
        /// The component order on odd and on even lines (rule 7).
        pub const ODD_LINE_PATTERN: u32 = 0x7 << 16;
        pub const EVEN_LINE_PATTERN: u32 = 0x7 << 12;
        pub const PATTERN_RGB: u32 = 0;
        pub const PATTERN_BGR: u32 = 5;
    }
    pub mod transfer_count {
        pub const V_COUNT: u32 = 0xffff << 16;
        pub const H_COUNT: u32 = 0xffff;
    }
    pub mod vdctrl0 {
        pub const ENABLE_PRESENT: u32 = 1 << 28;
        pub const VSYNC_POL: u32 = 1 << 27;
        pub const HSYNC_POL: u32 = 1 << 26;
        pub const DOTCLK_POL: u32 = 1 << 25;
        pub const ENABLE_POL: u32 = 1 << 24;
        pub const VSYNC_PERIOD_UNIT: u32 = 1 << 21;
        pub const VSYNC_PULSE_WIDTH_UNIT: u32 = 1 << 20;
        pub const VSYNC_PULSE_WIDTH: u32 = 0x3_ffff;
    }
    pub mod vdctrl2 {
        pub const HSYNC_PULSE_WIDTH: u32 = 0x3fff << 18;
        pub const HSYNC_PERIOD: u32 = 0x3_ffff;
    }
    pub mod vdctrl3 {
        pub const HORIZONTAL_WAIT_CNT: u32 = 0xfff << 16;
        pub const VERTICAL_WAIT_CNT: u32 = 0xffff;
    }
    pub mod vdctrl4 {
        pub const SYNC_SIGNALS_ON: u32 = 1 << 18;
        pub const DOTCLK_H_VALID_DATA_CNT: u32 = 0x3_ffff;
    }
}

/// Polls of a clear bit, each 1 us apart (L: `RESET_TIMEOUT` 1000 us).
const POLLS: u32 = 1000;
/// How long `RUN` may take to clear once `DOTCLK_MODE` is off, us: more than a
/// whole frame at 24 Hz (41.7 ms). L and NXP's driver give 1000 us and go on
/// with a warning; [`Elcdif::reset`] must know that the block has stopped.
pub const STOP_US: u32 = 50_000;

/// The polarities of the block's output signals: `true` is active low
/// (rule 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Polarity {
    pub hsync_low: bool,
    pub vsync_low: bool,
    pub de_low: bool,
    /// `DOTCLK_POL`: the panel samples on the falling edge.
    pub pxck_falling: bool,
}

/// A video mode, in pixel clocks and lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// The pixel clock the caller sets; not a register of this block, kept
    /// so the mode is whole (the driver only checks it is not zero).
    pub pixel_clock_hz: u32,
    pub h_active: u32,
    pub h_front: u32,
    pub h_sync: u32,
    pub h_back: u32,
    pub v_active: u32,
    pub v_front: u32,
    pub v_sync: u32,
    pub v_back: u32,
    pub pol: Polarity,
}

impl Timing {
    pub const fn h_total(&self) -> u32 {
        self.h_active + self.h_front + self.h_sync + self.h_back
    }
    pub const fn v_total(&self) -> u32 {
        self.v_active + self.v_front + self.v_sync + self.v_back
    }
}

/// The pixel format in memory (rule 7 has the byte orders).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 32 bit per pixel, one pixel per word, the top byte unused: the block
    /// reads four bytes and uses three (`BYTE_PACKING_FORMAT` 0x7). Bytes B,
    /// G, R, X.
    Xrgb8888,
    /// As `Xrgb8888` with red and blue exchanged by the line patterns: bytes
    /// R, G, B, X, a GL RGBA8888 window.
    Xbgr8888,
    /// 16 bit per pixel (`WORD_LENGTH` 16 bit, `BYTE_PACKING_FORMAT` 0xF).
    Rgb565,
}

impl Format {
    pub const fn bytes(self) -> u32 {
        match self {
            Format::Xrgb8888 | Format::Xbgr8888 => 4,
            Format::Rgb565 => 2,
        }
    }

    /// `CTRL2`'s line patterns (rule 7).
    const fn line_patterns(self) -> u32 {
        let p = match self {
            Format::Xbgr8888 => r::ctrl2::PATTERN_BGR,
            Format::Xrgb8888 | Format::Rgb565 => r::ctrl2::PATTERN_RGB,
        };
        field(r::ctrl2::ODD_LINE_PATTERN, p) | field(r::ctrl2::EVEN_LINE_PATTERN, p)
    }
}

/// What [`Elcdif::status`] reads of `CTRL1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub running: bool,
    pub underflow: bool,
    pub overflow: bool,
    pub bus_error: bool,
    pub frame_done: bool,
}

pub struct Elcdif<'a, M: Mmio, E: Env> {
    mmio: &'a M,
    env: &'a E,
    base: usize,
    h_active: u32,
    v_active: u32,
    format: Format,
    configured: bool,
}

impl<'a, M: Mmio, E: Env> Elcdif<'a, M, E> {
    pub fn new(mmio: &'a M, env: &'a E, base: usize) -> Self {
        Elcdif { mmio, env, base, h_active: 0, v_active: 0, format: Format::Xrgb8888, configured: false }
    }

    fn rd(&self, off: usize) -> u32 {
        self.mmio.read32(self.base + off)
    }
    fn wr(&self, off: usize, v: u32) {
        self.mmio.write32(self.base + off, v)
    }

    /// Wait until `CTRL & mask` is `want`, `limit_us` at the most.
    fn poll(&self, mask: u32, want: u32, limit_us: u32) -> Result<(), i32> {
        for _ in 0..limit_us {
            if self.rd(r::CTRL) & mask == want {
                return Ok(());
            }
            self.env.busy_wait_us(1);
        }
        Err(-errno::ETIMEDOUT)
    }

    /// Clear `mask` of `CTRL` through the alias and wait for the block to
    /// show it clear.
    fn clear_poll(&self, mask: u32) -> Result<(), i32> {
        self.wr(r::CTRL + r::CLR, mask);
        self.poll(mask, 0, POLLS)
    }

    /// `SFTRST` and `CLKGATE` out (rule 1).
    fn release(&self) -> Result<(), i32> {
        self.clear_poll(r::ctrl::SFTRST)?;
        self.wr(r::CTRL + r::CLR, r::ctrl::CLKGATE);
        self.clear_poll(r::ctrl::SFTRST)?;
        self.clear_poll(r::ctrl::CLKGATE)
    }

    /// Release the block from reset and gate, and stop it if it runs (rule 1).
    /// The block's clocks must run. Leaves the block idle, not configured.
    pub fn reset(&mut self) -> Result<(), i32> {
        self.configured = false;
        self.release()?;
        if self.rd(r::CTRL) & r::ctrl::RUN != 0 {
            ylog!(self.env, Inf, "elcdif: running at entry, stopping it");
            if self.disable().is_err() {
                ylog!(self.env, Wrn, "elcdif: RUN still set after {} us, soft reset", STOP_US);
                self.wr(r::CTRL + r::SET, r::ctrl::SFTRST);
                self.poll(r::ctrl::CLKGATE, r::ctrl::CLKGATE, POLLS)?;
                self.release()?;
                self.poll(r::ctrl::RUN, 0, 1)?;
            }
        }
        self.wr(r::CTRL1 + r::SET, r::ctrl1::FIFO_CLEAR);
        let _ = self.rd(r::CTRL1);
        self.wr(r::CTRL1 + r::CLR, r::ctrl1::FIFO_CLEAR);
        let _ = self.rd(r::CTRL1);
        Ok(())
    }

    /// Program the mode (rule 3), the bus (24 bit) and master mode, with
    /// the pixel format `format`. The block must be out of reset and not
    /// running. Writes `CTRL` and `CTRL1` whole, keeping only
    /// `CUR_FRAME_DONE_IRQ` and its enable in `CTRL1`, as L does.
    pub fn configure(&mut self, t: &Timing, format: Format) -> Result<(), i32> {
        if self.rd(r::CTRL) & (r::ctrl::SFTRST | r::ctrl::CLKGATE | r::ctrl::RUN) != 0 {
            return Err(-errno::EBUSY);
        }
        let hs = t.h_sync;
        let vs = t.v_sync;
        let h_wait = hs + t.h_back;
        let v_wait = vs + t.v_back;
        if t.pixel_clock_hz == 0
            || t.h_active == 0
            || t.v_active == 0
            || t.h_active > 0xffff
            || t.v_active > 0xffff
            || t.h_total() > r::vdctrl2::HSYNC_PERIOD
            || hs > 0x3fff
            || vs > r::vdctrl0::VSYNC_PULSE_WIDTH
            || h_wait > 0xfff
            || v_wait > 0xffff
            || t.v_total() > 0x3_ffff
        {
            return Err(-errno::EINVAL);
        }
        self.set_format(format);
        self.wr(
            r::TRANSFER_COUNT,
            field(r::transfer_count::V_COUNT, t.v_active) | field(r::transfer_count::H_COUNT, t.h_active),
        );
        let v0 = r::vdctrl0::ENABLE_PRESENT
            | r::vdctrl0::VSYNC_PERIOD_UNIT
            | r::vdctrl0::VSYNC_PULSE_WIDTH_UNIT
            | field(r::vdctrl0::VSYNC_PULSE_WIDTH, vs)
            | if t.pol.hsync_low { 0 } else { r::vdctrl0::HSYNC_POL }
            | if t.pol.vsync_low { 0 } else { r::vdctrl0::VSYNC_POL }
            | if t.pol.de_low { 0 } else { r::vdctrl0::ENABLE_POL }
            | if t.pol.pxck_falling { r::vdctrl0::DOTCLK_POL } else { 0 };
        self.wr(r::VDCTRL0, v0);
        self.wr(r::VDCTRL1, t.v_total());
        self.wr(r::VDCTRL2, field(r::vdctrl2::HSYNC_PULSE_WIDTH, hs) | field(r::vdctrl2::HSYNC_PERIOD, t.h_total()));
        self.wr(
            r::VDCTRL3,
            field(r::vdctrl3::HORIZONTAL_WAIT_CNT, h_wait) | field(r::vdctrl3::VERTICAL_WAIT_CNT, v_wait),
        );
        self.wr(r::VDCTRL4, field(r::vdctrl4::DOTCLK_H_VALID_DATA_CNT, t.h_active));
        self.h_active = t.h_active;
        self.v_active = t.v_active;
        self.configured = true;
        Ok(())
    }

    /// `CTRL` and `CTRL1` for a format (L `mxsfb_set_formats`, bus 24 bit).
    /// Its `CTRL2` line patterns are [`Elcdif::enable`]'s.
    fn set_format(&mut self, f: Format) {
        let (word, pack) = match f {
            Format::Xrgb8888 | Format::Xbgr8888 => (r::ctrl::W24, 0x7),
            Format::Rgb565 => (r::ctrl::WORD16, 0xf),
        };
        let keep = self.rd(r::CTRL1) & (r::ctrl1::CUR_FRAME_DONE_IRQ_EN | r::ctrl1::CUR_FRAME_DONE_IRQ);
        self.wr(r::CTRL1, keep | field(r::ctrl1::BYTE_PACKING_FORMAT, pack));
        self.wr(
            r::CTRL,
            r::ctrl::BYPASS_COUNT
                | r::ctrl::MASTER
                | field(r::ctrl::WORD_LENGTH, word)
                | field(r::ctrl::LCD_DATABUS_WIDTH, r::ctrl::W24),
        );
        self.format = f;
    }

    /// Point the scanout at `phys` (it must fit 32 bits and be 4-byte
    /// aligned). `stride` must be `hactive * bytes per pixel` (rule 4). While
    /// the block runs only the address of the same format may change, which is
    /// [`Elcdif::flip`]. Before the first run `CUR_BUF` is set too, as L does.
    pub fn set_framebuffer(&mut self, phys: u64, stride: u32, format: Format) -> Result<(), i32> {
        if !self.configured {
            return Err(-errno::EINVAL);
        }
        if phys > u64::from(u32::MAX) || phys & 3 != 0 || stride != self.h_active * format.bytes() {
            return Err(-errno::EINVAL);
        }
        let running = self.rd(r::CTRL) & r::ctrl::RUN != 0;
        if running {
            if format != self.format {
                return Err(-errno::EBUSY);
            }
            return self.flip(phys);
        }
        if format != self.format {
            self.set_format(format);
        }
        self.wr(r::CUR_BUF, phys as u32);
        self.wr(r::NEXT_BUF, phys as u32);
        Ok(())
    }

    /// Scan out `phys` from the next frame boundary on (rule 6): writes
    /// `NEXT_BUF` and nothing else, and does not wait. The buffer has the size
    /// and format the block was started with, and is already written and clean
    /// in memory. Unlike [`Elcdif::set_framebuffer`] it needs no
    /// [`Elcdif::configure`] on this value, so it serves a caller that holds
    /// only the mapping. `-EINVAL` for an address the block cannot take,
    /// `-ENODEV` when it does not run (no frame boundary would come).
    pub fn flip(&self, phys: u64) -> Result<(), i32> {
        if phys > u64::from(u32::MAX) || phys & 3 != 0 {
            return Err(-errno::EINVAL);
        }
        self.must_run()?;
        self.wr(r::NEXT_BUF, phys as u32);
        Ok(())
    }

    /// True once the block has taken the last flip's buffer (rule 6): it scans
    /// that one, and the one before is free. `-ENODEV` when the block does not
    /// run, so that a caller does not wait for a frame that never ends.
    pub fn flip_done(&self) -> Result<bool, i32> {
        self.must_run()?;
        Ok(self.rd(r::CUR_BUF) == self.rd(r::NEXT_BUF))
    }

    fn must_run(&self) -> Result<(), i32> {
        if self.rd(r::CTRL) & r::ctrl::RUN == 0 {
            return Err(-errno::ENODEV);
        }
        Ok(())
    }

    /// Start the scanout (rule 5), with the format's line patterns (rule 7;
    /// written for RGB too, as an earlier owner may have left others).
    pub fn enable(&mut self) -> Result<(), i32> {
        if !self.configured {
            return Err(-errno::EINVAL);
        }
        let fields = r::ctrl2::OUTSTANDING_REQS | r::ctrl2::ODD_LINE_PATTERN | r::ctrl2::EVEN_LINE_PATTERN;
        let c2 = self.rd(r::CTRL2) & !fields;
        self.wr(r::CTRL2, c2 | field(r::ctrl2::OUTSTANDING_REQS, r::ctrl2::REQS_16) | self.format.line_patterns());
        self.wr(r::CTRL + r::SET, r::ctrl::DOTCLK_MODE);
        let v4 = self.rd(r::VDCTRL4);
        self.wr(r::VDCTRL4, v4 | r::vdctrl4::SYNC_SIGNALS_ON);
        let c1 = self.rd(r::CTRL1);
        self.wr(r::CTRL1, c1 | r::ctrl1::RECOVERY_ON_UNDERFLOW);
        self.wr(r::CTRL + r::SET, r::ctrl::RUN);
        Ok(())
    }

    /// Stop the scanout (rule 5): clear `RUN` (the block stops at the end of
    /// the frame it scans out), then `DOTCLK_MODE`, as NXP's driver does (N
    /// step 6). A block found running keeps `RUN` set with `DOTCLK_MODE`
    /// cleared alone; it takes the stop request from `RUN`. The sync signals
    /// are switched off even when `RUN` does not clear in time (then
    /// `-ETIMEDOUT`).
    pub fn disable(&mut self) -> Result<(), i32> {
        self.wr(r::CTRL + r::CLR, r::ctrl::RUN);
        self.wr(r::CTRL + r::CLR, r::ctrl::DOTCLK_MODE);
        let res = self.poll(r::ctrl::RUN, 0, STOP_US);
        let v4 = self.rd(r::VDCTRL4);
        self.wr(r::VDCTRL4, v4 & !r::vdctrl4::SYNC_SIGNALS_ON);
        res
    }

    /// `RUN` and the error bits of `CTRL1`.
    pub fn status(&self) -> Status {
        let c1 = self.rd(r::CTRL1);
        Status {
            running: self.rd(r::CTRL) & r::ctrl::RUN != 0,
            underflow: c1 & r::ctrl1::UNDERFLOW_IRQ != 0,
            overflow: c1 & r::ctrl1::OVERFLOW_IRQ != 0,
            bus_error: c1 & r::ctrl1::BM_ERROR_IRQ != 0,
            frame_done: c1 & r::ctrl1::CUR_FRAME_DONE_IRQ != 0,
        }
    }

    /// Clear the underflow, overflow, bus error and frame-done flags
    /// (write 1 to the `_CLR` alias).
    pub fn clear_status(&self) {
        self.wr(
            r::CTRL1 + r::CLR,
            r::ctrl1::UNDERFLOW_IRQ | r::ctrl1::OVERFLOW_IRQ | r::ctrl1::BM_ERROR_IRQ | r::ctrl1::CUR_FRAME_DONE_IRQ,
        );
    }

    /// The vertical and horizontal size `TRANSFER_COUNT` holds.
    pub fn transfer_count(&self) -> (u32, u32) {
        let v = self.rd(r::TRANSFER_COUNT);
        (get(r::transfer_count::H_COUNT, v), get(r::transfer_count::V_COUNT, v))
    }
}

#[cfg(test)]
mod tests;
