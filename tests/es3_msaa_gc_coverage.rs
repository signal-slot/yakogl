// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! HOST-ONLY: sample mask, alpha to coverage and glSampleCoverage on a draw
//! into a 4x framebuffer object and into a 1x one, through the GL API into the
//! real GC7000UL (Vivante) back end on the host (item gc-msaa-coverage-tests).
//! Nothing here ran on a board.
//!
//! The harness (stand-in OSAL, GPU model, recorders) is that of
//! `tests/common/gc_msaa_model.rs`. What is asserted is what the back end was
//! given per draw (`GlesDraw::samples`, `sample_mask`, `alpha_to_coverage`) and
//! the state it emits: the 4x draw's sample mask in the MSAA_ENABLES field of
//! GL_MULTI_SAMPLE_CONFIG, and alpha to coverage as its bit of PS_MSAA_CONFIG
//! with the dither table beside it. The GPU model does not apply coverage, so
//! these are register words, not pixels. A 4x renderbuffer is drawn in its
//! own samples (docs/notes/gc-tiled-storage.md): the back end adds no draw of
//! its own to a stream, so every draw counted here is the application's or a
//! clear.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_coverage
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]
#![allow(dead_code, unused_imports)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- GL helpers ------------------------------------------------------------ */

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/* ---- the coverage tests ----------------------------------------------------------- */

const MS_CONFIG: u32 = GC_GL_MULTI_SAMPLE_CONFIG;

/// The last write of `reg` in `w`.
fn last(w: &[(u32, u32)], reg: u32) -> Option<u32> {
    w.iter().rev().find(|(r, _)| *r == reg).map(|(_, v)| *v)
}

/// One whole-target draw of `RED` into the bound framebuffer: what the back
/// end was given and the register writes of the streams it kicked.
fn one_draw() -> (Seen, Vec<(u32, u32)>) {
    let mark = kicked();
    let s = draw(RED);
    (s, kicks_since(mark))
}

#[derive(Clone, Copy, Debug)]
enum Cov {
    Off,
    AlphaToCoverage,
    Half,
    HalfInverted,
}

