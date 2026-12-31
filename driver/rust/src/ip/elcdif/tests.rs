// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of `ip::elcdif` against a fake block. The fake restates the
//! offsets from the display-path note (not from the driver), gives `CTRL`,
//! `CTRL1`, `CTRL2` and `VDCTRL0` their `_SET`/`_CLR`/`_TOG` aliases, resets
//! `CTRL` to 0xC000_0000, and clears `RUN` when `DOTCLK_MODE` is cleared (a
//! stopped block finishes its FIFO and drops `RUN`). Setting `SFTRST` gives
//! the registers their reset values, `CLKGATE` with them. It logs every write.

use super::*;
use crate::model::TestEnv;
use std::cell::RefCell;
use std::collections::BTreeMap;

const BASE: usize = 0x32e0_0000;
const CTRL: usize = 0x00;
const CTRL1: usize = 0x10;
const CTRL2: usize = 0x20;
const VDCTRL0: usize = 0x70;

struct Fake {
    regs: RefCell<BTreeMap<usize, u32>>,
    log: RefCell<Vec<(usize, u32)>>,
    /// `RUN` never clears after DOTCLK_MODE (a stuck block).
    stuck_run: bool,
    /// `SFTRST` ignores clears.
    stuck_reset: bool,
    /// Setting `SFTRST` resets nothing and sets no `CLKGATE`.
    no_soft_reset: bool,
    /// A block Linux left scanning out: clearing `DOTCLK_MODE` alone does
    /// not stop it; `RUN` drops `FRAME_READS` reads after it was cleared.
    run_needs_clear: bool,
    /// Reads of `CTRL` left before a requested stop takes effect.
    stop_in: std::cell::Cell<Option<u32>>,
}

/// Reads of `CTRL` a running block needs to reach the end of its frame.
const FRAME_READS: u32 = 3;

impl Fake {
    fn new() -> Fake {
        let f = Fake {
            regs: RefCell::new(BTreeMap::new()),
            log: RefCell::new(vec![]),
            stuck_run: false,
            stuck_reset: false,
            no_soft_reset: false,
            run_needs_clear: false,
            stop_in: std::cell::Cell::new(None),
        };
        f.regs.borrow_mut().insert(CTRL, 0xc000_0000);
        f
    }
    fn reg(&self, off: usize) -> u32 {
        *self.regs.borrow().get(&off).unwrap_or(&0)
    }
    fn set(&self, off: usize, v: u32) {
        self.regs.borrow_mut().insert(off, v);
    }
    fn writes(&self) -> Vec<(usize, u32)> {
        self.log.borrow().clone()
    }
    fn clear_log(&self) {
        self.log.borrow_mut().clear();
    }
}

fn aliased(off: usize) -> bool {
    matches!(off & !0xf, CTRL | CTRL1 | CTRL2 | VDCTRL0) && off & 0xf != 0
}

impl Mmio for Fake {
    fn read32(&self, addr: usize) -> u32 {
        let off = addr - BASE;
        assert!(!aliased(off) || off & 0xf == 0, "read of an alias {off:#x}");
        if off == CTRL {
            if let Some(n) = self.stop_in.get() {
                if n == 0 {
                    self.stop_in.set(None);
                    self.set(CTRL, self.reg(CTRL) & !1);
                } else {
                    self.stop_in.set(Some(n - 1));
                }
            }
        }
        self.reg(off)
    }
    fn write32(&self, addr: usize, val: u32) {
        let off = addr - BASE;
        self.log.borrow_mut().push((off, val));
        if aliased(off) {
            let base = off & !0xf;
            let mut v = self.reg(base);
            match off & 0xf {
                4 => v |= val,
                8 => v &= !val,
                0xc => v ^= val,
                _ => panic!("bad alias {off:#x}"),
            }
            if base == CTRL {
                if self.stuck_reset {
                    v |= 0x8000_0000;
                }
                if off & 0xf == 4 && val & 0x8000_0000 != 0 && !self.no_soft_reset {
                    self.regs.borrow_mut().clear();
                    v = 0xc000_0000;
                }
                let was_running = self.reg(CTRL) & 1 != 0;
                if self.stuck_run {
                    v |= u32::from(was_running);
                } else if self.run_needs_clear {
                    // RUN stays set until the frame ends, whatever else is cleared.
                    if off & 0xf == 8 && val & 1 != 0 && was_running && self.stop_in.get().is_none() {
                        self.stop_in.set(Some(FRAME_READS));
                    }
                    v |= u32::from(was_running);
                } else if v & 0x0002_0000 == 0 {
                    v &= !1;
                }
            }
            self.set(base, v);
        } else {
            self.set(off, val);
        }
    }
    fn read8(&self, _: usize) -> u8 {
        panic!("byte access")
    }
    fn write8(&self, _: usize, _: u8) {
        panic!("byte access")
    }
}

