// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The H618's HDMI picture from cold and back to off: the display engine
//! (ip::sun_de33), the timing controller (ip::sun_tcon_tv) and the HDMI
//! controller with its PHY (ip::dw_hdmi_gen2), in numbered [`stage`]s. A run
//! can stop after any of them (`stop_after`), and one that stops anywhere is
//! undone by [`off`].
//!
//! Every address is the block's physical one: the image maps the pages where
//! they are. Every access goes through [`Guard`], so a closed block is never
//! touched; what a stage was refused stops the run there.
//!
//! The order, the waits and how the values were checked are in
//! docs/notes/orange-pi-zero-2w-hdmi.md.

use crate::errno::{EAGAIN, ECANCELED, EINVAL, EIO, ENODEV};
use crate::ip::sun_tcon_tv::{Scan, Source};
use crate::ip::{dw_hdmi_gen2 as hdmi, dw_hdmi_tx as dw, sun_de33 as de, sun_tcon_tv as tcon};
use crate::mmio::Mmio;
use crate::soc::h618::CCU_BASE;
use crate::soc::h618_display::{
    self as soc, ccu, pixel_clock_word, Block, Guard, DE_BLEND, DE_CLK, DE_TOP, DE_UI6, DE_UI7, DE_VI0, DUMP, HDMI,
    PRIMARY, SRAM_C, TCON_TOP, TCON_TV0,
};
use crate::video::VideoMode;
use core::fmt::{self, Write};

/// The stages of [`bring_up`], in order.
pub mod stage {
    /// The CCU's words and which blocks are open; anything open is turned
    /// off first.
    pub const CENSUS: u32 = 1;
    pub const PLL: u32 = 2;
    pub const CLOCKS: u32 = 3;
    pub const SRAM: u32 = 4;
    /// Mixer 0 running its background, no layer.
    pub const DE: u32 = 5;
    pub const TCON_TOP: u32 = 6;
    pub const TCON: u32 = 7;
    pub const PHY_WRAPPER: u32 = 8;
    /// The HDMI controller's identity: its first access.
    pub const CTRL_ID: u32 = 9;
    pub const COMPOSER: u32 = 10;
    pub const PHY: u32 = 11;
    pub const VIDEO: u32 = 12;
    /// The layer: the first memory the display engine reads.
    pub const LAYER: u32 = 13;
    /// The scan counted and the PHY's lock read again.
    pub const CHECK: u32 = 14;
    pub const LAST: u32 = CHECK;

    /// What a stage is about to touch, for the log.
    pub const NAMES: [&str; LAST as usize] = [
        "census: the CCU",
        "PLL_VIDEO0, PLL_DE",
        "clocks, resets, bus gates in the CCU",
        "SRAM C's owner in SYSCFG",
        "DE33 0x01008000, 0x01281000",
        "TCON TOP 0x06510000",
        "TCON TV0 0x06515000",
        "HDMI PHY wrapper 0x06010000",
        "HDMI controller 0x06000000",
        "frame composer",
        "HDMI PHY over its I2C",
        "video path, AVI, converter",
        "DE33 layer 0x011c1000: memory reads begin",
        "the scan and the PHY's lock",
    ];
}

/// What is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Timing and link only: the display engine stays closed and the TCON
    /// sends what an absent one gives it.
    Link,
    /// The TCON's own pattern; the display engine stays closed.
    Pattern(Source),
    /// A framebuffer of the mode's size, XRGB8888, lines `hactive` x 4 bytes
    /// apart, at this physical address.
    Layer(u32),
    /// A surface of its own size and place, on a background of one colour
    /// (0xRRGGBB).
    Window(de::Surface, u32),
    /// The display engine's background of one colour and no layer yet: the
    /// first [`flip`] adds it, so no memory is read before a picture is in it.
    Background(u32),
}

