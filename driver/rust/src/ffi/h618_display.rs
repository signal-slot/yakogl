// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Orange Pi Zero 2W's display entries (tools/probes/orangepi_zero2w/
//! opi_disp_*): the HDMI chain of soc::h618_display_chain brought up, watched
//! and turned off, its registers dumped, and the probe's picture.
//!
//! The image maps every page of `YD_H618_DISP_PAGES` at its own physical
//! address before the first call; the chain uses no other. Each register
//! access is recorded before it is made ([`Traced`]), so that one that never
//! completes is named after the reset.

use crate::board::orangepi_zero2w_bars as bars;
use crate::errno::EINVAL;
use crate::ip::sun_de33::{Format, Surface};
use crate::ip::sun_tcon_tv::Source;
use crate::mmio::{Hw, Mmio};
use crate::soc::h618_display::Guard;
use crate::soc::h618_display_chain::{self as chain, stage, Blanking, Config, Host, Report, Show};
use crate::video::{VideoMode, FHD1080_60, HD720_60};
use core::ffi::c_char;
use core::mem::size_of;

pub const YD_H618_DISP_720P: u32 = 0;
pub const YD_H618_DISP_1080P: u32 = 1;
pub const YD_H618_DISP_LINK: u32 = 0;
pub const YD_H618_DISP_PATTERN: u32 = 1;
pub const YD_H618_DISP_LAYER: u32 = 2;
pub const YD_H618_DISP_WINDOW: u32 = 3;
pub const YD_H618_DISP_BACKGROUND: u32 = 4;

/// `struct yd_h618_disp`: what to show, and the image's callbacks.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct YdH618Disp {
    pub mode: u32,
    pub show: u32,
    /// `YD_H618_DISP_PATTERN`: the TCON's source, 1, 2, 3 or 7
    /// (ip::sun_tcon_tv::Source).
    pub pattern: u32,
    /// `YD_H618_DISP_LAYER`, `_WINDOW`: the memory's physical address.
    pub fb_pa: u32,
    /// The last stage run; 0: all.
    pub stop_after: u32,
    /// `YD_H618_DISP_WINDOW`: the colour around it, 0xRRGGBB (also
    /// `_BACKGROUND`'s), and its size, bytes per line and format (ip::sun_de33::Format); it is shown in the middle of the screen.
    pub background: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub format: u32,
    /// The stage about to run (soc::h618_display_chain::stage).
    pub stage: Option<extern "C" fn(u32)>,
    /// A line of the log, NUL-terminated, without its end of line.
    pub line: Option<extern "C" fn(*const c_char)>,
    pub delay_us: Option<extern "C" fn(u32)>,
    /// Four words, uncached, or null.
    pub trace: *mut u32,
}

/// `struct yd_h618_disp_report`: [`Report`], and where the run stopped.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618DispReport {
    /// 0: all stages ran.
    pub failed_stage: u32,
    pub was_hot: u32,
    pub design_id: u32,
    pub config2_id: u32,
    pub phy_acks: u32,
    pub phy_lock: u32,
    pub hpd: u32,
    pub rx_sense: u32,
    pub max_line: u32,
    pub frames: u32,
    pub samples: u32,
    pub underflow: u32,
    pub debug: u32,
}

/// `struct yd_h618_disp_blanking`: [`Blanking`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YdH618DispBlanking {
    pub looked_us: u64,
    pub line: u32,
    pub late: u32,
}

const _: () = {
    assert!(size_of::<YdH618DispBlanking>() == 16);
    assert!(size_of::<YdH618Disp>() == 72);
    assert!(size_of::<YdH618DispReport>() == 52);
};

fn record(r: &Report, failed_stage: u32) -> YdH618DispReport {
    YdH618DispReport {
        failed_stage,
        was_hot: r.was_hot as u32,
        design_id: r.ids[0].into(),
        config2_id: r.ids[4].into(),
        phy_acks: r.phy.acks,
        phy_lock: r.phy_lock as u32,
        hpd: r.hpd as u32,
        rx_sense: r.rx_sense,
        max_line: r.scan.max_line,
        frames: r.scan.frames,
        samples: r.scan.samples,
        underflow: r.scan.underflow,
        debug: r.scan.raw,
    }
}