fn set_cov(c: Cov) {
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
        glDisable(GL_SAMPLE_COVERAGE);
        glSampleCoverage(1.0, 0);
        match c {
            Cov::Off => {}
            Cov::AlphaToCoverage => glEnable(GL_SAMPLE_ALPHA_TO_COVERAGE),
            Cov::Half => {
                glEnable(GL_SAMPLE_COVERAGE);
                glSampleCoverage(0.5, 0);
            }
            Cov::HalfInverted => {
                glEnable(GL_SAMPLE_COVERAGE);
                glSampleCoverage(0.5, 1);
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// A draw into a 4x FBO under `c`; the model paints every sample (it does not
/// model coverage), so what is checked is the state, not the pixels.
fn draw4(c: Cov) -> (Seen, Vec<(u32, u32)>) {
    set_cov(c);
    expect_layers([all(BLACK8), all(RED8)]);
    clear(BLACK);
    let r = one_draw();
    ms_draws_since(0);
    r
}

#[test]
fn a_4x_draw_hands_the_back_end_the_sample_mask_and_alpha_to_coverage() {
    on_gc7000(|| {
        let _a = framebuffer(4, None).unwrap();
        for (c, mask, a2c) in [
            (Cov::Off, 0xf, false),
            (Cov::AlphaToCoverage, 0xf, true),
            (Cov::Half, 0x3, false),
            (Cov::HalfInverted, 0xc, false),
        ] {
            let (s, _) = draw4(c);
            assert_eq!(s.samples, 4, "{c:?}");
            assert_eq!((s.mask, s.a2c), (mask, a2c), "{c:?}");
        }
    });
}

/// PS_MSAA_CONFIG without alpha to coverage, and with it: Mesa's words
/// (etnaviv_blend.c `etna_blend_state_create`). Only alpha to coverage's
/// write mask is clear, so no other field is written.
const PS_PLAIN: u32 = 0xffff_6fff;
const PS_A2C: u32 = 0xffff_7fff;

/// The dither table's registers and Mesa's words (etnaviv_emit.c
/// `etna_emit_state`; the addresses are state_3d.xml.h's).
const DITHER: [(u32, u32); 8] = [
    (0x1060, 0x6e80_e680),
    (0x1064, 0x2ac4_2a4c),
    (0x1068, 0x15fb_5d3b),
    (0x106c, 0x9d73_91f7),
    (0x1070, 0x08e6_91f7),
    (0x1074, 0x4ca2_5d3b),
    (0x1078, 0xbf51_2a4c),
    (0x107c, 0x37d9_e680),
];

/// What `c` puts into GL_MULTI_SAMPLE_CONFIG (4x is 2, the enabled samples
/// are bits 7:4) and PS_MSAA_CONFIG.
fn want(c: Cov) -> (u32, u32) {
    match c {
        Cov::Off => (0xf2, PS_PLAIN),
        Cov::AlphaToCoverage => (0xf2, PS_A2C),
        Cov::Half => (0x32, PS_PLAIN),
        Cov::HalfInverted => (0xc2, PS_PLAIN),
    }
}

/// The coverage registers each DRAW_INSTANCED of the streams kicked since
/// `mark` runs with: (GL_MULTI_SAMPLE_CONFIG, PS_MSAA_CONFIG).
fn draws_since(mark: usize) -> Vec<(u32, u32)> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let regs = std::cell::RefCell::new((0u32, 0u32));
    let mut out = Vec::new();
    with_platform(|p| {
        for k in &p.kicks[mark..] {
            walk(
                k,
                |r, v| match r {
                    MS_CONFIG => regs.borrow_mut().0 = v,
                    GC_PS_MSAA_CONFIG => regs.borrow_mut().1 = v,
                    _ => {}
                },
                || out.push(*regs.borrow()),
            );
        }
    });
    out
}

/// A whole-target draw under `c`, left in the open stream.
fn queue_draw(c: Cov) {
    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];
    set_cov(c);
    // SAFETY: plain GL calls; `QUAD` is a static.
    unsafe {
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    assert_eq!(err(), GL_NO_ERROR);
}

#[test]
fn a_4x_draw_writes_its_sample_mask_and_alpha_to_coverage() {
    on_gc7000(|| {
        let _a = framebuffer(4, None).unwrap();
        for c in [Cov::Off, Cov::Half, Cov::HalfInverted, Cov::AlphaToCoverage] {
            /* and a plain draw after each */
            for c in [c, Cov::Off] {
                let (_, w) = draw4(c);
                let got = (last(&w, MS_CONFIG), last(&w, GC_PS_MSAA_CONFIG));
                let (ms, ps) = want(c);
                assert_eq!(got, (Some(ms), Some(ps)), "{c:?}: {got:x?}");
                let dither: Vec<_> = w.iter().copied().filter(|(r, _)| (0x1060..0x1080).contains(r)).collect();
                let table: &[(u32, u32)] = if matches!(c, Cov::AlphaToCoverage) { &DITHER } else { &[] };
                assert_eq!(dither, table, "{c:?}: the dither table");
            }
        }
    });
}

/// In one stream, where the registers keep their values from draw to draw: a
/// plain draw after each coverage state is plain again, and an equal state is
/// written once (dedup.rs keeps the group, dither table included).
#[test]
fn coverage_state_does_not_leak_into_the_next_draw_of_the_stream() {
    on_gc7000(|| {
        let _a = framebuffer(4, None).unwrap();
        let order = [
            Cov::Off,
            Cov::Half,
            Cov::Off,
            Cov::HalfInverted,
            Cov::Off,
            Cov::AlphaToCoverage,
            Cov::AlphaToCoverage,
            Cov::Off,
        ];
        expect_layers(std::iter::repeat_with(|| all(RED8)).take(order.len() + 1));
        set_cov(Cov::Off);
        draw(RED); /* links the program; the one draw of its stream */
        let mark = kicked();
        order.iter().for_each(|c| queue_draw(*c));
        let got = draws_since(mark);
        with_platform(|p| assert_eq!(p.kicks.len(), mark + 1, "one stream"));
        assert_eq!(got, order.map(want), "{got:x?}");
        let w = kicks_since(mark);
        let writes = w.iter().filter(|(r, _)| *r == MS_CONFIG).count();
        assert_eq!(writes, order.len() - 1, "the second of two equal draws writes no sample state");
        ms_draws_since(0);
    });
}

/// glClear writes every sample whatever the coverage state, also when it is
/// fused with a draw that has some.
#[test]
fn a_clear_under_coverage_state_writes_every_sample() {
    on_gc7000(|| {
        let _a = framebuffer(4, None).unwrap();
        for c in [Cov::Half, Cov::HalfInverted, Cov::AlphaToCoverage] {
            set_cov(c);
            expect_layers([all(BLACK8), all(RED8)]);
            let mark = kicked();
            clear(BLACK);
            draw(RED);
            let got = draws_since(mark);
            assert_eq!(got, [want(Cov::Off), want(c)], "{c:?}: the clear, then the draw: {got:x?}");
            ms_draws_since(0);
        }
    });
}

/// The first draw into a fresh 4x renderbuffer is the draw alone, under its
/// own coverage state: the samples are in the renderbuffer's storage from the
/// start, so the back end has nothing to load and puts no draw of its own
/// before it. (While the samples lived in a scratch, a reload draw came
/// first and had to write every sample whatever this state was; the samples
/// the mask leaves out now keep what the storage held, its zeros here.)
#[test]
fn the_first_draw_with_coverage_state_has_no_draw_before_it() {
    on_gc7000(|| {
        for c in [Cov::Half, Cov::HalfInverted, Cov::AlphaToCoverage] {
            let a = framebuffer(4, None).unwrap();
            let own = samples_of(a.colour);
            set_cov(c);
            expect_layers([all(RED8)]);
            let (mark, d) = (kicked(), ms_draws());
            assert_in_place(&draw(RED), own, "the first draw");
            let got = draws_since(mark);
            assert_eq!(got, [want(c)], "{c:?}: the draw alone: {got:x?}");
            assert_eq!(ms_draws_since(d), [own], "{c:?}: into the storage");
            assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "{c:?}: no scratch");
        }
    });
}

/// A 1x draw right after a 4x one with alpha to coverage runs without it.
#[test]
fn a_1x_draw_after_alpha_to_coverage_runs_without_it() {
    on_gc7000(|| {
        let ms = framebuffer(4, None).unwrap();
        let single = framebuffer(0, None).unwrap();
        bind(ms.fb);
        expect_layers([all(RED8), all(RED8)]);
        draw(RED); /* the 4x target's first draw, alone in its stream */
        bind(single.fb);
        draw(RED);
        bind(ms.fb);
        let mark = kicked();
        queue_draw(Cov::AlphaToCoverage);
        bind(single.fb);
        queue_draw(Cov::AlphaToCoverage);
        let got = draws_since(mark);
        assert_eq!(got, [(0xf2, PS_A2C), (0xf0, PS_PLAIN)], "{got:x?}");
        ms_draws_since(0);
    });
}

#[test]
fn a_1x_draw_ignores_the_coverage_state_and_emits_the_same_stream() {
    on_gc7000(|| {
        let _a = framebuffer(0, None).unwrap();
        let start = kicked();
        let ms0 = ms_draws();
        set_cov(Cov::Off);
        one_draw(); /* the first draw also writes the one-time state */
        let (s0, base) = one_draw();
        assert!(s0.samples <= 1);
        /* the registers that differ between plain draws: upload addresses */
        let mut moving = std::collections::BTreeSet::new();
        for _ in 0..4 {
            let (_, w) = one_draw();
            assert_eq!(w.len(), base.len());
            moving.extend(w.iter().zip(&base).filter(|(a, b)| a != b).map(|(a, _)| a.0));
        }
        for reg in [MS_CONFIG, GC_PS_MSAA_CONFIG, GC_PE_COLOR_FORMAT, GC_RS_CONFIG] {
            assert!(!moving.contains(&reg), "register {reg:#x} is no upload address");
        }
        let fixed = |w: &[(u32, u32)]| -> Vec<(u32, Option<u32>)> {
            w.iter().map(|&(r, v)| (r, (!moving.contains(&r)).then_some(v))).collect()
        };
        for c in [Cov::AlphaToCoverage, Cov::Half, Cov::HalfInverted] {
            set_cov(c);
            let (s, w) = one_draw();
            assert!(s.samples <= 1, "{c:?}");
            assert_eq!((s.mask, s.a2c), (0xf, false), "{c:?}: coverage is ignored on a 1x target");
            assert_eq!(fixed(&w), fixed(&base), "{c:?}: the same writes in the same order");
            assert_eq!(ms_draws(), ms0, "{c:?}: no draw into an image of 4x samples");
            let cfg = last(&w, MS_CONFIG).expect("the sample configuration is written");
            assert_eq!(cfg & 3, GC_MSAA_SAMPLES_NONE, "{c:?}");
        }
        assert!(!downsamples(&kicks_since(start)), "no RS resolve for a 1x target");
    });
}
