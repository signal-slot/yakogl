// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Draws that alternate between a 4x framebuffer object, a 1x one and the
//! window on the GC7000UL (i.MX8MP), through the GL API into the Vivante back
//! end, on the host (item gc-msaa-switch-tests). Colour only.
//!
//! The stand-in OSAL and its GPU model are those of
//! `tests/common/gc_msaa_model.rs` (read its module doc): the real
//! `yakogl_backend_vivante` runs on host memory, a draw into a 4x
//! renderbuffer's own supertiled samples takes the next queued [`Layer`], and
//! the RS 2x2 downsample of the GL core's resolve blit averages the samples
//! into a temporary the blit copies from. Leaving a 4x framebuffer resolves
//! nothing: its samples stay in its storage, and the next draw into it draws
//! on in them. A single-sample draw (the 1x FBO, the window) is not modelled:
//! such a target is checked by what the back end was given (`samples`, target
//! address, identity), by the kicks (no 4x draw, no RS resolve) and by its
//! storage staying what it was.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,msaa-fbo --test es3_msaa_gc_switch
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
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::types::*;
use yakogl::vivante::regs::*;

#[path = "common/gc_msaa_model.rs"]
mod gc_msaa_model;
use gc_msaa_model::*;
#[path = "common/gc_msaa_gl.rs"]
mod gc_msaa_gl;
use gc_msaa_gl::*;

/* ---- the switch tests --------------------------------------------------------- */

const GREEN8: [u8; 4] = [0, 255, 0, 255];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// A draw that must reach the back end single-sampled: no layer is queued, so
/// a 4x draw here would fail the model; the target it names is returned.
fn draw_single(rgba: [f32; 4]) -> Seen {
    let s = draw(rgba);
    assert_eq!(s.samples, 1, "a single-sample target is drawn single-sampled");
    s
}

/// The pixel (8, 8) of `fb`'s storage, read through the GL core.
fn read_at(fb: GLuint) -> [u8; 4] {
    // SAFETY: a framebuffer this test made.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, fb) };
    pixel(8)
}

/// One pass of the sequence: 4x (clear black, left of pixel 8's edge in `a`),
/// 1x (`b`), the window (`b`), then the 4x one again (right of the edge in
/// `b`), and its resolve blit. No switch resolves anything: the one resolve
/// is the blit's. Returns A's edge pixel after the blit.
fn pass(a: &Fbo, one: &Fbo, left: ([f32; 4], [u8; 4]), right: ([f32; 4], [u8; 4])) -> Seen4 {
    let (d, r) = (ms_draws(), resolves());
    let own = samples_of(a.colour);

    /* 4x: a whole clear, then the left half */
    bind(a.fb);
    assert_eq!(geti(GL_SAMPLES), 4);
    expect_layers([all(BLACK8), left_half_edge(left.1)]);
    clear(BLACK);
    let sa = draw_left_of(HALF_EDGE_X, 0.5, left.0);
    assert_in_place(&sa, own, "A");
    assert_eq!(ms_draws_since(d), [own, own], "the clear and the draw, into A's own samples");
    assert_eq!(yakogl::vivante::msaa_fbo::slots(), 0, "A keeps no scratch");

    /* 1x: no 4x draw, no resolve */
    bind(one.fb);
    assert_eq!(geti(GL_SAMPLES), 0);
    let d1 = ms_draws();
    let sb = draw_single(GREEN);
    assert_eq!(ms_draws_since(d1), Vec::<u64>::new(), "the 1x draw is not a 4x draw");
    assert_ne!(sb.targets[0].0, sa.targets[0].0, "its own storage");
    assert_ne!(sb.ident, sa.ident, "its own identity");
    assert_eq!(sb.size, (SIZE, SIZE));

    /* the window */
    bind(0);
    let d2 = ms_draws();
    let sw = draw_single(WHITE);
    assert_eq!(ms_draws_since(d2), Vec::<u64>::new(), "the window draw is not a 4x draw");
    assert_ne!(sw.targets[0].0, sa.targets[0].0);
    assert_ne!(sw.targets[0].0, sb.targets[0].0);

    /* the 4x one again: draws on in the kept samples, no reload */
    bind(a.fb);
    assert_eq!(geti(GL_SAMPLES), 4);
    let d3 = ms_draws();
    expect_layers([right_half_edge(right.1)]);
    let sa2 = draw_quad(HALF_EDGE_X, 1.0, 0.5, right.0);
    assert_eq!((sa2.samples, sa2.targets[0].0, sa2.ident), (4, sa.targets[0].0, sa.ident));
    assert_eq!(ms_draws_since(d3), [own], "one draw into the same samples: no reload");

    /* the switches resolved nothing; the blit is the one resolve, out of
     * A's samples straight into its destination, never into another target */
    assert_eq!(resolves_since(r), [], "leaving and entering a 4x framebuffer resolves nothing");
    let (e, dst) = resolve_blit(a, GL_COLOR_BUFFER_BIT);
    assert_eq!(e, GL_NO_ERROR);
    let made = resolves_since(r);
    assert_eq!(made.len(), 1, "the blit's resolve: {made:x?}");
    let (src, to) = made[0];
    assert_eq!(src, own, "the RS reads A's samples");
    assert_eq!(to, rb_gpu(dst.colour), "into the blit's destination");
    assert!(![own, sb.targets[0].0, sw.targets[0].0].contains(&to), "no other target: {to:#x}");
    Seen4 { a: sa, one: sb, window: sw, edge: [pixel(3), pixel(8), pixel(13)] }
}