const ONE_P_PIX: Polarity = Polarity { hsync_low: false, vsync_low: false, de_low: false, pxck_falling: false };

const M1080: Timing = Timing {
    pixel_clock_hz: 148_500_000,
    h_active: 1920,
    h_front: 88,
    h_sync: 44,
    h_back: 148,
    v_active: 1080,
    v_front: 4,
    v_sync: 5,
    v_back: 36,
    pol: ONE_P_PIX,
};

/// A test mode (CVT-reduced-like numbers; only the arithmetic is pinned).
const M800: Timing = Timing {
    pixel_clock_hz: 52_000_000,
    h_active: 800,
    h_front: 48,
    h_sync: 32,
    h_back: 80,
    v_active: 800,
    v_front: 3,
    v_sync: 6,
    v_back: 10,
    pol: ONE_P_PIX,
};

fn up() -> (Fake, TestEnv) {
    (Fake::new(), TestEnv::default())
}

#[test]
fn layout_is_the_note() {
    assert_eq!((r::CTRL, r::CTRL1, r::CTRL2, r::TRANSFER_COUNT), (0, 0x10, 0x20, 0x30));
    assert_eq!((r::CUR_BUF, r::NEXT_BUF, r::VDCTRL0, r::VDCTRL1), (0x40, 0x50, 0x70, 0x80));
    assert_eq!((r::VDCTRL2, r::VDCTRL3, r::VDCTRL4), (0x90, 0xa0, 0xb0));
    assert_eq!((r::SET, r::CLR), (4, 8));
    assert_eq!(r::ctrl::SFTRST | r::ctrl::CLKGATE, 0xc000_0000);
}

#[test]
fn reset_releases_sftrst_then_clkgate_and_pulses_the_fifo_clear() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    assert_eq!(m.reg(CTRL), 0, "both bits out");
    assert_eq!(
        m.writes(),
        vec![
            (0x08, 0x8000_0000),
            (0x08, 0x4000_0000),
            (0x08, 0x8000_0000),
            (0x08, 0x4000_0000),
            (0x14, 0x0020_0000),
            (0x18, 0x0020_0000),
        ]
    );
}

/// What Linux leaves at a warm reboot: out of reset, scanning out.
fn left_running() -> Fake {
    let m = Fake::new();
    m.set(CTRL, 0x000a_0f21); // BYPASS_COUNT DOTCLK_MODE 24/24 MASTER RUN
    m.set(0xb0, 800 | (1 << 18));
    m
}

/// `configure` would refuse a running block (EBUSY): `reset` stops it first,
/// and only then clears the FIFO.
#[test]
fn reset_stops_a_block_that_runs() {
    let (m, e) = (left_running(), TestEnv::default());
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    assert_eq!(m.reg(CTRL) & 0x0002_0001, 0, "DOTCLK_MODE and RUN clear");
    assert_eq!(m.writes()[4..], [(0x08, 1), (0x08, 1 << 17), (0xb0, 800), (0x14, 0x0020_0000), (0x18, 0x0020_0000)]);
    assert_eq!(*e.waited_us.borrow(), 0, "no soft reset, no timeout");
    d.configure(&M800, Format::Xrgb8888).unwrap();
}

/// A block that never drops `RUN` goes through the soft reset, in bounded
/// time; one whose soft reset does not answer is an error.
#[test]
fn reset_puts_a_wedged_block_through_the_soft_reset() {
    let (mut m, e) = (left_running(), TestEnv::default());
    m.stuck_run = true;
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    assert!(m.writes().contains(&(0x04, 0x8000_0000)));
    assert_eq!(m.reg(CTRL), 0);
    assert_eq!(*e.waited_us.borrow(), u64::from(STOP_US));
    d.configure(&M800, Format::Xrgb8888).unwrap();

    let (mut m, e) = (left_running(), TestEnv::default());
    m.stuck_run = true;
    m.no_soft_reset = true;
    assert_eq!(Elcdif::new(&m, &e, BASE).reset(), Err(-errno::ETIMEDOUT));
    assert_eq!(*e.waited_us.borrow(), u64::from(STOP_US) + 1000);
}

