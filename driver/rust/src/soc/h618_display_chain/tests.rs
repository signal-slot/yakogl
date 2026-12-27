// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

use super::*;
use crate::errno::ETIMEDOUT;
use crate::model_h618_display::{DisplayModel, Fault, TestHost};
use crate::video::{FHD1080_60, HD720_60, WUXGA_60_RB};

const FB: u32 = 0x6300_0000;
const LAYER: Config = Config { mode: HD720_60, show: Show::Layer(FB), stop_after: stage::LAST };
const PATTERN: Config = Config { show: Show::Pattern(Source::ColorCheck), ..LAYER };
const LINK: Config = Config { show: Show::Link, ..LAYER };

fn run(m: &DisplayModel, cfg: &Config) -> (Result<Report, Failed>, Vec<u32>, Vec<String>) {
    let mut h = TestHost::new(m);
    let r = bring_up(&Guard::new(m), cfg, &mut h);
    (r, h.stages, h.lines)
}

/// Every display gate, clock, reset and PLL is closed.
fn assert_off(m: &DisplayModel, what: &str) {
    for reg in [0x60c, 0xb1c, 0xb5c, 0xb9c] {
        assert_eq!(m.peek(CCU_BASE + reg, 4) & 0x3_0001, 0, "{what}: {reg:#x}");
    }
    for reg in [0x40, 0x60, 0x600, 0xb00, 0xb04, 0xb80] {
        assert_eq!(m.peek(CCU_BASE + reg, 4) >> 31, 0, "{what}: {reg:#x}");
    }
}

#[test]
fn a_cold_start_runs_every_stage_and_scans() {
    for mode in [HD720_60, FHD1080_60] {
        let m = DisplayModel::cold();
        let (r, stages, lines) = run(&m, &Config { mode, ..LAYER });
        let r = r.unwrap_or_else(|f| panic!("{f:?} {lines:#?}"));
        assert_eq!(stages, (1..=stage::LAST).collect::<Vec<_>>());
        assert!(!r.was_hot && r.phy_lock && r.hpd);
        assert_eq!((r.ids, r.rx_sense, r.phy.acks), ([0x21, 0x2a, 0xa0, 0xc1, 0xf3], 0xf, 18));
        assert!((5..=6).contains(&r.scan.frames), "{}", r.scan.frames);
        assert_eq!(r.scan.underflow, r.scan.samples);
    }
}

#[test]
fn the_link_and_the_pattern_never_open_the_display_engine() {
    for (cfg, src) in [(LINK, 0), (PATTERN, 1)] {
        let m = DisplayModel::cold();
        let (r, stages, _) = run(&m, &cfg);
        assert!(r.is_ok());
        assert_eq!(stages, [1, 2, 3, 6, 7, 8, 9, 10, 11, 12, 14]);
        assert!(m.pages.borrow().iter().all(|p| p >> 24 != 1), "no DE page");
        assert_eq!((m.peek(CCU_BASE + 0x60c, 4), m.peek(CCU_BASE + 0x600, 4)), (0, 0));
        assert_eq!(m.peek(TCON_TV0 + 0x40, 4), src);
    }
}