struct Seen4 {
    a: Seen,
    one: Seen,
    window: Seen,
    /// A's pixels (3, 8), (8, 8) and (13, 8) after the resolve.
    edge: [[u8; 4]; 3],
}

fn check_edge(e: &[[u8; 4]; 3], left: [u8; 4], right: [u8; 4]) {
    assert_eq!(e[0], left, "interior left, exact");
    assert_eq!(e[2], right, "interior right, exact");
    let mid: Vec<u8> = left.iter().zip(right).map(|(l, r)| ((u16::from(*l) + u16::from(r)) / 2) as u8).collect();
    assert!(near(e[1], [mid[0], mid[1], mid[2], 255]), "two samples of each: {:?} vs {mid:?}", e[1]);
}

/// 4x, 1x, window, 4x again, each with its own colour: the 4x FBO keeps the
/// samples of its first job across the two switches (pixel 8 is half the
/// first colour, half the second) in its own storage, and no resolve writes
/// any of the three targets.
#[test]
fn each_target_keeps_its_own_contents() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let before = read_at(one.fb);
        let r = pass(&a, &one, (RED, RED8), (BLUE, BLUE8));
        check_edge(&r.edge, RED8, BLUE8);
        assert_ne!(r.edge[0], GREEN8);
        assert_eq!(read_at(one.fb), before, "the 1x target is not touched by A's resolves");
        assert_ne!(r.one.targets[0].0, r.window.targets[0].0);
    });
}

/// The same sequence twice, the second with other colours, on the same three
/// targets: no state of the first (samples, MSAA or tile-status
/// registers) bleeds into the second.
#[test]
fn the_sequence_repeats_without_stale_state() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let r1 = pass(&a, &one, (RED, RED8), (BLUE, BLUE8));
        check_edge(&r1.edge, RED8, BLUE8);
        let r2 = pass(&a, &one, (GREEN, GREEN8), (RED, RED8));
        check_edge(&r2.edge, GREEN8, RED8);
        assert_eq!(r1.a.targets[0], r2.a.targets[0], "the same storage");
        assert_eq!(r1.a.ident, r2.a.ident, "the same identity");
        assert_eq!(r1.one.targets[0], r2.one.targets[0]);
        assert_eq!(r1.window.targets[0], r2.window.targets[0]);
        /* the PE and RS state of the 1x and window jobs does not carry the 4x
         * supertiling or downsample: every kick that names no 4x draw has no
         * downsample, checked on the last single-sample kick */
        let m = kicked();
        bind(one.fb);
        let _ = draw_single(WHITE);
        let w = kicks_since(m);
        assert!(!downsamples(&w), "a 1x job does not resolve");
        let fmt = w.iter().rev().find(|(r, _)| *r == GC_PE_COLOR_FORMAT).map(|(_, v)| *v).expect("a PE format write");
        assert_eq!(fmt & GC_PE_COLOR_FORMAT_SUPER_TILED, 0, "a 1x job is not supertiled");
    });
}

/// A third pass after a longer run keeps working: 4x, window, 1x order too.
#[test]
fn the_other_order_works_too() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let d = ms_draws();
        bind(0);
        let _ = draw_single(WHITE);
        bind(one.fb);
        let _ = draw_single(GREEN);
        bind(a.fb);
        expect_layers([all(BLACK8), left_half_edge(RED8)]);
        clear(BLACK);
        let sa = draw_left_of(HALF_EDGE_X, 0.5, RED);
        assert_eq!(sa.samples, 4);
        assert_eq!(ms_draws_since(d).len(), 2, "no 4x draw for the other two");
        bind(0);
        let _ = draw_single(BLUE);
        bind(a.fb);
        expect_layers([right_half_edge(BLUE8)]);
        assert_eq!(draw_quad(HALF_EDGE_X, 1.0, 0.5, BLUE).samples, 4);
        let (e, _dst) = resolve_blit(&a, GL_COLOR_BUFFER_BIT);
        assert_eq!(e, GL_NO_ERROR);
        check_edge(&[pixel(3), pixel(8), pixel(13)], RED8, BLUE8);
    });
}

/// `GL_SAMPLES` follows the bound draw framebuffer, not the read one.
#[test]
fn gl_samples_follows_the_draw_framebuffer() {
    on_gc7000(|| {
        let a = framebuffer(4, None).unwrap();
        let one = framebuffer(0, None).unwrap();
        let pair = |read: GLuint, draw: GLuint| {
            // SAFETY: framebuffers this test made, or 0.
            unsafe {
                glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
                glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
            }
            (geti(GL_SAMPLES), geti(GL_SAMPLE_BUFFERS))
        };
        assert_eq!(pair(one.fb, a.fb), (4, 1));
        assert_eq!(pair(a.fb, one.fb), (0, 0));
        assert_eq!(pair(a.fb, a.fb), (4, 1));
        let w = pair(a.fb, 0);
        assert_eq!(pair(0, a.fb), (4, 1));
        assert_eq!(pair(0, one.fb), (0, 0));
        assert!(w.0 <= 1 || w.0 == 4, "the window's own count: {w:?}");
        bind(a.fb);
        assert_eq!(geti(GL_SAMPLES), 4);
        bind(0);
        let win = geti(GL_SAMPLES);
        bind(one.fb);
        assert_eq!(geti(GL_SAMPLES), 0);
        bind(0);
        assert_eq!(geti(GL_SAMPLES), win, "the window's count is stable");
        bind(a.fb);
        assert_eq!(geti(GL_SAMPLES), 4);
    });
}