#[test]
fn reset_times_out_when_sftrst_sticks() {
    let mut m = Fake::new();
    m.stuck_reset = true;
    let e = TestEnv::default();
    let mut d = Elcdif::new(&m, &e, BASE);
    assert_eq!(d.reset(), Err(-errno::ETIMEDOUT));
    assert_eq!(*e.waited_us.borrow(), 1000);
}

#[test]
fn configure_1080p60_writes_the_registers() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    m.clear_log();
    d.configure(&M1080, Format::Xrgb8888).unwrap();
    assert_eq!(
        m.writes(),
        vec![
            (0x10, 0x0007_0000),                                 // CTRL1: byte packing 0x7
            (0x00, 0x0008_0000 | 0x20 | 0x300 | 0xc00),          // CTRL: BYPASS_COUNT MASTER 24/24 bit
            (0x30, (1080 << 16) | 1920),                         // TRANSFER_COUNT
            (0x70, 0x1030_0000 | 0x0c00_0000 | 0x0100_0000 | 5), // VDCTRL0
            (0x80, 1125),
            (0x90, (44 << 18) | 2200),
            (0xa0, ((44 + 148) << 16) | (5 + 36)),
            (0xb0, 1920),
        ]
    );
    assert_eq!(m.reg(VDCTRL0), 0x1d30_0005);
    assert_eq!(d.transfer_count(), (1920, 1080));
}

#[test]
fn configure_800x800_writes_the_registers() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    d.configure(&M800, Format::Rgb565).unwrap();
    assert_eq!(m.reg(CTRL1) & 0xf_0000, 0xf_0000, "RGB565 packs all four bytes valid");
    assert_eq!(m.reg(CTRL) & 0x300, 0, "16-bit words");
    assert_eq!(m.reg(CTRL) & 0xc00, 0xc00, "24-bit bus");
    assert_eq!(m.reg(0x30), (800 << 16) | 800);
    assert_eq!(m.reg(0x80), 819);
    assert_eq!(m.reg(0x90), (32 << 18) | 960);
    assert_eq!(m.reg(0xa0), ((32 + 80) << 16) | (6 + 10));
    assert_eq!(m.reg(0xb0), 800);
    assert_eq!(m.reg(VDCTRL0) & 0x3_ffff, 6);
}

#[test]
fn a_polarity_bit_is_an_active_high_output() {
    let bits = |pol| {
        let (m, e) = up();
        let mut d = Elcdif::new(&m, &e, BASE);
        d.reset().unwrap();
        d.configure(&Timing { pol, ..M1080 }, Format::Xrgb8888).unwrap();
        m.reg(VDCTRL0) & 0x0f00_0000
    };
    const V: u32 = 1 << 27;
    const H: u32 = 1 << 26;
    const D: u32 = 1 << 25;
    const E: u32 = 1 << 24;
    assert_eq!(bits(ONE_P_PIX), V | H | E);
    assert_eq!(bits(Polarity { hsync_low: true, vsync_low: true, de_low: true, pxck_falling: false }), 0);
    assert_eq!(bits(Polarity { hsync_low: true, ..ONE_P_PIX }), V | E);
    assert_eq!(bits(Polarity { vsync_low: true, ..ONE_P_PIX }), H | E);
    assert_eq!(bits(Polarity { de_low: true, pxck_falling: true, ..ONE_P_PIX }), V | H | D);
}