pub(super) fn mode_of(mode: u32) -> Option<VideoMode> {
    match mode {
        YD_H618_DISP_720P => Some(HD720_60),
        YD_H618_DISP_1080P => Some(FHD1080_60),
        _ => None,
    }
}

/// The window in the middle of `mode`'s screen.
fn window_of(d: &YdH618Disp, mode: &VideoMode) -> Option<Surface> {
    let s = Surface {
        pa: d.fb_pa,
        pitch: d.pitch,
        w: d.width,
        h: d.height,
        x: mode.hactive.checked_sub(d.width)? / 2,
        y: mode.vactive.checked_sub(d.height)? / 2,
        format: Format::from_code(d.format)?,
    };
    s.fits(mode.hactive, mode.vactive).then_some(s)
}

fn config_of(d: &YdH618Disp) -> Option<Config> {
    let mode = mode_of(d.mode)?;
    let aligned = d.fb_pa != 0 && d.fb_pa.is_multiple_of(4096);
    let show = match d.show {
        YD_H618_DISP_LINK => Show::Link,
        YD_H618_DISP_PATTERN => Show::Pattern(Source::from_raw(d.pattern).filter(|s| *s != Source::De)?),
        YD_H618_DISP_LAYER if aligned => Show::Layer(d.fb_pa),
        YD_H618_DISP_WINDOW if aligned && d.background >> 24 == 0 => Show::Window(window_of(d, &mode)?, d.background),
        YD_H618_DISP_BACKGROUND if d.background >> 24 == 0 => Show::Background(d.background),
        _ => return None,
    };
    let stop_after = if d.stop_after == 0 { stage::LAST } else { d.stop_after };
    Some(Config { mode, show, stop_after })
}

/// The registers with the last access recorded in memory that outlives a
/// reset, as ffi::h618's for the GPU: the accesses begun, the address (bit 31
/// a write, bit 30 a byte), the value written, the accesses completed.
/// noua_log.py tells the two apart by the address.
struct Traced<M> {
    hw: M,
    at: *mut u32,
}

const TRACE_WRITE: u32 = 1 << 31;
const TRACE_BYTE: u32 = 1 << 30;

impl<M: Mmio> Traced<M> {
    fn put(&self, word: usize, v: u32) {
        // SAFETY: `at` is four aligned words ([`YdH618Disp::trace`]).
        unsafe { self.at.add(word).write_volatile(v) }
    }
    fn around<R>(&self, what: u32, val: u32, access: impl FnOnce() -> R) -> R {
        if self.at.is_null() {
            return access();
        }
        // SAFETY: as in `put`.
        let n = unsafe { self.at.read_volatile() }.wrapping_add(1);
        self.put(1, what);
        self.put(2, val);
        self.put(0, n);
        #[cfg(target_arch = "aarch64")]
        // SAFETY: a barrier: the record is in memory before the access.
        unsafe {
            core::arch::asm!("dsb sy", options(nostack, preserves_flags));
        }
        let r = access();
        self.put(3, n);
        r
    }
}

impl<M: Mmio> Mmio for Traced<M> {
    fn read32(&self, a: usize) -> u32 {
        self.around(a as u32, 0, || self.hw.read32(a))
    }
    fn write32(&self, a: usize, v: u32) {
        self.around(a as u32 | TRACE_WRITE, v, || self.hw.write32(a, v))
    }
    fn read8(&self, a: usize) -> u8 {
        self.around(a as u32 | TRACE_BYTE, 0, || self.hw.read8(a))
    }
    fn write8(&self, a: usize, v: u8) {
        self.around(a as u32 | TRACE_WRITE | TRACE_BYTE, v.into(), || self.hw.write8(a, v))
    }
    // one record, the value's low half in it
    fn read64(&self, a: usize) -> u64 {
        self.around(a as u32, 0, || self.hw.read64(a))
    }
    fn write64(&self, a: usize, v: u64) {
        self.around(a as u32 | TRACE_WRITE, v as u32, || self.hw.write64(a, v))
    }
}

