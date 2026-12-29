// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Another frame renders into something a parked page reads or renders into
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "A render
//! into something the page read, or into the page's texture with another
//! depth"; rule 2).
//!
//! * the page sampled texture X; B renders into X: the parked page is
//!   submitted before B's kick, so it samples X as it was;
//! * B renders into the page texture through a framebuffer object that also
//!   has a depth renderbuffer (another frame for the same colour): the
//!   parked page is submitted first;
//! * B renders into the page texture through a framebuffer object of the
//!   same attachments: that is the page's own target, and B's draw joins
//!   the parked frame (a frame is its target, not its context).
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_write
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::glFinish;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

const X: u32 = 8;

#[test]
fn a_render_into_a_texture_the_parked_page_sampled_submits_the_page_first() {
    let r = rig(Setup::PARKS);
    let pg = page();
    let tex = program_tex();
    let x = texture(X);
    r.to_b();
    use_vertices(pg.vbo);
    let fbo_x = fbo(x);
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, x);
    }
    complete_all();
    forget();
    clear();
    draw(3, PAGE); /* samples X */
    r.to_b();
    assert_eq!(parked_counters(), (1, 0, 0));
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(pg.flat);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo_x);
    }
    draw(15, X);
    /* B's window frame ends the frame into X, and its swap submits the
     * window's: without the rule both would run before the page */
    // SAFETY: plain GL calls.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    clear();
    draw(18, WINDOW);
    r.swap_b();
    let k = kicks();
    assert_eq!(k.len(), 3, "{k:?}");
    assert_eq!((k[0].width, k[0].draws.as_slice()), (PAGE, &[3u32][..]), "the page, before X is written");
    assert_eq!((k[1].width, k[1].draws.last()), (X, Some(&15)));
    assert_eq!((k[2].width, k[2].draws.last()), (WINDOW, Some(&18)));
    assert_eq!(parked_counters(), (1, 0, 1));
}

#[test]
fn a_render_into_the_page_texture_with_another_depth_submits_the_page_first() {
    let p = parked_page(Setup::PARKS);
    let (mut f, mut rb): (GLuint, GLuint) = (0, 0);
    // SAFETY: plain GL calls; one name each.
    unsafe {
        glGenFramebuffers(1, &mut f);
        glBindFramebuffer(GL_FRAMEBUFFER, f);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, p.pg.tex, 0);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, PAGE as GLsizei, PAGE as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    draw(15, PAGE);
    /* B's window frame ends that frame and its swap submits the window's:
     * the page must be ahead of both */
    // SAFETY: plain GL calls.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, 0) };
    clear();
    draw(18, WINDOW);
    p.r.swap_b();
    let k = p.page_kicks();
    assert_eq!(k.len(), 2, "two frames of one colour texture: {k:?}");
    assert_eq!(k[0].draws, [3], "the parked page first");
    assert_eq!(k[1].draws.last(), Some(&15));
    assert!(k[1].draws.contains(&QUAD), "the second frame loads what the first stored: {:?}", k[1].draws);
    assert_eq!(parked_counters(), (1, 0, 1));
}

#[test]
fn a_draw_of_another_context_into_the_page_s_own_target_joins_the_parked_frame() {
    let p = parked_page(Setup::PARKS);
    let _f = fbo(p.pg.tex);
    draw(15, PAGE);
    assert!(kicks().is_empty(), "the draw joined the frame; nothing was submitted");
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let k = p.page_kicks();
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].draws, [3, 15], "A's draw and B's, in GL's order, in one kick");
    assert_eq!(parked_counters(), (1, 1, 0));
}
