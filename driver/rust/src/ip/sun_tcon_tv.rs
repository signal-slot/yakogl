// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Allwinner's TV timing controller (TCON TV) and the TCON TOP that routes a
//! mixer to it and it to the HDMI controller, as the H616 and H618 have them.
//!
//! Registers from the Allwinner H616 User Manual 1.0, section 7.1.6 ("UM"),
//! by its names. The TCON TOP has no chapter there. The order and the values
//! are facts from Linux v6.18, drivers/gpu/drm/sun4i/ (GPL-2.0+: facts and
//! file:line only): `sun4i_tcon.c` (`sun4i_tcon1_mode_set`, :606-712),
//! `sun8i_tcon_top.c`, and Armbian's patch `0038` "Add H616 TCON TV support".

use crate::mmio::Mmio;
use crate::video::VideoMode;

/// The TCON TV's registers.
pub mod tv {
    pub const GCTL: usize = 0x00;
    pub const GINT0: usize = 0x04;
    pub const GINT1: usize = 0x08;
    pub const SRC_CTL: usize = 0x40;
    pub const IO_POL: usize = 0x88;
    pub const IO_TRI: usize = 0x8c;
    pub const CTL: usize = 0x90;
    pub const BASIC0: usize = 0x94;
    pub const BASIC1: usize = 0x98;
    pub const BASIC2: usize = 0x9c;
    pub const BASIC3: usize = 0xa0;
    pub const BASIC4: usize = 0xa4;
    pub const BASIC5: usize = 0xa8;
    /// `TV_DEBUG_REG`: bit 30 the FIFO's underflow status, bits 11:0 the line
    /// being scanned.
    pub const DEBUG: usize = 0xfc;

    /// GINT0, `TV_VB_INT_FLAG`: "assert during vertical no-display period
    /// every frame", cleared by writing 0 (UM 7.1.6.2). It is set with the
    /// interrupts disabled too: the golden dumps read it so.
    pub const VB_FLAG: u32 = 1 << 14;

    pub const ENABLE: u32 = 1 << 31;
    /// GCTL: the output pins to channel 1, and to the HDMI (0038).
    pub const IOMAP_TCON1: u32 = 1 << 0;
    pub const PAD_SEL: u32 = 1 << 1;
    pub const HSYNC_POSITIVE: u32 = 1 << 25;
    pub const VSYNC_POSITIVE: u32 = 1 << 24;
    pub const UNDERFLOW: u32 = 1 << 30;
    pub const LINE_MASK: u32 = 0xfff;
}

/// The TCON TOP's registers (sun8i_tcon_top.h).
pub mod top {
    pub const SETUP: usize = 0x00;
    pub const PORT_SEL: usize = 0x1c;
    pub const GATE_SRC: usize = 0x20;
    /// Mixer 0 to TCON TV0.
    pub const DE0_TO_TV0: u32 = 2;
    /// TV0's clock gate; the HDMI's source TV0.
    pub const TV0_GATE: u32 = 1 << 20;
    pub const HDMI_SRC_TV0: u32 = 1 << 28;
}

/// What the TCON sends (UM 7.1.6.4, `TV_SRC_SEL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Source {
    De = 0,
    ColorCheck = 1,
    Grayscale = 2,
    BlackByWhite = 3,
    Gridding = 7,
}

impl Source {
    pub fn from_raw(v: u32) -> Option<Source> {
        use Source::*;
        [De, ColorCheck, Grayscale, BlackByWhite, Gridding].into_iter().find(|s| *s as u32 == v)
    }
}

/// The TCON TOP routing mixer 0 through TV0 to the HDMI. The two routing
/// words are cleared first: "at least on H6, some registers have some bits set
/// by default" (sun8i_tcon_top.c:178-183).
pub fn route(m: &impl Mmio, base: usize) {
    m.write32(base + top::PORT_SEL, 0);
    m.write32(base + top::GATE_SRC, 0);
    m.write32(base + top::PORT_SEL, top::DE0_TO_TV0);
    m.write32(base + top::GATE_SRC, top::HDMI_SRC_TV0);
    m.write32(base + top::GATE_SRC, top::HDMI_SRC_TV0 | top::TV0_GATE);
}

/// TV0's clock gate closed.
pub fn route_off(m: &impl Mmio, base: usize) {
    m.write32(base + top::GATE_SRC, 0);
}

/// `TV_CTL_REG`'s start delay in lines: 2 less than the blanking, at most 30
/// (`sun4i_tcon_get_clk_delay`, sun4i_tcon.c:276-292).
fn start_delay(mode: &VideoMode) -> u32 {
    (mode.vblank() - 2).min(30)
}

/// The six timing words BASIC0 to BASIC5. The "back porch" of the manual is
/// the back porch and the sync; the vertical total counts half lines
/// (sun4i_tcon.c:636-677).
pub fn timing(mode: &VideoMode) -> [u32; 6] {
    let xy = (mode.hactive - 1) << 16 | (mode.vactive - 1);
    [
        xy,
        xy,
        xy,
        (mode.htotal() - 1) << 16 | (mode.hback + mode.hsync - 1),
        (mode.vtotal() * 2) << 16 | (mode.vback + mode.vsync - 1),
        (mode.hsync - 1) << 16 | (mode.vsync - 1),
    ]
}

