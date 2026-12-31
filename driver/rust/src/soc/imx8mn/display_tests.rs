// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Waveshare 800x800 panel's EDID ([`wsd034::EDID`]) through the i.MX 8M
//! Nano display setup, as far as a host can call it: the EDID parser's
//! preferred mode, [`choose`]'s verdict, the values the DSIM and the ADV7535
//! are given, and the ADV7535's console line.
//!
//! Expected values come from the EDID's own bytes and from
//! docs/notes/imx8mn-display-800x800.md (59.4 MHz, h 68/32/200, v 16/4/80,
//! -hsync -vsync; lane clock = pixel clock x 24 / 4 = 356.4 MHz, 4 lanes; the
//! ADV7535 inverts both syncs for a -h -v sink; the CTA-861 extension's
//! byte 3 is 0x70, whose HDMI vendor block makes it HDMI). The PHYTIMING
//! words are left out.
//!
//! At the end: the C entries of the flip, on an eLCDIF of plain memory.
use super::*;
use crate::env::{Level, YdEnv};
use crate::errno::ENODEV;
use crate::ip::adv7535::{reg, BUS_MAIN};
use crate::ip::edid::wsd034;
use crate::ip::elcdif::r as lr;
use crate::ip::samsung_dsim::{attach_for, programmed_pms};
use crate::model::TestEnv;
use crate::soc::imx8mp::regs::mipi_dsi as dr;
use std::cell::RefCell;
use std::collections::BTreeMap;

const BASE: usize = IMX8MN.base;

/// A DSIM that is always ready; the rest is storage.
#[derive(Default)]
struct Dsim(RefCell<BTreeMap<usize, u32>>);

impl Mmio for Dsim {
    fn read32(&self, a: usize) -> u32 {
        match a - BASE {
            o if o == dr::DSI_STATUS as usize => {
                dr::dsi_status::PLLSTABLE_MASK
                    | dr::dsi_status::SWRSTRLS_MASK
                    | dr::dsi_status::STOPSTATECLK_MASK
                    | crate::mmio::field(dr::dsi_status::STOPSTATEDAT_MASK, 0xf)
            }
            o if o == dr::DSI_SWRST as usize => 0,
            _ => self.0.borrow().get(&a).copied().unwrap_or(0),
        }
    }
    fn write32(&self, a: usize, v: u32) {
        self.0.borrow_mut().insert(a, v);
    }
    fn read8(&self, a: usize) -> u8 {
        panic!("8-bit read at {a:#x}")
    }
    fn write8(&self, a: usize, _: u8) {
        panic!("8-bit write at {a:#x}")
    }
}

impl Dsim {
    fn reg(&self, off: u32) -> u32 {
        self.0.borrow().get(&(BASE + off as usize)).copied().unwrap_or(0)
    }
}

/// An ADV7535 that stores what is written, reads zeros otherwise, and keeps
/// the console lines.
#[derive(Default)]
struct Adv {
    maps: RefCell<BTreeMap<(u32, u8), u8>>,
    lines: RefCell<Vec<(Level, String)>>,
}

impl Adv {
    fn get(&self, bus: u32, r: u8) -> u8 {
        self.maps.borrow().get(&(bus, r)).copied().unwrap_or(0)
    }
}

impl Env for Adv {
    fn busy_wait_us(&self, _: u32) {}
    fn sleep_ms(&self, _: u32) {}
    fn log_str(&self, l: Level, s: &str) {
        self.lines.borrow_mut().push((l, s.into()));
    }
    fn i2c_write(&self, bus: u32, buf: &[u8]) -> Result<(), i32> {
        self.maps.borrow_mut().insert((bus, buf[0]), buf[1]);
        Ok(())
    }
    fn i2c_write_read(&self, bus: u32, w: &[u8], rd: &mut [u8]) -> Result<(), i32> {
        for (i, b) in rd.iter_mut().enumerate() {
            *b = self.get(bus, w[0] + i as u8);
        }
        Ok(())
    }
    fn gpio_set(&self, _: u32, _: bool) -> Result<(), i32> {
        Ok(())
    }
}

const FB_800: usize = 800 * 800 * 4;

#[test]
fn the_edid_parser_gives_the_panels_preferred_mode() {
    let m = edid::preferred(&wsd034::EDID).unwrap();
    assert_eq!(m, wsd034::MODE);
    // from the bytes' own figures: 1100 x 900 total at 59.4 MHz is 60.0 Hz
    assert_eq!((m.hactive + m.hfront + m.hsync + m.hback, m.vactive + m.vfront + m.vsync + m.vback), (1100, 900));
    assert_eq!(m.pixel_clock_hz, 59_400_000);
    assert!(!m.hsync_high && !m.vsync_high);
}