/// The word writes of a whole 720p run, in order.
#[test]
fn the_order_of_the_word_writes() {
    let m = DisplayModel::cold();
    assert!(run(&m, &LAYER).0.is_ok());
    let w: Vec<(usize, u32)> = m.writes.borrow().iter().filter(|w| w.2 == 4).map(|w| (w.0, w.1)).collect();
    let (c, de, bl, ui, tv) = (CCU_BASE, DE_CLK, DE_BLEND, DE_UI6, TCON_TV0);
    let want = [
        // the PLLs: factors, enable, lock detector, output
        (c + 0x40, 0x0000_6202),
        (c + 0x40, 0x8000_6202),
        (c + 0x40, 0xa000_6202),
        (c + 0x40, 0xa800_6202),
        (c + 0x60, 0x0000_1800),
        (c + 0x60, 0x8000_1800),
        (c + 0x60, 0xa000_1800),
        (c + 0x60, 0xa800_1800),
        // per block: reset, clock, bus gate
        (c + 0x60c, 0x1_0000),
        (c + 0x600, 0x8000_0000),
        (c + 0x60c, 0x1_0001),
        (c + 0xb5c, 0x1_0000),
        (c + 0xb5c, 0x1_0001),
        (c + 0xb9c, 0x1_0000),
        (c + 0xb80, 0x8000_0003),
        (c + 0xb9c, 0x1_0001),
        (c + 0xb1c, 0x3_0000),
        (c + 0xb00, 0x8000_0003),
        (c + 0xb04, 0x8000_0000),
        (c + 0xb1c, 0x3_0001),
        (SRAM_C, 0),
        // mixer 0: reset, bus, module clock, the channel map, no layer, black
        (de, 1),
        (de + 8, 1),
        (de + 4, 1),
        (de + 0x24, 0x0010_0014),
        (de + 0x28, 0x980),
        (de + 0x2c, 0xa21),
        (DE_VI0, 0),
        (DE_UI6, 0),
        (DE_UI7, 0),
        (DE_TOP, 1),
        (DE_TOP + 0xc, 1),
        (bl + 0x88, 0),
        (bl, 1),
        (bl + 4, 0xff00_0000),
        (bl + 0x90, 0x0301_0301),
        (bl + 0x94, 0x0301_0301),
        (bl + 0x98, 0x0301_0301),
        (DE_TOP + 8, 0x02cf_04ff),
        (bl + 0x8c, 0x02cf_04ff),
        (bl + 0xfc, 0),
        // the TCON TOP, cleared first
        (TCON_TOP + 0x1c, 0),
        (TCON_TOP + 0x20, 0),
        (TCON_TOP + 0x1c, 2),
        (TCON_TOP + 0x20, 0x1000_0000),
        (TCON_TOP + 0x20, 0x1010_0000),
        // the TCON: off, the timing, the source, on
        (tv, 0),
        (tv + 4, 0),
        (tv + 8, 0),
        (tv + 0x8c, 0xffff_ffff),
        (tv + 0x90, 0x1c0),
        (tv + 0x94, 0x04ff_02cf),
        (tv + 0x98, 0x04ff_02cf),
        (tv + 0x9c, 0x04ff_02cf),
        (tv + 0xa0, 0x0671_0103),
        (tv + 0xa4, 0x05dc_0018),
        (tv + 0xa8, 0x0027_0004),
        (tv + 0x88, 0x0300_0000),
        (tv + 0x40, 0),
        (tv, 3),
        (tv, 0x8000_0003),
        (tv + 0x90, 0x8000_01c0),
        // the PHY's wrapper
        (0x0601_0004, 0x8000_0000),
        (0x0601_0004, 0x80c0_0000),
        // the layer, last: its attributes after its address, then the pipe
        (ui + 4, 0x02cf_04ff),
        (ui + 0x88, 0x02cf_04ff),
        (0x011c_4000, 0),
        (ui + 8, 0),
        (ui + 0xc, 5120),
        (ui + 0x10, FB),
        (ui, 0xff00_0401),
        (bl + 0xc, 0),
        (bl + 8, 0x02cf_04ff),
        (bl + 0x80, 1),
        (bl, 0x101),
    ];
    for (i, (got, want)) in w.iter().zip(&want).enumerate() {
        assert_eq!(got, want, "write {i}: {:#x} {:#x}, wanted {:#x} {:#x}", got.0, got.1, want.0, want.1);
    }
    assert_eq!(w.len(), want.len());
}

/// An image that shows what the GPU drew: the GPU's target, where the arena has it.
fn window(x: u32, y: u32) -> Show {
    Show::Window(
        de::Surface { pa: 0x6201_7000, pitch: 256, w: 64, h: 64, x, y, format: de::Format::Xbgr8888 },
        0x40_2000,
    )
}

