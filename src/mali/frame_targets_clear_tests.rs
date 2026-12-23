// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A masked or scissored colour clear of some targets of a frame of
//! several, or one after a draw (gl_test case 245 mrt4, part 4: four RGBA8
//! draw buffers, a frame drawn and finished, then glScissor(16, 16, 32, 32)
//! and glClearBufferfv(GL_COLOR, 3, magenta)). The back end draws it as a
//! clear quad of the clear program of the frame's slot count
//! ([`CLEAR_FS_MRT`]: the colour into every output, as Mesa's clear shader
//! after panfrost's `nir_lower_fragcolor`, pan_shader.c:320, 559), each
//! target's mask the clear's on the draw buffers it names and 0 on the
//! others (st/mesa's `clear_with_quad`, st_cb_clear.c:194-243). A target of
//! mask 0 has its blend descriptor off (`panfrost_emit_blend`,
//! pan_cmdstream.c:298-307) and stays in the render target mask
//! (`outputs_written & fb_rt_mask`, pan_csf.c:1641-1644); the draw then
//! takes no forward pixel kill (`rt_mask & ~rt_written`,
//! pan_cmdstream.h:98-112) and no overdraw alpha 1
//! (`panfrost_overdraw_alpha`, :124-139).
//!
//! Pinned here: the quad's blend descriptors, render target mask, DCD0
//! flags and scissor box through the back end on the host mock, for the
//! case 245 sequence, a clear in the frame of its draw, a masked clear of
//! two targets, GL_NONE slots, and what stays refused (an integer target
//! the quad reaches, a 4x frame the quad opens, a build without the
//! programs).
//!
//! Gate: the Mali test row (tools/mali/gate.env, `MALI_TEST_SOURCES` entry
//! src/mali) and the mali lib row of src/mali/check.rows (this crate's
//! --lib tests, report-es2); a module under src/ declares no row of its own.

/* the word readers serve the tests a report-es2 build leaves out (it has
 * no clear program of several outputs) */
#![cfg_attr(feature = "report-es2", allow(dead_code))]

use super::tests::{target, triangle, with, with_programs, Rig, TRI_FS, TRI_VS, VERTICES};
use super::*;
use crate::mali::cs::Instr;
use crate::mali::frame_drawbuf0_tests::{internal, is_off};
use crate::mali::genxml::v10::{Blend, BlendEquation, BlendMode, DcdFlags0, DcdFlags1, Scissor};
use std::collections::BTreeMap;

/// One draw buffer's 64x64 surface of `format` at `t + k * 0x4000`.
fn at(t: u64, k: u64, format: u8) -> backend::GlesDrawTarget {
    backend::GlesDrawTarget { gpu: t + k * 0x4000, w: 64, h: 64, format, out_shift: 0 }
}

/// The GL core's whole clear of `slots` (`slots[s]`: draw buffer s,
/// `Some(a)` attachment a in RGBA8, `None` GL_NONE), no draw.
fn listed_clear(t: u64, slots: &[Option<u64>]) -> GlesDraw {
    let mut d = triangle(t, &VERTICES);
    let lead = slots.iter().take_while(|s| s.is_none()).count();
    let last = slots.iter().rposition(Option::is_some).expect("a target");
    for (k, s) in slots[lead..=last].iter().enumerate() {
        d.targets[k] = s.map_or(backend::GlesDrawTarget::ZERO, |a| at(t, a, backend::GLES_SURF_RGBA8888));
    }
    d.targets[0].out_shift = lead as u8;
    d.target_gpu = d.targets[0].gpu;
    d.num_targets = (last - lead + 1) as u8;
    d.index_count = 0;
    d.clear_rgba = [0.5, 0.5, 0.5, 1.0];
    d
}

/// The four RGBA8 draw buffers of case 245 (`glDrawBuffers(4, all)`).
const ALL4: [Option<u64>; 4] = [Some(0), Some(1), Some(2), Some(3)];
const MAGENTA: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// `clear` as glClearBufferfv(GL_COLOR, k) of draw buffers `buffers` (bit
/// k) in magenta, inside glScissor(16, 16, 32, 32).
fn scissored(clear: &GlesDraw, buffers: u8) -> GlesDraw {
    let mut q = *clear;
    (q.clear_target_mask, q.clear_rgba) = (buffers, MAGENTA);
    (q.clear_quad, q.scissor, q.scissor_rect) = (true, true, [16, 16, 32, 32]);
    q
}

fn draw_of(clear: &GlesDraw, vs: &ShcShader, fs: &ShcShader) -> GlesDraw {
    let mut d = *clear;
    (d.vs, d.fs, d.index_count, d.do_clear) = (vs, fs, 6, false);
    d
}