/// TV0 set up for `mode` with `source` and running. Its interrupts stay off;
/// its pins stay tristate (`TV_IO_TRI_REG` all ones: the HDMI takes the pixels
/// inside the chip, as it does under Linux; the manual's step 4 "writing 0 to
/// the register open output" is for the LCD pins).
pub fn start(m: &impl Mmio, base: usize, mode: &VideoMode, source: Source) {
    // off, no interrupt, pins tristate (sun4i_tcon.c:856-864)
    m.write32(base + tv::GCTL, 0);
    m.write32(base + tv::GINT0, 0);
    m.write32(base + tv::GINT1, 0);
    m.write32(base + tv::IO_TRI, u32::MAX);
    m.write32(base + tv::CTL, start_delay(mode) << 4);
    for (i, v) in timing(mode).into_iter().enumerate() {
        m.write32(base + tv::BASIC0 + 4 * i, v);
    }
    let pol =
        if mode.hsync_high { tv::HSYNC_POSITIVE } else { 0 } | if mode.vsync_high { tv::VSYNC_POSITIVE } else { 0 };
    m.write32(base + tv::IO_POL, pol);
    m.write32(base + tv::SRC_CTL, source as u32);
    m.write32(base + tv::GCTL, tv::IOMAP_TCON1 | tv::PAD_SEL);
    m.modify32(base + tv::GCTL, tv::ENABLE, tv::ENABLE);
    m.modify32(base + tv::CTL, tv::ENABLE, tv::ENABLE);
}

/// The vertical blanking's flag taken back, its interrupt left disabled. It is
/// set again when the next blanking begins.
pub fn vblank_clear(m: &impl Mmio, base: usize) {
    m.write32(base + tv::GINT0, 0);
}

/// Whether a vertical blanking has begun since [`vblank_clear`].
pub fn vblank_begun(m: &impl Mmio, base: usize) -> bool {
    m.read32(base + tv::GINT0) & tv::VB_FLAG != 0
}

/// The line being scanned, blanking lines included.
pub fn line(m: &impl Mmio, base: usize) -> u32 {
    m.read32(base + tv::DEBUG) & tv::LINE_MASK
}

/// TV0 stopped: the channel, then the controller.
pub fn stop(m: &impl Mmio, base: usize) {
    m.modify32(base + tv::CTL, tv::ENABLE, 0);
    m.modify32(base + tv::GCTL, tv::ENABLE, 0);
}

/// What [`watch`] saw of the scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// The debug register as read last.
    pub raw: u32,
    /// The highest line read.
    pub max_line: u32,
    /// How often the line counter fell back: frames begun.
    pub frames: u32,
    /// Samples taken, and those with the underflow bit set.
    pub samples: u32,
    pub underflow: u32,
}

/// `samples` readings of the debug register, `gap_us` apart. A moving line
/// counter is the proof that the pixel clock runs and the TCON counts. The
/// underflow bit is a count and not a verdict: under Linux it reads set in a
/// picture that is right.
pub fn watch(m: &impl Mmio, base: usize, samples: u32, gap_us: u32, delay_us: &mut impl FnMut(u32)) -> Scan {
    let mut s = Scan { samples, ..Scan::default() };
    let mut last = 0;
    for _ in 0..samples {
        s.raw = m.read32(base + tv::DEBUG);
        let line = s.raw & tv::LINE_MASK;
        s.max_line = s.max_line.max(line);
        s.frames += u32::from(line < last);
        s.underflow += u32::from(s.raw & tv::UNDERFLOW != 0);
        last = line;
        delay_us(gap_us);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::{FHD1080_60, HD720_60};

    #[test]
    fn the_timing_words_are_the_golden_dump_s() {
        assert_eq!(timing(&HD720_60), [0x04ff_02cf, 0x04ff_02cf, 0x04ff_02cf, 0x0671_0103, 0x05dc_0018, 0x0027_0004]);
        assert_eq!(timing(&FHD1080_60), [0x077f_0437, 0x077f_0437, 0x077f_0437, 0x0897_00bf, 0x08ca_0028, 0x002b_0004]);
        assert_eq!((start_delay(&HD720_60), start_delay(&FHD1080_60)), (28, 30));
    }

    /// The third dump, a mode the chain does not run: 3840x2160 at 30 Hz,
    /// CTA-861 VIC 95 (297 MHz, H 176 88 296, V 8 10 72).
    #[test]
    fn the_formulas_hold_for_the_2160p_dump() {
        let mode = VideoMode {
            pixel_clock_hz: 297_000_000,
            hactive: 3840,
            hfront: 176,
            hsync: 88,
            hback: 296,
            vactive: 2160,
            vfront: 8,
            vsync: 10,
            vback: 72,
            ..HD720_60
        };
        let dump = include_str!("../../../docs/orangepi-zero2w-display-dump-linux-3840x2160.txt");
        let words = crate::soc::h618_display_golden::words(dump, 0x0651_5088);
        assert_eq!(words[2], 1 << 31 | start_delay(&mode) << 4);
        assert_eq!(words[3..], timing(&mode));
    }

    #[test]
    fn a_source_has_the_manual_s_number() {
        assert_eq!(Source::from_raw(7), Some(Source::Gridding));
        assert_eq!(Source::from_raw(4), None);
    }
}