/// A window differs from the full-screen layer in the layer's and pipe 0's
/// words and in the background's, and in no other write.
#[test]
fn a_window_is_the_layer_s_size_place_format_and_the_background() {
    for (mode, x, y, place) in [(HD720_60, 608, 328, 0x0148_0260), (FHD1080_60, 928, 508, 0x01fc_03a0)] {
        let writes = |show| {
            let m = DisplayModel::cold();
            let (r, stages, lines) = run(&m, &Config { mode, show, ..LAYER });
            assert!(r.is_ok(), "{r:?} {lines:#?}");
            assert_eq!(stages, (1..=stage::LAST).collect::<Vec<_>>());
            m.writes.take()
        };
        let (full, win) = (writes(LAYER.show), writes(window(x, y)));
        assert_eq!(full.len(), win.len());
        let changed: Vec<(usize, u32)> =
            full.iter().zip(&win).filter(|(a, b)| a != b).map(|(_, b)| (b.0, b.1)).collect();
        assert!(full.iter().zip(&win).all(|(a, b)| a.0 == b.0));
        let want = [
            (DE_BLEND + 0x88, 0x0040_2000),
            (DE_BLEND + 4, 0xff40_2000),
            (DE_UI6 + 4, 0x003f_003f),
            (DE_UI6 + 0x88, 0x003f_003f),
            (DE_UI6 + 0xc, 256),
            (DE_UI6 + 0x10, 0x6201_7000),
            (DE_UI6, 0xff00_0501),
            (DE_BLEND + 0xc, place),
            (DE_BLEND + 8, 0x003f_003f),
        ];
        assert_eq!(changed, want);
    }
}

#[test]
fn a_window_off_the_screen_is_refused_before_any_write() {
    let m = DisplayModel::cold();
    for show in [window(1217, 0), window(0, 657)] {
        assert_eq!(run(&m, &Config { show, ..LAYER }).0, Err(Failed { stage: 1, errno: -EINVAL }));
    }
    assert!(m.writes.borrow().is_empty());
}

/// The byte writes: the composer, the PHY's two passes, the video path, in
/// `dw_hdmi_setup`'s order.
#[test]
fn the_order_of_the_hdmi_writes() {
    let m = DisplayModel::cold();
    assert!(run(&m, &LAYER).0.is_ok());
    let w: Vec<(usize, u32)> = m.writes.borrow().iter().filter(|w| w.2 == 1).map(|w| (w.0 - HDMI, w.1)).collect();
    assert_eq!(w[0], (0x1000, 0x78));
    let phy = w.iter().position(|x| x.0 == 0x3027).unwrap();
    assert!(w[..phy].iter().all(|x| (0x1000..=0x100d).contains(&x.0)), "the composer alone comes before the PHY");
    assert_eq!(w[phy..phy + 2], [(0x3027, 0x08), (0x3028, 0x88)]);
    let reg = |r: u32, hi: u32, lo: u32| {
        [(0x0108, 0xff), (0x3021, r), (0x3022, hi), (0x3023, lo), (0x3026, 0x10), (0x0108, 2)]
    };
    let regs = [
        reg(0x06, 0, 0x72),
        reg(0x15, 0, 3),
        reg(0x10, 0, 0x13),
        reg(0x13, 0, 0),
        reg(0x17, 0, 6),
        reg(0x19, 0, 4),
        reg(0x09, 0x80, 0x19),
        reg(0x0e, 2, 0x90),
        reg(0x05, 0x80, 0),
    ];
    // from the reset pulse to the lock, the same in both passes
    let mut pass = vec![(0x4005, 1), (0x4005, 0), (0x4007, 1), (0x3001, 0x20), (0x3020, 0x69), (0x3001, 0)];
    pass.extend(regs.concat());
    let conf0 = |from: usize| w[from..].iter().take_while(|x| x.0 == 0x3000).map(|x| x.1).collect::<Vec<_>>();
    let mut at = phy + 2;
    for first in [[0x02, 0x02, 0x06, 0x06, 0x16, 0x36], [0x2e, 0x2e, 0x2e, 0x26, 0x36, 0x36]] {
        assert_eq!(conf0(at), first, "power down, then SVSRET");
        at += first.len();
        assert_eq!(w[at..at + pass.len()], pass);
        at += pass.len();
        assert_eq!(w[at..at + 2], [(0x3000, 0x3e), (0x3000, 0x2e)], "TXPWRON, then PDDQ released");
        at += 2;
    }
    let rest = &w[at..];
    assert_eq!(rest.iter().filter(|x| x.0 == 0x4001).map(|x| x.1).collect::<Vec<_>>(), [0x7e, 0x7c, 0x6c]);
    assert_eq!(rest[rest.len() - 2..], [(0x4002, 0xfd), (0x1000, 0x78)]);
    let first_of = |a: usize| rest.iter().position(|x| x.0 == a).unwrap();
    let order = [0x1011, 0x4001, 0x4004, 0x1019, 0x0801, 0x4100, 0x0200, 0x4002].map(first_of);
    assert!(order.is_sorted(), "{order:?}");
}