/// The callbacks.
struct Image {
    stage: extern "C" fn(u32),
    line: extern "C" fn(*const c_char),
    delay_us: extern "C" fn(u32),
}

impl Host for Image {
    fn stage(&mut self, stage: u32) {
        (self.stage)(stage);
    }
    fn line(&mut self, line: &str) {
        let mut b = [0u8; 328];
        let n = line.len().min(b.len() - 1);
        b[..n].copy_from_slice(&line.as_bytes()[..n]);
        (self.line)(b.as_ptr().cast());
    }
    fn delay_us(&mut self, us: u32) {
        (self.delay_us)(us);
    }
}

/// # Safety
/// `d` is null or a record as [`YdH618Disp`] says, its pages mapped.
unsafe fn open(d: *const YdH618Disp) -> Option<(Config, Guard<Traced<Hw>>, Image)> {
    // SAFETY: the caller's contract.
    let d = unsafe { d.as_ref() }?;
    let image = Image { stage: d.stage?, line: d.line?, delay_us: d.delay_us? };
    // SAFETY: the caller's contract.
    let hw = unsafe { Hw::new() };
    Some((config_of(d)?, Guard::new(Traced { hw, at: d.trace }), image))
}

/// Which display blocks are open, printed, then every register of the golden
/// dumps' list whose block is open. Read only. 0 cold, 1 a block is open,
/// `-EINVAL`.
///
/// # Safety
/// `d` points at the record; every page of `YD_H618_DISP_PAGES` is mapped
/// 1:1 as device memory; the callbacks may be called from here.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_census(d: *const YdH618Disp) -> i32 {
    // SAFETY: the caller's contract.
    let Some((_, m, mut h)) = (unsafe { open(d) }) else { return -EINVAL };
    let hot = chain::census(&m, &mut h);
    chain::dump(&m, &mut h);
    hot as i32
}

/// The chain from cold (soc::h618_display_chain::bring_up). 0, the stage's
/// negative errno (`out->failed_stage`; `-ECANCELED`: `stop_after`),
/// `-EINVAL`. The image has registered [`yd_h618_disp_off`] for its end
/// before the call.
///
/// # Safety
/// As [`yd_h618_disp_census`]'s; `out` is valid for a write; the framebuffer
/// is memory nothing else writes until [`yd_h618_disp_off`] returned.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_up(d: *const YdH618Disp, out: *mut YdH618DispReport) -> i32 {
    // SAFETY: the caller's contract.
    let (Some((cfg, m, mut h)), Some(out)) = (unsafe { open(d) }, unsafe { out.as_mut() }) else { return -EINVAL };
    match chain::bring_up(&m, &cfg, &mut h) {
        Ok(r) => {
            *out = record(&r, 0);
            0
        }
        Err(f) => {
            *out = record(&Report::default(), f.stage);
            f.errno
        }
    }
}

/// The scan over `samples` readings 100 us apart, and the PHY's status,
/// printed. 0 the lines move and the PHY is locked, 1 not so, `-EINVAL`.
///
/// # Safety
/// As [`yd_h618_disp_up`]'s.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_watch(d: *const YdH618Disp, samples: u32, out: *mut YdH618DispReport) -> i32 {
    // SAFETY: the caller's contract.
    let (Some((cfg, m, mut h)), Some(out)) = (unsafe { open(d) }, unsafe { out.as_mut() }) else { return -EINVAL };
    let r = chain::watch(&m, Report::default(), samples, &mut h);
    *out = record(&r, 0);
    let moves = r.scan.max_line > 0 && r.scan.max_line <= cfg.mode.vtotal();
    !(moves && r.phy_lock && m.refused().is_none()) as i32
}