impl Show {
    /// What the display engine reads for `mode`, and the colour around it.
    fn surface(&self, mode: &VideoMode) -> Option<(de::Surface, u32)> {
        let (w, h) = (mode.hactive, mode.vactive);
        match *self {
            Show::Link | Show::Pattern(_) | Show::Background(_) => None,
            Show::Layer(pa) => {
                Some((de::Surface { pa, pitch: 4 * w, w, h, x: 0, y: 0, format: de::Format::Xrgb8888 }, 0))
            }
            Show::Window(s, background) => Some((s, background)),
        }
    }

    /// The display engine's colour; `None`: it stays closed.
    fn background(&self) -> Option<u32> {
        match *self {
            Show::Link | Show::Pattern(_) => None,
            Show::Layer(_) => Some(0),
            Show::Window(_, background) | Show::Background(background) => Some(background),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub mode: VideoMode,
    pub show: Show,
    /// The last stage run; [`stage::LAST`] for all.
    pub stop_after: u32,
}

/// The image around the chain.
pub trait Host {
    /// Record that `stage` is about to run.
    fn stage(&mut self, stage: u32);
    /// Print one line.
    fn line(&mut self, line: &str);
    fn delay_us(&mut self, us: u32);
}

/// Where [`bring_up`] stopped; `-ECANCELED`: where it was asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed {
    pub stage: u32,
    pub errno: i32,
}

/// What [`bring_up`] saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// A block was open at the start.
    pub was_hot: bool,
    /// `design_id`, `revision_id`, `product_id0`, `product_id1`, `CONFIG2_ID`.
    pub ids: [u8; 5],
    pub phy: hdmi::PhyInit,
    pub scan: Scan,
    /// `phy_stat0` as [`dw::status`] decodes it.
    pub hpd: bool,
    pub rx_sense: u32,
    pub phy_lock: bool,
}

/// `design_id` of the 2.12a controller the H616 has, from the golden dump.
pub const DESIGN_ID: u8 = 0x21;

/// The longest line: a dump row of 20 words.
const LINE_MAX: usize = 320;

struct Line {
    b: [u8; LINE_MAX],
    n: usize,
}

impl Line {
    const fn new() -> Line {
        Line { b: [0; LINE_MAX], n: 0 }
    }
    fn text(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n]).unwrap_or("(not text)")
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let n = s.len().min(LINE_MAX - self.n);
        self.b[self.n..self.n + n].copy_from_slice(&s.as_bytes()[..n]);
        self.n += n;
        if n == s.len() {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}

macro_rules! say {
    ($h:expr, $($a:tt)*) => {{
        let mut l = Line::new();
        // a line cut at the buffer's end is printed as far as it goes
        let _ = write!(l, $($a)*);
        $h.line(l.text());
    }};
}

const BLOCKS: [Block; 5] = [Block::DeClk, Block::De, Block::TconTop, Block::TconTv0, Block::Hdmi];

/// `stage` recorded, then printed: both before its first access.
fn begin(h: &mut impl Host, stage: u32) {
    h.stage(stage);
    say!(h, "stage {stage}: {}", stage::NAMES[stage as usize - 1]);
}

/// Read only: which blocks are open. Whether any is.
pub fn census(m: &Guard<impl Mmio>, h: &mut impl Host) -> bool {
    let open = BLOCKS.map(|b| m.open(b));
    let [de_clk, de, top, tv, hdmi] = open.map(u32::from);
    say!(h, "open: DE clocks {de_clk}, DE mixer 0 {de}, TCON TOP {top}, TCON TV0 {tv}, HDMI {hdmi}");
    open.contains(&true)
}

/// Every register of [`DUMP`] whose block is open, in the golden dumps'
/// format. Read only.
pub fn dump(m: &Guard<impl Mmio>, h: &mut impl Host) {
    for (addr, n, width, name) in DUMP {
        if !soc::block_of(addr).is_some_and(|b| m.open(b)) {
            continue;
        }
        let mut l = Line::new();
        let _ = write!(l, "{addr:#010x} {width} {name}");
        for i in 0..n {
            let a = addr + i * width;
            let _ = if width == 1 { write!(l, " {:02x}", m.read8(a)) } else { write!(l, " {:08x}", m.read32(a)) };
        }
        h.line(l.text());
    }
}