#[test]
fn framebuffer_stride_and_alignment_are_checked() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    assert_eq!(d.set_framebuffer(0x9000_0000, 7680, Format::Xrgb8888), Err(-errno::EINVAL), "not configured");
    d.reset().unwrap();
    d.configure(&M800, Format::Xrgb8888).unwrap();
    assert_eq!(d.set_framebuffer(0x9000_0000, 4096, Format::Xrgb8888), Err(-errno::EINVAL));
    assert_eq!(d.set_framebuffer(0x9000_0002, 3200, Format::Xrgb8888), Err(-errno::EINVAL));
    assert_eq!(d.set_framebuffer(1 << 32, 3200, Format::Xrgb8888), Err(-errno::EINVAL));
    d.set_framebuffer(0x9000_0000, 3200, Format::Xrgb8888).unwrap();
    assert_eq!((m.reg(0x40), m.reg(0x50)), (0x9000_0000, 0x9000_0000));
    // a format change before the run rewrites the format fields
    d.set_framebuffer(0x9100_0000, 1600, Format::Rgb565).unwrap();
    assert_eq!(m.reg(CTRL) & 0x300, 0);
    assert_eq!(m.reg(CTRL1) & 0xf_0000, 0xf_0000);
}

#[test]
fn enable_orders_sync_before_run_and_a_flip_writes_next_buf_only() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    d.configure(&M1080, Format::Xrgb8888).unwrap();
    d.set_framebuffer(0x9000_0000, 7680, Format::Xrgb8888).unwrap();
    m.clear_log();
    d.enable().unwrap();
    assert_eq!(
        m.writes(),
        vec![(0x20, 4 << 21), (0x04, 1 << 17), (0xb0, 1920 | (1 << 18)), (0x10, 0x0007_0000 | (1 << 24)), (0x04, 1),]
    );
    assert!(d.status().running);
    m.clear_log();
    d.set_framebuffer(0x9200_0000, 7680, Format::Xrgb8888).unwrap();
    assert_eq!(m.writes(), vec![(0x50, 0x9200_0000)]);
    assert_eq!(d.set_framebuffer(0x9200_0000, 3840, Format::Rgb565), Err(-errno::EBUSY), "format change while running");
    assert_eq!(d.configure(&M800, Format::Xrgb8888), Err(-errno::EBUSY));
}

/// The frame boundary: the block takes `NEXT_BUF` (RM 13.3.2.1.1 p.2851).
fn end_frame(m: &Fake) {
    m.set(0x40, m.reg(0x50));
}

#[test]
fn a_flip_writes_next_buf_only_and_is_done_at_the_frame_boundary() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    d.configure(&M800, Format::Xrgb8888).unwrap();
    d.set_framebuffer(0x9000_0000, 3200, Format::Xrgb8888).unwrap();
    assert_eq!(d.flip(0x9200_0000), Err(-errno::ENODEV), "not running");
    assert_eq!(d.flip_done(), Err(-errno::ENODEV));
    d.enable().unwrap();
    // from a value that configured nothing, as the C entries have it
    let d = Elcdif::new(&m, &e, BASE);
    assert_eq!(d.flip_done(), Ok(true), "the start's buffer");
    m.clear_log();
    assert_eq!(d.flip(0x9200_0002), Err(-errno::EINVAL));
    assert_eq!(d.flip(1 << 32), Err(-errno::EINVAL));
    assert_eq!(m.writes(), vec![]);
    d.flip(0x9200_0000).unwrap();
    // a frame-done flag of an earlier frame does not answer for the flip
    m.set(CTRL1, m.reg(CTRL1) | (1 << 9));
    assert_eq!(d.flip_done(), Ok(false));
    assert_eq!(m.reg(0x40), 0x9000_0000);
    end_frame(&m);
    assert_eq!(d.flip_done(), Ok(true));
    assert_eq!(m.writes(), vec![(0x50, 0x9200_0000)], "one write, none by the query");
}

/// The line patterns are 5 (BGR) in both fields for R, G, B, X in memory and
/// 0 otherwise, whatever was there; `CTRL` and `CTRL1` are XRGB8888's.
#[test]
fn xbgr8888_is_xrgb8888_with_the_bgr_line_patterns() {
    let regs = |format, left: u32| {
        let (m, e) = up();
        m.set(CTRL2, left);
        let mut d = Elcdif::new(&m, &e, BASE);
        d.reset().unwrap();
        d.configure(&M800, format).unwrap();
        d.set_framebuffer(0x9000_0000, 800 * format.bytes(), format).unwrap();
        d.enable().unwrap();
        (m.reg(CTRL), m.reg(CTRL1), m.reg(CTRL2))
    };
    let (ctrl, ctrl1, ctrl2) = regs(Format::Xrgb8888, 0);
    assert_eq!(ctrl2, 0x0080_0000);
    assert_eq!(regs(Format::Xbgr8888, 0), (ctrl, ctrl1, 0x0085_5000));
    assert_eq!(regs(Format::Xrgb8888, 0x0005_5000), (ctrl, ctrl1, ctrl2), "left by an earlier owner");
    assert_eq!(regs(Format::Rgb565, 0x0005_5000).2, ctrl2);
}