/// The converter's registers are not in the golden dump.
#[test]
fn the_converter_holds_full_to_limited() {
    let m = DisplayModel::cold();
    assert!(run(&m, &LAYER).0.is_ok());
    let row = |at: usize| (0..8).map(|i| m.peek(HDMI + at + i, 1) as u8).collect::<Vec<_>>();
    assert_eq!((m.peek(HDMI + 0x4100, 1), m.peek(HDMI + 0x4101, 1)), (0, 1));
    assert_eq!(row(0x4102), [0x1b, 0x7c, 0, 0, 0, 0, 0, 0x20]);
    assert_eq!(row(0x410a), [0, 0, 0x1b, 0x7c, 0, 0, 0, 0x20]);
    assert_eq!(row(0x4112), [0, 0, 0, 0, 0x1b, 0x7c, 0, 0x20]);
}

/// The model panics on an access to a closed block, so this is also the proof
/// that no stage's end leaves a state `off` cannot handle.
#[test]
fn off_from_every_stage_closes_everything_in_bounded_time() {
    for show in [LAYER.show, window(608, 328), PATTERN.show, LINK.show] {
        for stop_after in 1..=stage::LAST {
            let m = DisplayModel::cold();
            let (r, stages, _) = run(&m, &Config { show, stop_after, ..LAYER });
            if stages.last() == Some(&stop_after) && stop_after != stage::LAST {
                assert_eq!(r, Err(Failed { stage: stop_after, errno: -ECANCELED }));
            } else {
                assert!(r.is_ok());
            }
            let t = m.now_us.get();
            assert!(off(&Guard::new(&m), &mut TestHost::new(&m)));
            assert!(m.now_us.get() - t <= 35_000);
            assert_off(&m, &format!("{show:?} after stage {stop_after}"));
        }
    }
}

#[test]
fn off_takes_the_layer_first_and_waits_a_frame() {
    let m = DisplayModel::cold();
    assert!(run(&m, &LAYER).0.is_ok());
    m.writes.borrow_mut().clear();
    off(&Guard::new(&m), &mut TestHost::new(&m));
    let w = m.writes.borrow();
    let at = |a: usize, v: u32| w.iter().position(|x| (x.0, x.1) == (a, v)).unwrap_or_else(|| panic!("{a:#x} {v:#x}"));
    let order = [
        at(DE_UI6, 0),
        at(HDMI + 0x3000, 0x26),
        at(HDMI + 0x3000, 0x36),
        at(HDMI + 0x4001, 0x7f),
        at(TCON_TV0 + 0x90, 0x1c0),
        at(TCON_TV0, 3),
        at(TCON_TOP + 0x20, 0),
        at(DE_TOP, 0),
        at(DE_CLK, 0),
        at(CCU_BASE + 0xb1c, 0x3_0000),
        at(CCU_BASE + 0xb00, 3),
        at(CCU_BASE + 0xb1c, 0),
        at(CCU_BASE + 0x40, 0x3800_6202),
        at(CCU_BASE + 0x40, 0x0800_6202),
    ];
    assert!(order.is_sorted(), "{order:?}");
}

/// What Linux or U-Boot left running is turned off before anything is set up.
#[test]
fn a_hot_start_is_turned_off_first() {
    let m = DisplayModel::cold();
    assert!(run(&m, &Config { mode: FHD1080_60, ..LAYER }).0.is_ok());
    let (r, _, lines) = run(&m, &LAYER);
    assert!(r.unwrap().was_hot);
    assert!(lines.iter().any(|l| l.contains("off first")));
    assert_eq!(m.peek(TCON_TV0 + 0xa0, 4), 0x0671_0103);
}