/// The chain from whatever `go` left to a picture. On an error what was
/// started stays as it is, for the dump; [`off`] undoes it.
pub fn bring_up(m: &Guard<impl Mmio>, cfg: &Config, h: &mut impl Host) -> Result<Report, Failed> {
    let mut r = Report::default();
    let mode = &cfg.mode;
    let at = |stage: u32| move |errno: i32| Failed { stage, errno };
    let Some(pixel) = pixel_clock_word(mode.pixel_clock_hz) else { return Err(at(stage::CENSUS)(-EINVAL)) };
    if mode.check().is_err() || hdmi::phy_regs(mode.pixel_clock_hz).is_none() {
        return Err(at(stage::CENSUS)(-EINVAL));
    }
    let (surface, background) = (cfg.show.surface(mode), cfg.show.background());
    if surface.is_some_and(|(s, _)| !s.fits(mode.hactive, mode.vactive)) || background.is_some_and(|bg| bg >> 24 != 0) {
        return Err(at(stage::CENSUS)(-EINVAL));
    }
    let with_de = background.is_some();
    m.refused();
    // the end of a stage: was it refused anything, and is it the last one
    let done = |stage: u32, h: &mut dyn FnMut(&str)| {
        if let Some(a) = m.refused() {
            let mut l = Line::new();
            let _ = write!(l, "stage {stage}: {a:#010x} is behind a closed gate, not accessed");
            h(l.text());
            return Err(Failed { stage, errno: -EIO });
        }
        if stage == cfg.stop_after {
            return Err(Failed { stage, errno: -ECANCELED });
        }
        Ok(())
    };
    macro_rules! end {
        ($s:expr) => {
            done($s, &mut |l| h.line(l))?
        };
    }

    begin(h, stage::CENSUS);
    r.was_hot = census(m, h);
    if r.was_hot {
        say!(h, "a display block is open at the start: off first");
        off(m, h);
    }
    end!(stage::CENSUS);

    begin(h, stage::PLL);
    let lock = soc::plls_on(m, with_de, &mut |us| h.delay_us(us)).map_err(at(stage::PLL))?;
    say!(h, "PLL_VIDEO0 locked in {} us, PLL_DE in {} us", lock[0], lock[1]);
    end!(stage::PLL);

    begin(h, stage::CLOCKS);
    if with_de {
        soc::de_clock_on(m, &mut |us| h.delay_us(us));
    }
    soc::output_clocks_on(m, pixel, &mut |us| h.delay_us(us));
    let missing = BLOCKS.iter().find(|&&b| b != Block::De && (with_de || b != Block::DeClk) && !m.open(b));
    if let Some(b) = missing {
        say!(h, "{b:?} did not open");
        return Err(at(stage::CLOCKS)(-EIO));
    }
    end!(stage::CLOCKS);

    if let Some(background) = background {
        begin(h, stage::SRAM);
        let before = soc::sram_to_de(m);
        say!(h, "SRAM C word {before:#010x} -> {:#010x}", m.read32(SRAM_C));
        end!(stage::SRAM);

        begin(h, stage::DE);
        de::clocks_on(m, DE_CLK);
        h.delay_us(soc::GATE_SETTLE_US);
        let layers = [DE_VI0, DE_UI6, DE_UI7];
        de::mixer(m, DE_CLK, DE_TOP, DE_BLEND, &layers, (mode.hactive, mode.vactive), background);
        end!(stage::DE);
    }

    begin(h, stage::TCON_TOP);
    tcon::route(m, TCON_TOP);
    end!(stage::TCON_TOP);

    begin(h, stage::TCON);
    let source = if let Show::Pattern(s) = cfg.show { s } else { Source::De };
    tcon::start(m, TCON_TV0, mode, source);
    end!(stage::TCON);

    begin(h, stage::PHY_WRAPPER);
    soc::phy_wrapper_on(m);
    end!(stage::PHY_WRAPPER);

    begin(h, stage::CTRL_ID);
    let [d, v, p0, p1] = dw::ids(m, HDMI);
    r.ids = [d, v, p0, p1, hdmi::phy_type(m, HDMI)];
    say!(h, "HDMI controller {d:02x} {v:02x} {p0:02x} {p1:02x}, CONFIG2_ID {:02x}", r.ids[4]);
    if d != DESIGN_ID || r.ids[4] != hdmi::PHY_TYPE_HDMI20 {
        return Err(at(stage::CTRL_ID)(-ENODEV));
    }
    end!(stage::CTRL_ID);

    begin(h, stage::COMPOSER);
    hdmi::composer(m, HDMI, mode).map_err(at(stage::COMPOSER))?;
    end!(stage::COMPOSER);

    begin(h, stage::PHY);
    let phy = hdmi::phy_init(m, HDMI, mode.pixel_clock_hz, &mut |us| h.delay_us(us));
    let (Ok(o) | Err((_, o))) = phy;
    r.phy = o;
    say!(h, "PHY: {} register writes acknowledged, lock after {} ms", o.acks, o.lock_reads);
    phy.map_err(|(e, _)| at(stage::PHY)(e))?;
    end!(stage::PHY);

    begin(h, stage::VIDEO);
    hdmi::video(m, HDMI, mode);
    end!(stage::VIDEO);

    if let Some((s, background)) = surface {
        begin(h, stage::LAYER);
        say!(
            h,
            "layer: {}x{} at {},{} from {:#010x}, {} bytes a line, format {}, around it {background:#08x}",
            s.w,
            s.h,
            s.x,
            s.y,
            s.pa,
            s.pitch,
            s.format as u32
        );
        de::layer_on(m, DE_BLEND, &PRIMARY, &s);
        end!(stage::LAYER);
    }

    begin(h, stage::CHECK);
    r = watch(m, r, SCAN_SAMPLES, h);
    if !r.phy_lock || !scans(&r.scan, mode) {
        return Err(at(stage::CHECK)(-EIO));
    }
    if let Some(a) = m.refused() {
        say!(h, "{a:#010x} closed during the check");
        return Err(at(stage::CHECK)(-EIO));
    }
    Ok(r)
}