#[test]
fn disable_stops_the_dma_then_the_sync() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    d.configure(&M800, Format::Xrgb8888).unwrap();
    d.set_framebuffer(0x9000_0000, 3200, Format::Xrgb8888).unwrap();
    d.enable().unwrap();
    m.clear_log();
    d.disable().unwrap();
    assert_eq!(m.writes(), vec![(0x08, 1), (0x08, 1 << 17), (0xb0, 800)]);
    assert!(!d.status().running);
}

#[test]
fn disable_with_a_stuck_run_still_drops_the_sync_and_reports_it() {
    let mut m = Fake::new();
    m.stuck_run = true;
    let e = TestEnv::default();
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    d.configure(&M800, Format::Xrgb8888).unwrap();
    d.enable().unwrap();
    assert_eq!(d.disable(), Err(-errno::ETIMEDOUT));
    assert_eq!(m.reg(0xb0) & (1 << 18), 0);
}

#[test]
fn status_reads_the_error_bits_and_clear_status_writes_the_alias() {
    let (m, e) = up();
    let d = Elcdif::new(&m, &e, BASE);
    assert_eq!(d.status(), Status::default());
    m.set(CTRL1, (1 << 10) | (1 << 9));
    assert_eq!(d.status(), Status { underflow: true, frame_done: true, ..Status::default() });
    m.set(CTRL1, (1 << 11) | (1 << 25));
    assert_eq!(d.status(), Status { overflow: true, bus_error: true, ..Status::default() });
    m.clear_log();
    d.clear_status();
    assert_eq!(m.writes(), vec![(0x18, (1 << 10) | (1 << 11) | (1 << 25) | (1 << 9))]);
    assert_eq!(m.reg(CTRL1), 0);
}

#[test]
fn bad_modes_and_unreleased_blocks_are_refused() {
    let (m, e) = up();
    let mut d = Elcdif::new(&m, &e, BASE);
    assert_eq!(d.configure(&M800, Format::Xrgb8888), Err(-errno::EBUSY), "still in reset");
    d.reset().unwrap();
    assert_eq!(d.configure(&Timing { pixel_clock_hz: 0, ..M800 }, Format::Xrgb8888), Err(-errno::EINVAL));
    assert_eq!(d.configure(&Timing { h_sync: 0x4000, ..M800 }, Format::Xrgb8888), Err(-errno::EINVAL));
    assert_eq!(d.configure(&Timing { h_back: 4096, ..M800 }, Format::Xrgb8888), Err(-errno::EINVAL));
    assert_eq!(d.enable(), Err(-errno::EINVAL), "not configured");
}

/// The warm start from Linux: a controller that keeps scanning out until
/// `RUN` is cleared and the frame ends. The stop takes the clean path: no
/// soft reset, no timeout, the sync signals dropped, the block configurable.
#[test]
fn reset_stops_a_linux_left_controller_without_the_soft_reset() {
    let (mut m, e) = (left_running(), TestEnv::default());
    m.run_needs_clear = true;
    let mut d = Elcdif::new(&m, &e, BASE);
    d.reset().unwrap();
    assert_eq!(m.reg(CTRL) & 0x0002_0001, 0, "DOTCLK_MODE and RUN clear");
    assert_eq!(m.reg(0xb0) & (1 << 18), 0, "sync signals off");
    assert!(!m.writes().iter().any(|&(o, v)| o == 0x04 && v & 0x8000_0000 != 0), "no SFTRST");
    assert!(*e.waited_us.borrow() <= u64::from(FRAME_READS) + 1, "stopped at the frame end, not at the bound");
    assert!(*e.waited_us.borrow() > 0, "it did wait for the frame end");
    d.configure(&M800, Format::Xrgb8888).unwrap();
}