#[test]
fn a_failure_names_its_stage_and_off_still_works() {
    let cases = [
        (Fault::PllNoLock(0x40), stage::PLL, ETIMEDOUT),
        (Fault::PllNoLock(0x60), stage::PLL, ETIMEDOUT),
        (Fault::CcuStuck(0xb1c), stage::CLOCKS, EIO),
        (Fault::CcuStuck(0xb80), stage::CLOCKS, EIO),
        (Fault::CcuStuck(0x60c), stage::CLOCKS, EIO),
        (Fault::DesignId(0), stage::CTRL_ID, ENODEV),
        (Fault::PhyNack(0x17), stage::PHY, EIO),
        (Fault::PhyI2cHangs, stage::PHY, ETIMEDOUT),
        (Fault::PhyNoLock, stage::PHY, ETIMEDOUT),
        (Fault::ScanStands, stage::CHECK, EIO),
    ];
    for (fault, stage, errno) in cases {
        let m = DisplayModel::cold();
        m.fault.set(fault);
        assert_eq!(run(&m, &LAYER).0, Err(Failed { stage, errno: -errno }), "{fault:?}");
        assert!(m.now_us.get() < 200_000, "{fault:?}: {} us", m.now_us.get());
        off(&Guard::new(&m), &mut TestHost::new(&m));
        assert_off(&m, &format!("{fault:?}"));
    }
}

#[test]
fn a_phy_that_does_not_unlock_is_powered_off_all_the_same() {
    let m = DisplayModel::cold();
    assert!(run(&m, &LAYER).0.is_ok());
    m.fault.set(Fault::PhyLockStuck);
    let t = m.now_us.get();
    assert!(!off(&Guard::new(&m), &mut TestHost::new(&m)));
    assert!(m.now_us.get() - t <= 35_000);
    assert_off(&m, "lock stuck");
}

#[test]
fn a_mode_without_clock_or_phy_values_is_refused_before_any_write() {
    let m = DisplayModel::cold();
    assert_eq!(run(&m, &Config { mode: WUXGA_60_RB, ..LAYER }).0, Err(Failed { stage: 1, errno: -EINVAL }));
    assert!(m.writes.borrow().is_empty());
}

/// The census and the dump of a cold board read the CCU, the SRAM's word and
/// nothing else, and write nothing.
#[test]
fn the_census_of_a_cold_board_touches_no_display_block() {
    let m = DisplayModel::cold();
    let mut h = TestHost::new(&m);
    let g = Guard::new(&m);
    assert!(!census(&g, &mut h));
    dump(&g, &mut h);
    assert!(m.writes.borrow().is_empty());
    assert_eq!(*m.pages.borrow(), [CCU_BASE, 0x0300_0000]);
    assert_eq!(h.lines.last().unwrap(), "0x03000004 4 syscfg_sram_c_owner 01000000");
}

/// Guard and model agree on every dumped register in every state the chain
/// goes through: what the guard lets pass the model allows, and what the
/// model allows the guard lets pass.
#[test]
fn the_guard_is_the_model_s_gates() {
    for stop_after in 1..=stage::LAST {
        let m = DisplayModel::cold();
        let _ = run(&m, &Config { stop_after, ..LAYER });
        let g = Guard::new(&m);
        for (addr, ..) in DUMP {
            let open = g.open(soc::block_of(addr).unwrap());
            assert_eq!(open, m.closed(addr).is_none(), "after stage {stop_after}: {addr:#x}");
        }
    }
    let m = DisplayModel::cold();
    let g = Guard::new(&m);
    g.write32(TCON_TV0, 1);
    assert_eq!((g.read8(HDMI), g.read32(0x0180_0000)), (0, 0));
    assert_eq!((g.refused(), g.refused()), (Some(TCON_TV0), None));
    assert!(m.writes.borrow().is_empty());
}

const BLANK: Config = Config { show: Show::Background(0x10_2030), ..LAYER };

/// No layer before the first flip, and then all of it.
#[test]
fn a_background_has_no_layer_until_the_first_flip() {
    let m = DisplayModel::cold();
    let (r, stages, _) = run(&m, &BLANK);
    assert!(r.is_ok());
    assert_eq!(stages, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14]);
    assert_eq!((m.peek(DE_UI6, 4), m.peek(DE_BLEND, 4), m.peek(DE_BLEND + 0x88, 4)), (0, 1, 0x10_2030));
    let s = shown(FB);
    let n = m.writes.borrow().len();
    assert!(flip_at(&m, &s, true, 3, |_| 0).is_ok());
    let got: Vec<_> = m.writes.borrow()[n + 1..].iter().map(|w| (w.0, w.1)).collect();
    let layer = DisplayModel::cold();
    assert!(run(&layer, &Config { show: Show::Window(s, 0x10_2030), ..LAYER }).0.is_ok());
    let all: Vec<_> = layer.writes.borrow().iter().map(|w| (w.0, w.1)).collect();
    assert!(all.windows(got.len()).any(|w| w == got), "the same writes as the chain's own layer stage");
}