/// The samples of the scan at [`stage::CHECK`], [`SCAN_GAP_US`] apart: 100 ms,
/// six frames at 60 Hz; the register reads around each make it a little
/// longer.
pub const SCAN_SAMPLES: u32 = 1000;
pub const SCAN_GAP_US: u32 = 100;

/// Whether 100 ms of `s` were a 60 Hz scan of `mode`: every active line
/// reached, and five to eight frames begun.
pub fn scans(s: &Scan, mode: &VideoMode) -> bool {
    s.max_line >= mode.vactive && s.max_line <= mode.vtotal() && (5..=8).contains(&s.frames)
}

/// The scan over `samples`, and what the PHY reports; printed, and put into
/// `r`. Any time after [`bring_up`]; closed blocks read 0.
pub fn watch(m: &Guard<impl Mmio>, mut r: Report, samples: u32, h: &mut impl Host) -> Report {
    r.scan = tcon::watch(m, TCON_TV0, samples, SCAN_GAP_US, &mut |us| h.delay_us(us));
    let s = dw::status(m, HDMI);
    (r.phy_lock, r.hpd, r.rx_sense) = (s.phy_lock, s.hpd, s.rx_sense);
    say!(
        h,
        "scan: line up to {}, {} frames, underflow bit in {} of {} samples, last {:#010x}; PHY lock {}, HPD {}, RX_SENSE {:x}",
        r.scan.max_line,
        r.scan.frames,
        r.scan.underflow,
        r.scan.samples,
        r.scan.raw,
        u32::from(s.phy_lock),
        u32::from(s.hpd),
        s.rx_sense
    );
    r
}

/// The longest time between two looks at the blanking's flag, in us, after
/// which a set flag still says that the blanking has just begun. The display
/// engine starts `TV_CTL_REG`'s start delay after the blanking does: 28 lines
/// of 22 us at 720p, 30 of 15 us at 1080p.
pub const LOOK_US: u64 = 100;