/// The wait for the next vertical blanking begins, at `now_us`
/// (soc::h618_display_chain::flip_wait). 0, `-EINVAL`.
///
/// # Safety
/// As [`yd_h618_disp_up`]'s, after it returned 0; `b` is valid for a write.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_flip_wait(d: *const YdH618Disp, now_us: u64, b: *mut YdH618DispBlanking) -> i32 {
    // SAFETY: the caller's contract.
    let (Some((_, m, _)), Some(b)) = (unsafe { open(d) }, unsafe { b.as_mut() }) else { return -EINVAL };
    let w = chain::flip_wait(&m, now_us);
    *b = YdH618DispBlanking { looked_us: w.looked_us, line: w.line, late: w.late };
    0
}

/// One look for the blanking, at `now_us`, and in it the window of `d`
/// (`YD_H618_DISP_WINDOW`) put on the screen (soc::h618_display_chain::flip):
/// `whole` not 0, the layer with its place and shape; 0, its address alone.
/// 0 shown, `-EAGAIN` not yet, `-EIO` the display is closed, `-EINVAL`.
///
/// # Safety
/// As [`yd_h618_disp_flip_wait`]'s; the window's memory is the display's until
/// two more flips have returned 0.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_flip(
    d: *const YdH618Disp,
    now_us: u64,
    whole: u32,
    b: *mut YdH618DispBlanking,
) -> i32 {
    // SAFETY: the caller's contract.
    let (Some((cfg, m, _)), Some(b)) = (unsafe { open(d) }, unsafe { b.as_mut() }) else { return -EINVAL };
    let Show::Window(s, _) = cfg.show else { return -EINVAL };
    let mut w = Blanking { looked_us: b.looked_us, line: b.line, late: b.late };
    let rc = chain::flip(&m, &mut w, now_us, &s, whole != 0);
    *b = YdH618DispBlanking { looked_us: w.looked_us, line: w.line, late: w.late };
    rc.err().unwrap_or(0)
}

/// Everything off (soc::h618_display_chain::off), at most about 35 ms, from
/// any state. 0, 1 the PHY's lock did not drop, `-EINVAL`.
///
/// # Safety
/// As [`yd_h618_disp_census`]'s. Any context.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_off(d: *const YdH618Disp) -> i32 {
    // SAFETY: the caller's contract.
    let Some((_, m, mut h)) = (unsafe { open(d) }) else { return -EINVAL };
    !chain::off(&m, &mut h) as i32
}