fn shown(pa: u32) -> de::Surface {
    de::Surface { pa, pitch: 4096, w: 1024, h: 600, x: 128, y: 60, format: de::Format::Xbgr8888 }
}

/// The caller's loop: a look every `every_us`, `pause(n)` more before look n;
/// at most 60 ms.
fn flip_at(
    m: &DisplayModel,
    s: &de::Surface,
    whole: bool,
    every_us: u64,
    pause: impl Fn(u32) -> u64,
) -> Result<Blanking, i32> {
    let g = Guard::new(m);
    let mut b = flip_wait(&g, m.now_us.get());
    let end = m.now_us.get() + 60_000;
    for n in 0.. {
        m.now_us.set(m.now_us.get() + every_us + pause(n));
        match flip(&g, &mut b, m.now_us.get(), s, whole) {
            Err(e) if e == -EAGAIN && m.now_us.get() < end => (),
            r => return r.map(|()| b),
        }
    }
    unreachable!()
}

/// Wherever in the frame the wait begins, the address is written before the
/// display engine starts to read (28 lines at 720p, `TV_CTL_REG`), once, and
/// the wait is at most a frame.
#[test]
fn a_flip_is_in_the_blanking_from_every_phase() {
    for mode in [HD720_60, FHD1080_60] {
        let m = DisplayModel::cold();
        assert!(run(&m, &Config { mode, ..BLANK }).0.is_ok());
        for k in 0..400 {
            m.now_us.set(m.now_us.get() + 1_000 + 41 * k);
            let (n, t0, frame) = (m.writes.borrow().len(), m.now_us.get(), m.scan().0);
            let b = flip_at(&m, &shown(FB + 0x1000 * k as u32), false, 5, |_| 0).unwrap();
            assert!(b.line < 28 && b.late == 0, "{k}: {b:?}");
            assert_eq!(m.scan(), (frame + 1, b.line), "{k}: the next blanking");
            assert!(m.now_us.get() - t0 < 16_700, "{k}");
            let w: Vec<_> = m.writes.borrow()[n..].iter().map(|w| w.0).collect();
            assert_eq!(w, [TCON_TV0 + 4, DE_UI6 + 0x10], "{k}: the flag and the address alone");
        }
    }
}

/// A look that comes late (an interrupt, a thread) never writes into the
/// picture: that blanking is let go by.
#[test]
fn a_late_look_waits_for_the_next_blanking() {
    let mut late = 0;
    for start in 0..60 {
        let m = DisplayModel::cold();
        assert!(run(&m, &BLANK).0.is_ok());
        m.now_us.set(m.now_us.get() + 277 * start);
        // 3 ms away at one look: over the blanking for some of the starts
        let b = flip_at(&m, &shown(FB), false, 5, |n| if n == 1000 { 3_000 } else { 0 }).unwrap();
        assert!(b.line < 28, "{start}: {b:?}");
        late += b.late;
    }
    assert!(late > 0, "no start had the pause over a blanking");
    // looks always too far apart: no write at all
    let m = DisplayModel::cold();
    assert!(run(&m, &BLANK).0.is_ok());
    let n = m.writes.borrow().len();
    assert_eq!(flip_at(&m, &shown(FB), false, LOOK_US + 1, |_| 0), Err(-EAGAIN));
    assert!(m.writes.borrow()[n..].iter().all(|w| w.0 == TCON_TV0 + 4));
}

#[test]
fn a_flip_without_a_scan_or_a_display_writes_no_layer() {
    let m = DisplayModel::cold();
    assert!(run(&m, &BLANK).0.is_ok());
    m.fault.set(Fault::ScanStands);
    assert_eq!(flip_at(&m, &shown(FB), true, 5, |_| 0), Err(-EAGAIN));
    m.fault.set(Fault::None);
    off(&Guard::new(&m), &mut TestHost::new(&m));
    let n = m.writes.borrow().len();
    assert_eq!(flip_at(&m, &shown(FB), true, 5, |_| 0), Err(-EIO));
    assert_eq!(m.writes.borrow().len(), n);
}
