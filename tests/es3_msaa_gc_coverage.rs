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
//! these are register words, not pixels.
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

/* ---- GL helpers ------------------------------------------------------------ */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn clear_errors() {
    while err() != GL_NO_ERROR {}
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

/// Use a program writing the constant `rgba`.
fn colour_program(rgba: [f32; 4]) {
    const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:?}, {:?}, {:?}, {:?}); }}\n",
        rgba[0], rgba[1], rgba[2], rgba[3]
    );
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, &fs));
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed");
        glUseProgram(p);
    }
}

/// The error of `glRenderbufferStorageMultisample(.., samples, format, SIZE, SIZE)`
/// on a fresh renderbuffer, and the renderbuffer.
fn storage(samples: GLsizei, format: GLenum) -> (GLenum, GLuint) {
    let mut rb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
    }
    clear_errors();
    // SAFETY: a plain GL call.
    unsafe { glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, SIZE as GLsizei, SIZE as GLsizei) };
    (err(), rb)
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
    v
}

fn internalformat(format: GLenum, pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, pname, 1, &mut v) };
    assert_eq!(err(), GL_NO_ERROR);
    v
}

struct Fbo {
    fb: GLuint,
    colour: GLuint,
    depth: Option<GLuint>,
}

/// A bound `SIZE` x `SIZE` framebuffer with a `colour_format` renderbuffer of
/// `samples` and, when `depth` names a format, a depth renderbuffer of the
/// same count. A storage error comes back as `Err(error)`.
fn framebuffer_of(samples: GLsizei, colour_format: GLenum, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    let (e, colour) = storage(samples, colour_format);
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, colour) };
    let depth = match depth {
        Some(f) => {
            let (e, rb) = storage(samples, f);
            if e != GL_NO_ERROR {
                return Err(e);
            }
            let attach = if f == GL_DEPTH24_STENCIL8 { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_DEPTH_ATTACHMENT };
            // SAFETY: a renderbuffer this test made.
            unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attach, GL_RENDERBUFFER, rb) };
            Some(rb)
        }
        None => None,
    };
    // SAFETY: a plain GL call.
    let status = unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "samples {samples}");
    Ok(Fbo { fb, colour, depth })
}

/// [`framebuffer_of`] with an RGBA8 colour renderbuffer.
fn framebuffer(samples: GLsizei, depth: Option<GLenum>) -> Result<Fbo, GLenum> {
    framebuffer_of(samples, GL_RGBA8, depth)
}

/// Draw the quad `[left, right] x [-1, 1]` at depth `z` in `rgba` and hand
/// back what the back end was given for it. The NDC x of pixel edge `px` is
/// `px / SIZE * 2 - 1`.
fn draw_quad(left: f32, right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    let quad = [left, -1.0, z, 1.0, right, -1.0, z, 1.0, left, 1.0, z, 1.0, right, 1.0, z, 1.0];
    colour_program(rgba);
    SEEN.lock().unwrap().clear();
    // SAFETY: plain GL calls; `quad` outlives the finish.
    unsafe {
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, quad.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let s = core::mem::take(&mut *SEEN.lock().unwrap());
    s.into_iter().rev().find(|s| s.draws).expect("the draw reached the back end")
}

/// Draw the quad `[-1, right] x [-1, 1]` (see [`draw_quad`]).
fn draw_left_of(right: f32, z: f32, rgba: [f32; 4]) -> Seen {
    draw_quad(-1.0, right, z, rgba)
}

/// A whole-target draw of `rgba`.
fn draw(rgba: [f32; 4]) -> Seen {
    draw_left_of(1.0, 0.5, rgba)
}

fn clear(rgba: [f32; 4]) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(rgba[0], rgba[1], rgba[2], rgba[3]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
}

/// Resolve blit of `read` into a fresh single-sample framebuffer of the same
/// size (with a depth/stencil renderbuffer), `mask` as the buffers; the GL
/// error and the target, left bound as the read framebuffer.
fn resolve_blit(read: &Fbo, mask: GLbitfield) -> (GLenum, Fbo) {
    let dst = framebuffer(0, Some(GL_DEPTH24_STENCIL8)).expect("a single-sample target");
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
    }
    clear_errors();
    let n = SIZE as GLint;
    // SAFETY: a plain GL call.
    unsafe { glBlitFramebuffer(0, 0, n, n, 0, 0, n, n, mask, GL_NEAREST) };
    let e = err();
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
    (e, dst)
}

/// RGBA8 of pixel (`x`, 8) of the bound read framebuffer.
fn pixel(x: i32) -> [u8; 4] {
    let mut p = [0xeeu8; 4];
    // SAFETY: four writable bytes.
    unsafe { glReadPixels(x, 8, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void) };
    p
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/* ---- msaa-fbo: 4x framebuffer objects ----------------------------------------- */

/// The pixel `[r, g, b, a]` lies within one step of `want` on each channel
/// (the RS's rounding of an average of two is a board fact).
fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
}

const RED8: [u8; 4] = [255, 0, 0, 255];

const BLUE8: [u8; 4] = [0, 0, 255, 255];

const BLACK8: [u8; 4] = [0, 0, 0, 255];

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

fn bind(fb: GLuint) {
    // SAFETY: a framebuffer this test made, or 0 (the window).
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
}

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
        expect_layers(std::iter::repeat_with(|| all(RED8)).take(order.len() + 2));
        set_cov(Cov::Off);
        draw(RED); /* links the program; the target's reload comes before it */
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

/// The back end's own draw that loads a 4x target's samples from its storage
/// writes every sample, whatever the coverage state of the draw it precedes.
#[test]
fn the_reload_before_a_draw_with_coverage_state_writes_every_sample() {
    on_gc7000(|| {
        for c in [Cov::Half, Cov::HalfInverted, Cov::AlphaToCoverage] {
            let _a = framebuffer(4, None).unwrap();
            set_cov(c);
            expect_layers([all(BLACK8), all(RED8)]);
            let mark = kicked();
            draw(RED);
            let got = draws_since(mark);
            assert_eq!(got, [want(Cov::Off), want(c)], "{c:?}: the reload, then the draw: {got:x?}");
            ms_draws_since(0);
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
        expect_layers([all(BLACK8), all(RED8), all(RED8)]);
        draw(RED); /* after the target's reload */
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
            assert_eq!(ms_draws(), ms0, "{c:?}: no draw into a 4x scratch");
            let cfg = last(&w, MS_CONFIG).expect("the sample configuration is written");
            assert_eq!(cfg & 3, GC_MSAA_SAMPLES_NONE, "{c:?}");
        }
        assert!(!downsamples(&kicks_since(start)), "no RS resolve for a 1x target");
    });
}