/// The wait for the vertical blanking a layer is replaced in ([`flip`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Blanking {
    /// The time of the last look.
    pub looked_us: u64,
    /// The TCON's line at the write.
    pub line: u32,
    /// Blankings let go by because the look came too late.
    pub late: u32,
}

/// The wait for the next vertical blanking begins, at `now_us`.
pub fn flip_wait(m: &Guard<impl Mmio>, now_us: u64) -> Blanking {
    m.refused();
    tcon::vblank_clear(m, TCON_TV0);
    Blanking { looked_us: now_us, ..Blanking::default() }
}

/// One look, at `now_us`, and when the vertical blanking has just begun, `s`
/// put on the screen: the layer whole (`whole`: the first one, or another
/// place or shape than the last), or its address alone. `-EAGAIN`: look again;
/// `-EIO`: the TCON or the display engine is closed.
///
/// The caller looks again and again with the interrupts locked around each
/// look, so that nothing comes between the flag and the write. A flag found
/// set more than [`LOOK_US`] after the look before may be a blanking's that is
/// over: it is cleared and the next one waited for. So the write is made
/// within `LOOK_US` of the blanking's start or not at all.
pub fn flip(m: &Guard<impl Mmio>, b: &mut Blanking, now_us: u64, s: &de::Surface, whole: bool) -> Result<(), i32> {
    let since = now_us.saturating_sub(b.looked_us);
    b.looked_us = now_us;
    if tcon::vblank_begun(m, TCON_TV0) {
        if since > LOOK_US {
            b.late += 1;
            tcon::vblank_clear(m, TCON_TV0);
        } else {
            if whole {
                de::layer_on(m, DE_BLEND, &PRIMARY, s);
            } else {
                de::layer_flip(m, &PRIMARY, s.pa);
            }
            b.line = tcon::line(m, TCON_TV0);
            return if m.refused().is_some() { Err(-EIO) } else { Ok(()) };
        }
    }
    Err(if m.refused().is_some() { -EIO } else { -EAGAIN })
}

/// Longer than a frame at 60 Hz: after it the display engine has finished the
/// frame a layer was turned off in.
pub const FRAME_US: u32 = 20_000;

/// Everything off, from any state [`bring_up`] can leave, in at most about
/// 35 ms: the layer (and a frame's wait, so that no memory read is under way),
/// the PHY, the controller's clocks, the TCON, the mixer, then the bus gates,
/// clocks, resets and PLLs. A block that is closed is passed over. Whether the
/// PHY's lock was seen to drop (true when the controller was closed).
pub fn off(m: &Guard<impl Mmio>, h: &mut impl Host) -> bool {
    let mut dropped = true;
    if m.open(Block::De) {
        for ch in [DE_VI0, DE_UI7, DE_UI6] {
            de::layer_off(m, DE_BLEND, ch);
        }
        h.delay_us(FRAME_US);
    }
    if m.open(Block::Hdmi) {
        dropped = hdmi::phy_power_off(m, HDMI, &mut |us| h.delay_us(us));
        hdmi::clocks_off(m, HDMI);
    }
    if m.open(Block::TconTv0) {
        tcon::stop(m, TCON_TV0);
    }
    if m.open(Block::TconTop) {
        tcon::route_off(m, TCON_TOP);
    }
    if m.open(Block::De) {
        de::mixer_off(m, DE_TOP);
    }
    if m.open(Block::DeClk) {
        de::clocks_off(m, DE_CLK);
    }
    soc::clocks_off(m);
    soc::plls_off(m);
    let left = BLOCKS.iter().filter(|&&b| m.open(b)).count();
    let pll = m.read32(CCU_BASE + ccu::PLL_VIDEO0);
    say!(h, "display off: PHY lock dropped {}, blocks open {left}, PLL_VIDEO0 {pll:#010x}", u32::from(dropped));
    dropped
}

#[cfg(test)]
mod tests;