/// The probe's picture (board::orangepi_zero2w_bars) for `mode` written to
/// `fb`, then read back. The pixels that read wrong, `u32::MAX` for a bad
/// argument. `write` 0: only read.
///
/// # Safety
/// `fb` is null or the mode's width x height x 4 bytes, used by nothing that
/// writes.
#[no_mangle]
pub unsafe extern "C" fn yd_h618_disp_bars(mode: u32, fb: *mut u32, write: u32) -> u32 {
    let Some(v) = mode_of(mode) else { return u32::MAX };
    if fb.is_null() || !fb.is_aligned() {
        return u32::MAX;
    }
    let (w, h) = (v.hactive, v.vactive);
    // SAFETY: the caller's contract.
    let fb = unsafe { core::slice::from_raw_parts_mut(fb, (w * h) as usize) };
    if write != 0 {
        bars::fill(fb, w, h);
    }
    bars::wrong(fb, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_h618_display::DisplayModel;
    use crate::soc::h618_display::{self as soc, DUMP};

    const H: &str = include_str!("../../include/yakogl_drivers.h");

    fn def(name: &str) -> usize {
        let l = H.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
        let v = l.split_whitespace().nth(2).unwrap().trim_end_matches('u');
        v.strip_prefix("0x").map_or_else(|| v.parse().unwrap(), |x| usize::from_str_radix(x, 16).unwrap())
    }

    #[test]
    fn the_c_header_has_the_same_numbers_and_sizes() {
        for (name, v) in [
            ("YD_H618_DISP_720P", YD_H618_DISP_720P),
            ("YD_H618_DISP_1080P", YD_H618_DISP_1080P),
            ("YD_H618_DISP_LINK", YD_H618_DISP_LINK),
            ("YD_H618_DISP_PATTERN", YD_H618_DISP_PATTERN),
            ("YD_H618_DISP_LAYER", YD_H618_DISP_LAYER),
            ("YD_H618_DISP_WINDOW", YD_H618_DISP_WINDOW),
            ("YD_H618_DISP_BACKGROUND", YD_H618_DISP_BACKGROUND),
            ("YD_H618_DISP_XRGB8888", Format::Xrgb8888 as u32),
            ("YD_H618_DISP_XBGR8888", Format::Xbgr8888 as u32),
            ("YD_H618_DISP_FB_BYTES_720P", 4 * HD720_60.hactive * HD720_60.vactive),
            ("YD_H618_DISP_FB_BYTES_1080P", 4 * FHD1080_60.hactive * FHD1080_60.vactive),
            ("YD_H618_DISP_STAGE_LAST", stage::LAST),
        ] {
            assert_eq!(def(name), v as usize, "{name}");
        }
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_disp) == 72,"));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_disp_report) == 52,"));
        assert!(H.contains("_Static_assert(sizeof(struct yd_h618_disp_blanking) == 16,"));
    }

    /// The header's page list is what the chain can touch: every dumped
    /// register's page and the controller's, and no page without a block.
    #[test]
    fn the_header_s_pages_are_the_chain_s() {
        let list = H.split("#define YD_H618_DISP_PAGES").nth(1).unwrap().split("\n\n").next().unwrap();
        let hex = |s: &str| usize::from_str_radix(s.trim().trim_start_matches("0x").trim_end_matches('u'), 16).unwrap();
        let ranges: Vec<(usize, usize)> = list
            .split('{')
            .skip(1)
            .map(|r| r.split('}').next().unwrap().split_once(',').unwrap())
            .map(|(a, n)| (hex(a), hex(n)))
            .collect();
        for (a, ..) in DUMP {
            assert!(ranges.iter().any(|r| (r.0..r.0 + r.1).contains(&a)), "{a:#x} is not mapped");
        }
        for (a, n) in ranges {
            assert_eq!((a % 4096, n % 4096), (0, 0));
            for page in (a..a + n).step_by(4096) {
                assert!(soc::block_of(page).is_some(), "{page:#x} is mapped for nothing");
            }
        }
        assert!(soc::block_of(soc::HDMI + 0x4119).is_some());
    }

    extern "C" fn n(_: u32) {}
    extern "C" fn l(_: *const c_char) {}

    fn good() -> YdH618Disp {
        YdH618Disp {
            mode: YD_H618_DISP_720P,
            show: YD_H618_DISP_LAYER,
            pattern: 0,
            fb_pa: 0x6300_0000,
            stop_after: 0,
            background: 0,
            width: 0,
            height: 0,
            pitch: 0,
            format: 0,
            stage: Some(n),
            line: Some(l),
            delay_us: Some(n),
            trace: core::ptr::null_mut(),
        }
    }

    /// opi_gpu_tri_hdmi's: the GPU's target in place.
    const WINDOW: YdH618Disp = YdH618Disp {
        mode: YD_H618_DISP_720P,
        show: YD_H618_DISP_WINDOW,
        pattern: 0,
        fb_pa: 0x6201_7000,
        stop_after: 0,
        background: 0x40_2000,
        width: 64,
        height: 64,
        pitch: 256,
        format: Format::Xbgr8888 as u32,
        stage: Some(n),
        line: Some(l),
        delay_us: Some(n),
        trace: core::ptr::null_mut(),
    };

    #[test]
    fn a_window_is_in_the_middle() {
        for (mode, x, y) in [(YD_H618_DISP_720P, 608, 328), (YD_H618_DISP_1080P, 928, 508)] {
            let c = config_of(&YdH618Disp { mode, ..WINDOW }).unwrap();
            let s = Surface { pa: 0x6201_7000, pitch: 256, w: 64, h: 64, x, y, format: Format::Xbgr8888 };
            assert_eq!(c.show, Show::Window(s, 0x40_2000));
        }
    }

    #[test]
    fn a_bad_argument_is_einval() {
        let g = good();
        assert!(config_of(&g).is_some());
        let mut r = YdH618DispReport::default();
        for bad in [
            YdH618Disp { mode: 2, ..g },
            YdH618Disp { show: 5, ..g },
            YdH618Disp { show: YD_H618_DISP_BACKGROUND, background: 0xff00_0000, ..g },
            YdH618Disp { width: 1281, ..WINDOW },
            YdH618Disp { height: 0, ..WINDOW },
            YdH618Disp { pitch: 255, ..WINDOW },
            YdH618Disp { format: 1, ..WINDOW },
            YdH618Disp { background: 0xff00_0000, ..WINDOW },
            YdH618Disp { fb_pa: 0x6201_7100, ..WINDOW },
            YdH618Disp { show: YD_H618_DISP_PATTERN, pattern: 0, ..g },
            YdH618Disp { show: YD_H618_DISP_PATTERN, pattern: 4, ..g },
            YdH618Disp { fb_pa: 0, ..g },
            YdH618Disp { fb_pa: 0x6300_0004, ..g },
            YdH618Disp { line: None, ..g },
        ] {
            // SAFETY: each call returns before its first access.
            unsafe {
                assert_eq!(yd_h618_disp_up(&bad, &mut r), -EINVAL);
                assert_eq!(yd_h618_disp_off(&bad), -EINVAL);
            }
        }
        // SAFETY: as above.
        unsafe {
            assert_eq!(yd_h618_disp_up(&g, core::ptr::null_mut()), -EINVAL);
            assert_eq!(yd_h618_disp_census(core::ptr::null()), -EINVAL);
            let mut b = YdH618DispBlanking::default();
            assert_eq!(yd_h618_disp_flip_wait(core::ptr::null(), 0, &mut b), -EINVAL);
            assert_eq!(yd_h618_disp_flip_wait(&g, 0, core::ptr::null_mut()), -EINVAL);
            // only a window is flipped
            assert_eq!(yd_h618_disp_flip(&g, 0, 0, &mut b), -EINVAL);
            assert_eq!(yd_h618_disp_flip(&WINDOW, 0, 0, core::ptr::null_mut()), -EINVAL);
            assert_eq!(yd_h618_disp_bars(2, core::ptr::null_mut(), 1), u32::MAX);
            assert_eq!(yd_h618_disp_bars(0, core::ptr::null_mut(), 1), u32::MAX);
        }
    }

    #[test]
    fn the_trace_holds_the_address_and_the_width() {
        let model = DisplayModel::cold();
        let mut w = [0u32; 4];
        let t = Traced { hw: &model, at: w.as_mut_ptr() };
        t.write32(0x0300_1b00, 5);
        assert_eq!(w, [1, 0x8300_1b00, 5, 1]);
        let t = Traced { hw: &model, at: w.as_mut_ptr() };
        let hung = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.write8(0x0600_1000, 0x78)));
        assert!(hung.is_err());
        assert_eq!(w, [2, 0xc600_1000, 0x78, 1], "begun and not completed");
    }

    #[test]
    fn the_bars_are_written_and_read_back() {
        let mut fb = vec![0u32; 1280 * 720];
        // SAFETY: `fb` is the mode's size.
        unsafe {
            assert_ne!(yd_h618_disp_bars(YD_H618_DISP_720P, fb.as_mut_ptr(), 0), 0);
            assert_eq!(yd_h618_disp_bars(YD_H618_DISP_720P, fb.as_mut_ptr(), 1), 0);
        }
        assert_eq!(fb[2 * 1280 - 1], 0x00ff_ffff);
    }
}