/// The registers the moves before each `RUN_IDVS` of `words` left, one map
/// a draw, in order.
fn draws(words: &[u64]) -> Vec<BTreeMap<u32, u32>> {
    let mut r = BTreeMap::new();
    let mut out = Vec::new();
    for &w in words {
        match Instr::decode(w) {
            Ok(Instr::Move48(m)) => {
                r.insert(m.destination, m.immediate as u32);
                r.insert(m.destination + 1, (m.immediate >> 32) as u32);
            }
            Ok(Instr::Move32(m)) => {
                r.insert(m.destination, m.immediate);
            }
            Ok(Instr::RunIdvs(_)) => out.push(r.clone()),
            _ => {}
        }
    }
    out
}

/// What one draw of a submitted frame wrote.
struct Quad {
    blends: Vec<Vec<u8>>,
    dcd0: DcdFlags0,
    dcd1: DcdFlags1,
    scissor: Scissor,
}

impl Quad {
    /// Draw `n` of the last frame submitted since `before` submits.
    fn of(before: usize, n: usize) -> Quad {
        let stream = with(|m| m.submits[before..].last().expect("a frame").1.clone());
        let all = draws(&stream);
        let r = &all[n];
        let d50 = u64::from(r[&50]) | u64::from(r[&51]) << 32;
        let blends =
            (0..d50 & 63).map(|s| with(|m| m.read((d50 & !63) + s * Blend::LENGTH as u64, Blend::LENGTH))).collect();
        let scissor = u64::from(r[&42]) | u64::from(r[&43]) << 32;
        Quad {
            blends,
            dcd0: DcdFlags0::unpack(&r[&57].to_le_bytes()).unwrap(),
            dcd1: DcdFlags1::unpack(&r[&58].to_le_bytes()).unwrap(),
            scissor: Scissor::unpack(&scissor.to_le_bytes()).unwrap(),
        }
    }

    fn draw_count(before: usize) -> usize {
        draws(&with(|m| m.submits[before..].last().expect("a frame").1.clone())).len()
    }

    /// Slot `s` writes `mask` into RT `s`: enabled, the equation's mask,
    /// `mode`, the destination loaded when `load`.
    fn assert_writes(&self, s: usize, mask: u32, mode: BlendMode, load: bool, what: &str) {
        let b = &self.blends[s];
        assert!(b[1] & 0x2 != 0, "{what}: slot {s} is enabled: {b:02x?}");
        assert_eq!(internal(b).fixed_function.rt, s as u32, "{what}: slot {s} writes RT {s}");
        assert_eq!(internal(b).mode, mode, "{what}: slot {s}'s mode");
        let eq = BlendEquation::unpack(&b[4..8].try_into().unwrap()).unwrap();
        assert_eq!(eq.color_mask, mask, "{what}: slot {s}'s channels");
        assert_eq!(b[0] & 1 != 0, load, "{what}: slot {s} loads the destination");
    }

    fn assert_off(&self, s: usize, what: &str) {
        assert!(is_off(&self.blends[s]), "{what}: slot {s} is off: {:02x?}", self.blends[s]);
    }
}

/// The backend's state, for one statement at a time.
fn g() -> &'static mut MaliState {
    // SAFETY: the rig serialises the backend; each caller holds the
    // reference for one short statement.
    unsafe { STATE.get() }
}

fn fresh() {
    let _ = mali_finish();
    g().open = None;
    g().planes = [NO_PLANE; PLANES];
}

/// gl_test 245 part 4: a whole clear of the four draw buffers, a draw,
/// glFinish; then the scissored glClearBufferfv of draw buffer 3 opens a
/// frame from the four old images and draws one quad of the four-output
/// clear program: slots 0-2 off, slot 3 opaque into RT 3, every slot in the
/// render target mask, no forward pixel kill, no overdraw alpha 1, the
/// scissor its box.
#[test]
#[cfg(not(feature = "report-es2"))]
fn gl_test_245_s_scissored_clear_of_draw_buffer_3_writes_its_slot_alone() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let p = g().clear_programs_mrt[2];
    assert!(p.built, "the four-output clear program builds");
    assert_eq!(MaliShader::of(&p.fs).map(|r| r.colour_outputs), Some(0b1111), "one output a slot");
    assert!(g().clear_programs_mrt.iter().all(|p| p.built), "two, three and four outputs");
    let t = target();
    with_programs(TRI_VS, TRI_FS, |vs, fs| {
        fresh();
        let clear = listed_clear(t, &ALL4);
        assert_eq!(record_in(g(), &clear), Ok(()));
        assert_eq!(record_in(g(), &draw_of(&clear, vs, fs)), Ok(()));
        assert_eq!(mali_finish(), 0);

        let before = with(|m| m.submits.len());
        assert_eq!(record_in(g(), &scissored(&clear, 0b1000)), Ok(()), "part 4's clear is built");
        let o = g().open.expect("an open frame");
        assert_eq!(o.frame.preloaded(), 0b1111, "every target starts from its old image");
        assert_eq!(o.frame.draws, 1, "one quad");
        assert_eq!(mali_flush(), 0);
        assert_eq!(Quad::draw_count(before), 1);
        let q = Quad::of(before, 0);
        let what = "part 4";
        assert_eq!(q.blends.len(), 4, "a descriptor a slot");
        for s in 0..3 {
            q.assert_off(s, what);
        }
        q.assert_writes(3, 0xf, BlendMode::OPAQUE, false, what);
        assert_eq!(q.dcd1.render_target_mask, 0b1111, "the targets the blend leaves alone stay in the mask");
        assert!(!q.dcd0.allow_forward_pixel_to_kill, "three targets are not written");
        assert!(q.dcd0.overdraw_alpha0);
        assert!(!q.dcd0.overdraw_alpha1, "a backed target's blend is off");
        let s = q.scissor;
        assert_eq!(
            (s.scissor_minimum_x, s.scissor_minimum_y, s.scissor_maximum_x, s.scissor_maximum_y),
            (16, 16, 47, 47),
            "the quad is the scissor's"
        );
    });
    fresh();
}