#[test]
fn choose_takes_that_mode_on_four_lanes_at_a_lane_rate_of_356_4_mbit() {
    let c = choose(Ok(&wsd034::EDID), FB_800).unwrap();
    assert_eq!((c.mode, c.source, c.verdict, c.lanes), (wsd034::MODE, Source::Edid, Verdict::Ok, 4));
    // pixel clock x 24 bit / 4 lanes
    assert_eq!(c.fit.lane_rate_hz, 59_400_000 * 24 / 4);
    assert_eq!(c.fit.lane_rate_hz, 356_400_000);
    assert_eq!(c.fit.pms.fout_hz, 356_400_000);
    // the PLL from the 12 MHz reference: 12 MHz x 594 / (5 x 2^2)
    assert_eq!((c.fit.pms.p, c.fit.pms.m, c.fit.pms.s), (5, 594, 2));
    assert_eq!(12_000_000u64 * 594 / (5 << 2), 356_400_000);
    // HDMI, not DVI: the CTA-861 extension's HDMI vendor block, no 3D/VSI
    assert_eq!(c.caps, SinkCaps { is_hdmi: true, hdmi_infoframe: false });
}

#[test]
fn choose_forced_takes_1080p_where_choose_takes_800x800() {
    let fb = 1920 * 1080 * 4;
    let plain = choose(Ok(&wsd034::EDID), fb).unwrap();
    assert_eq!((plain.mode, plain.source), (wsd034::MODE, Source::Edid));
    let c = choose_forced(Ok(&wsd034::EDID), fb).unwrap();
    assert_eq!((c.mode, c.source, c.verdict, c.lanes), (FHD1080_60, Source::Forced, Verdict::Ok, 4));
    assert_eq!(c.fit.lane_rate_hz, 891_000_000);
    // HDMI or DVI is still the EDID's word
    assert_eq!(c.caps, plain.caps);
    assert_eq!(sink_for(&c.mode).vic, 16);
    let e = TestEnv::default();
    log_line(&e, &c);
    assert_eq!(*e.lines.borrow(), [(Level::Inf, "display: mode 1920x1080@148500000 forced, fit ok".into())]);
}

#[test]
fn choose_forced_needs_the_1080p_buffer_and_takes_no_edid_as_dvi() {
    assert_eq!(choose_forced(Ok(&wsd034::EDID), FB_800), Err(-EINVAL));
    let c = choose_forced(Err(-ENODEV), 1920 * 1080 * 4).unwrap();
    assert_eq!((c.mode, c.source, c.verdict), (FHD1080_60, Source::Forced, Verdict::NoEdid(-ENODEV)));
    assert_eq!(c.caps, SinkCaps::default());
}

#[test]
fn the_dsim_gets_four_lanes_and_that_pll() {
    let c = choose(Ok(&wsd034::EDID), FB_800).unwrap();
    let link = Link {
        mode: c.mode,
        lanes: c.lanes,
        pll_ref_hz: IMX8MN_DSIM_REF_HZ,
        lane_rate_hz: c.fit.lane_rate_hz,
        esc_max_hz: 0,
        flags: adv7535::DSI_MODE_FLAGS,
    };
    let d = Dsim::default();
    let p = attach_for(&IMX8MN, &d, BASE, &TestEnv::default(), &link).unwrap();
    assert_eq!((p.pms.p, p.pms.m, p.pms.s, p.pms.fout_hz), (5, 594, 2, 356_400_000));
    let back = programmed_pms(&d, BASE, IMX8MN_DSIM_REF_HZ).unwrap();
    assert_eq!((back.p, back.m, back.s, back.fout_hz), (5, 594, 2, 356_400_000));
    let cfg = d.reg(dr::DSI_CONFIG);
    assert_eq!(crate::mmio::get(dr::dsi_config::NUMOFDATLANE_MASK, cfg), 3, "4 lanes");
    // the mode's blanking and size reach the DSIM's video registers
    assert_eq!(d.reg(dr::DSI_MDRESOL) & 0x0fff_0fff, 800 << 16 | 800);
    assert_eq!(d.reg(dr::DSI_MVPORCH), 16 << 16 | 80);
}

#[test]
fn the_lcdif_and_the_dsim_input_carry_no_level_inversion_the_bridge_does_it() {
    let m = wsd034::MODE;
    let t = lcdif_timing(&m);
    assert_eq!((t.h_active, t.h_front, t.h_sync, t.h_back), (800, 68, 32, 200));
    assert_eq!((t.v_active, t.v_front, t.v_sync, t.v_back), (800, 16, 4, 80));
    assert_eq!(t.pol, DSIM_INPUT);
    let s = sink_for(&m);
    // no CEA VIC for 800x800, square, 60 Hz
    assert_eq!((s.vic, s.aspect_16_9, s.refresh_hz), (0, false, 60));
}

#[test]
fn the_adv7535_runs_four_lanes_inverts_both_syncs_and_says_hdmi() {
    let c = choose(Ok(&wsd034::EDID), FB_800).unwrap();
    let adv = Adv::default();
    Bridge::new(&adv).start_nxp(&Config::as_wired(c.lanes as u8), &c.mode, &sink_for(&c.mode), c.caps).unwrap();
    // -hsync -vsync at the sink: both inversion bits set
    assert_eq!(
        adv.get(BUS_MAIN, reg::SYNC_POLARITY) & reg::SYNC_POLARITY_MASK,
        reg::SYNC_POLARITY_VS_LOW | reg::SYNC_POLARITY_HS_LOW
    );
    let lines = adv.lines.borrow();
    let (level, text) = lines.last().unwrap();
    assert_eq!(*level, Level::Inf);
    assert_eq!(text, "adv7535: up, 800x800 at 59400000 Hz, 4 lanes, hdmi");
}