/// A scissored clear of one draw buffer, and a whole clear of every one,
/// in the frame of the draw before it: a quad after the draw, the draw's
/// own words as before (every slot written, opaque, forward pixel kill and
/// overdraw alpha 1 on).
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_clear_after_a_draw_in_its_frame_is_a_quad_into_the_targets_it_names() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let t = target();
    with_programs(TRI_VS, TRI_FS, |vs, fs| {
        fresh();
        let clear = listed_clear(t, &ALL4);
        let before = with(|m| m.submits.len());
        assert_eq!(record_in(g(), &clear), Ok(()));
        assert_eq!(record_in(g(), &draw_of(&clear, vs, fs)), Ok(()));
        assert_eq!(record_in(g(), &scissored(&clear, 0b0010)), Ok(()), "draw buffer 1 after the draw");
        let mut whole = clear;
        whole.clear_rgba = MAGENTA;
        assert_eq!(record_in(g(), &whole), Ok(()), "a whole clear after the draw");
        assert_eq!(g().open.map(|o| o.frame.draws), Some(3));
        assert_eq!(mali_flush(), 0);
        assert_eq!(Quad::draw_count(before), 3);

        let d = Quad::of(before, 0);
        for s in 0..4 {
            d.assert_writes(s, 0xf, BlendMode::OPAQUE, false, "the draw");
        }
        assert!(d.dcd0.allow_forward_pixel_to_kill && d.dcd0.overdraw_alpha1, "the draw writes every target");

        let q = Quad::of(before, 1);
        for s in [0, 2, 3] {
            q.assert_off(s, "draw buffer 1");
        }
        q.assert_writes(1, 0xf, BlendMode::OPAQUE, false, "draw buffer 1");
        assert_eq!(q.dcd1.render_target_mask, 0b1111);
        assert!(!q.dcd0.allow_forward_pixel_to_kill && !q.dcd0.overdraw_alpha1);

        let w = Quad::of(before, 2);
        for s in 0..4 {
            w.assert_writes(s, 0xf, BlendMode::OPAQUE, false, "the whole clear");
        }
        assert!(w.dcd0.allow_forward_pixel_to_kill && w.dcd0.overdraw_alpha1, "every target written");
    });
    fresh();
}

/// glColorMask(R) and glClear of two draw buffers, then of draw buffers 1
/// and 2 of four: each named target's descriptor writes red alone, reads
/// its destination, in fixed function; the others are off.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_masked_clear_of_two_targets_writes_their_channels() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let t = target();
    with_programs(TRI_VS, TRI_FS, |_, _| {
        for (slots, buffers, written) in [(&ALL4[..2], 0u8, 0b11u8), (&ALL4[..], 0b0110, 0b0110)] {
            fresh();
            let mut masked = listed_clear(t, slots);
            (masked.clear_color_mask, masked.clear_target_mask, masked.clear_rgba) = (0x1, buffers, MAGENTA);
            let before = with(|m| m.submits.len());
            assert_eq!(record_in(g(), &masked), Ok(()), "{slots:?}: the masked clear is built");
            assert_eq!(g().open.map(|o| o.frame.preloaded()), Some((1 << slots.len()) - 1));
            assert_eq!(mali_flush(), 0);
            let q = Quad::of(before, 0);
            assert_eq!(q.blends.len(), slots.len());
            for s in 0..slots.len() {
                if written >> s & 1 != 0 {
                    q.assert_writes(s, 0x1, BlendMode::FIXED_FUNCTION, true, "masked");
                } else {
                    q.assert_off(s, "masked");
                }
            }
            assert_eq!(q.dcd1.render_target_mask, (1 << slots.len()) - 1);
            assert!(!q.dcd0.allow_forward_pixel_to_kill, "{slots:?}: the destination is read");
            assert_eq!(q.dcd0.overdraw_alpha1, written.count_ones() as usize == slots.len());
        }
    });
    fresh();
}

/// A scissored clear with GL_NONE draw buffers: {ATT0, NONE, ATT2, ATT3}
/// of draw buffer 2, and {NONE, ATT1} (draw buffer 0 GL_NONE) of every
/// one. The empty slot's descriptor is off and out of the render target
/// mask; the program is the one of the slot count.
#[test]
#[cfg(not(feature = "report-es2"))]
fn a_quad_clear_with_gl_none_draw_buffers_leaves_their_slots_empty() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let t = target();
    with_programs(TRI_VS, TRI_FS, |_, _| {
        /* the GL core's mask counts the draw buffers after the leading
         * GL_NONE ones: bit 2 is {ATT0, NONE, ATT2, ATT3}'s draw buffer 2 */
        let gap = [Some(0), None, Some(2), Some(3)];
        let shifted = [None, Some(1)];
        for (slots, buffers, written, rt_mask) in
            [(&gap[..], 0b0100u8, 0b0100usize, 0b1101u32), (&shifted[..], 0, 0b10, 0b10)]
        {
            fresh();
            let q = scissored(&listed_clear(t, slots), buffers);
            let before = with(|m| m.submits.len());
            assert_eq!(record_in(g(), &q), Ok(()), "{slots:?}: built");
            assert_eq!(mali_flush(), 0);
            let quad = Quad::of(before, 0);
            assert_eq!(quad.blends.len(), slots.len(), "{slots:?}: an output a slot");
            for s in 0..slots.len() {
                if written >> s & 1 != 0 {
                    quad.assert_writes(s, 0xf, BlendMode::OPAQUE, false, "GL_NONE slots");
                } else {
                    quad.assert_off(s, "GL_NONE slots");
                }
            }
            assert_eq!(quad.dcd1.render_target_mask, rt_mask, "{slots:?}: the empty slots are out");
        }
    });
    fresh();
}

/// What stays refused: a quad that reaches an integer target (the
/// program stores fp32; one that leaves it alone is built), a 4x frame of
/// several the quad opens from the old images, and a build without the
/// programs of several outputs (a report-es2 build's is pinned in
/// backend_tests.rs).
#[test]
fn what_the_quad_of_several_targets_still_refuses() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let t = target();
    with_programs(TRI_VS, TRI_FS, |_, _| {
        let mut clear = listed_clear(t, &ALL4[..2]);
        clear.targets[1] = at(t, 1, backend::GLES_SURF_RGBA32I);
        fresh();
        assert_eq!(record_in(g(), &clear), Ok(()), "a whole clear of RGBA8 and RGBA32I");
        let into_int = record_in(g(), &scissored(&clear, 0b10));
        let beside_int = record_in(g(), &scissored(&clear, 0b01));
        if cfg!(feature = "report-es2") {
            let refused = Err(Fail::Frame(FrameError::NotBuilt(NOT_BUILT_TARGETS_CLEAR)));
            assert_eq!((&into_int, &beside_int), (&refused, &refused));
        } else {
            assert_eq!(into_int, Err(Fail::Frame(FrameError::NotBuilt(NOT_BUILT_INT_LOAD))), "into RGBA32I");
            assert_eq!(beside_int, Ok(()), "into the RGBA8 target beside it");
        }

        fresh();
        let mut msaa = scissored(&listed_clear(t, &ALL4[..2]), 0b10);
        msaa.samples = 4;
        let got = record_in(g(), &msaa);
        let want = if cfg!(feature = "report-es2") { NOT_BUILT_TARGETS_CLEAR } else { NOT_BUILT_TARGETS_PRELOAD };
        assert_eq!(got, Err(Fail::Frame(FrameError::NotBuilt(want))), "a 4x frame the quad opens");

        fresh();
        let programs = g().clear_programs_mrt;
        g().clear_programs_mrt = [NO_CLEAR_PROGRAM; DRAW_TARGETS - 1];
        let none = record_in(g(), &scissored(&listed_clear(t, &ALL4), 0b1000));
        let shifted = record_in(g(), &scissored(&listed_clear(t, &[None, Some(1)]), 0));
        g().clear_programs_mrt = programs;
        assert_eq!(none, Err(Fail::Frame(FrameError::NotBuilt(NOT_BUILT_TARGETS_CLEAR))));
        assert_eq!(shifted, Err(Fail::Frame(FrameError::NotBuilt(NOT_BUILT_SHIFTED_CLEAR))));
    });
    fresh();
}