#[test]
fn the_same_panel_without_its_extension_is_dvi() {
    let base = &wsd034::EDID[..EDID_BLOCK];
    assert_eq!(caps_of(base), SinkCaps::default());
    let c = choose(Ok(base), FB_800).unwrap();
    assert_eq!(c.mode, wsd034::MODE);
    let adv = Adv::default();
    Bridge::new(&adv).start_nxp(&Config::as_wired(4), &c.mode, &sink_for(&c.mode), c.caps).unwrap();
    assert!(adv.lines.borrow().last().unwrap().1.ends_with(", 4 lanes, dvi"));
}

mod c_flip {
    use super::ffi::entry::{yd_imx8mn_display_flip, yd_imx8mn_display_flip_done, yd_imx8mn_display_start_format};
    use super::*;
    use core::ffi::c_void;
    use std::cell::UnsafeCell;

    extern "C" fn wait(_: *mut c_void, _: u32) {}
    extern "C" fn log(_: *mut c_void, _: u32, _: *const u8, _: usize) {}
    extern "C" fn i2c_w(_: *mut c_void, _: u32, _: *const u8, _: usize) -> i32 {
        -ENODEV
    }
    extern "C" fn i2c_wr(_: *mut c_void, _: u32, _: *const u8, _: usize, _: *mut u8, _: usize) -> i32 {
        -ENODEV
    }
    extern "C" fn gpio(_: *mut c_void, _: u32, _: u32) -> i32 {
        -ENODEV
    }

    const ENV: YdEnv = YdEnv {
        ctx: core::ptr::null_mut(),
        busy_wait_us: wait,
        sleep_ms: wait,
        log,
        i2c_write: i2c_w,
        i2c_write_read: i2c_wr,
        gpio_set: gpio,
    };

    /// The eLCDIF's first registers as memory the C entries can reach.
    struct Lcdif(UnsafeCell<[u32; 64]>);

    impl Lcdif {
        fn bases(&self) -> Bases {
            Bases { lcdif: self.0.get() as usize, ..PHYS }
        }
        fn all(&self) -> [u32; 64] {
            // SAFETY: one thread, no reference into the cell is held.
            unsafe { *self.0.get() }
        }
        fn set(&self, off: usize, v: u32) {
            // SAFETY: as above.
            unsafe { (*self.0.get())[off / 4] = v }
        }
    }

    #[test]
    fn a_flip_changes_next_buf_alone_and_is_done_when_the_controller_takes_it() {
        let (l, old, new) = (Lcdif(UnsafeCell::new([0; 64])), 0x6800_0000, 0x6900_0000);
        l.set(lr::CTRL, lr::ctrl::RUN | lr::ctrl::DOTCLK_MODE);
        l.set(lr::CUR_BUF, old);
        l.set(lr::NEXT_BUF, old);
        let b = l.bases();
        // SAFETY: the env and bases are live; only the eLCDIF's memory is used.
        let flip = |fb| unsafe { yd_imx8mn_display_flip(&ENV, &b, fb) };
        // SAFETY: as above.
        let done = || unsafe { yd_imx8mn_display_flip_done(&ENV, &b) };
        assert_eq!(done(), 1, "the start's buffer");
        let mut want = l.all();
        assert_eq!(flip(u64::from(new)), 0);
        want[lr::NEXT_BUF / 4] = new;
        assert_eq!(l.all(), want, "NEXT_BUF and no other register");
        assert_eq!(done(), 0);
        // the frame ends
        l.set(lr::CUR_BUF, new);
        assert_eq!(done(), 1);
        let before = l.all();
        assert_eq!((flip(1 << 32), flip(0x6800_0001)), (-EINVAL, -EINVAL));
        l.set(lr::CTRL, 0);
        assert_eq!((flip(u64::from(old)), done()), (-ENODEV, -ENODEV));
        assert_eq!(l.all()[1..], before[1..]);
    }

    #[test]
    fn null_pointers_and_an_unknown_format_are_refused() {
        let mut mode = ffi::YdImx8mnMode::default();
        // SAFETY: null pointers and a bad format return before any access.
        unsafe {
            assert_eq!(yd_imx8mn_display_flip(core::ptr::null(), &PHYS, 0), -EINVAL);
            assert_eq!(yd_imx8mn_display_flip(&ENV, core::ptr::null(), 0), -EINVAL);
            assert_eq!(yd_imx8mn_display_flip_done(&ENV, core::ptr::null()), -EINVAL);
            assert_eq!(yd_imx8mn_display_start_format(&ENV, &PHYS, &mut mode, 0, 2), -EINVAL);
        }
        assert_eq!(ffi::format_from_c(0), Some(Format::Xrgb8888));
        assert_eq!(ffi::format_from_c(1), Some(Format::Xbgr8888));
    }
}
