// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A context samples a page another context left open
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "The
//! second context samples a page that is still open"; rule 1).
//!
//! A draws half a page into a texture and `eglMakeCurrent` parks the frame.
//! B then draws its window with the page texture bound:
//!
//! * the parked frame is submitted before B's kick, so B samples what A
//!   drew; the rest of the page is a second kick that loads the first;
//! * the kicks are, one for one, those of the same calls with the option
//!   off: parking changes nothing once something depends on the page;
//! * the same for the page's depth texture: a draw of B that samples it has
//!   the page submitted first;
//! * an EGLImage made from the page texture gives its storage users the
//!   library cannot follow by the texture's name: making it submits the
//!   page.
//!
//! The rig is tests/common/pvr_egl_rig.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_sample
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

/// B samples the page in a window frame, A draws the rest. Every kick's
/// shape, in submission order, and the parked counters, read while the rig
/// (and so the tests' serialising lock) is still held: once it is dropped,
/// a test on another thread may start and reset them.
fn sampled_mid_frame(setup: Setup) -> (Vec<Shape>, (u32, u32, u32)) {
    let p = parked_page(setup);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p.tex);
        glBindTexture(GL_TEXTURE_2D, p.pg.tex);
    }
    clear();
    draw(15, WINDOW);
    p.r.swap_b();
    p.rest_of_page();
    (kicks().iter().map(Kick::shape).collect(), parked_counters())
}

#[test]
fn a_draw_that_samples_the_parked_page_submits_it_first() {
    let (shapes, counters) = sampled_mid_frame(Setup::PARKS);
    let order: Vec<(u32, &[u32])> = shapes.iter().map(|s| (s.size.0, s.draws.as_slice())).collect();
    assert_eq!(order.len(), 3, "{order:?}");
    assert_eq!(order[0], (PAGE, &[3u32][..]), "the page's first half, before the kick that samples it");
    assert_eq!(order[1].0, WINDOW);
    assert!(order[1].1.ends_with(&[15]));
    assert_eq!(order[2], (PAGE, &[QUAD, 9][..]), "the rest is a second kick that loads the first");
    assert_eq!(counters, (1, 0, 1), "parked once, submitted for the sampler, never resumed");
}

#[test]
fn the_kicks_are_those_of_the_option_off() {
    assert_eq!(sampled_mid_frame(Setup::PARKS).0, sampled_mid_frame(Setup::TODAY).0);
}

#[test]
fn a_draw_that_samples_the_parked_page_s_depth_submits_it_first() {
    let r = rig(Setup::PARKS);
    let pg = page();
    let tex = program_tex();
    let mut depth: GLuint = 0;
    // SAFETY: plain GL calls; one name.
    unsafe {
        glGenTextures(1, &mut depth);
        glBindTexture(GL_TEXTURE_2D, depth);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_DEPTH_COMPONENT24 as GLint,
            PAGE as GLsizei,
            PAGE as GLsizei,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, depth, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glEnable(GL_DEPTH_TEST);
        glUseProgram(pg.flat);
    }
    r.to_b();
    use_vertices(pg.vbo);
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    complete_all();
    forget();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
    }
    draw(3, PAGE);
    r.to_b();
    assert_eq!(parked_counters(), (1, 0, 0), "the page, with its depth texture, is parked");
    assert!(kicks().is_empty());
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, depth);
    }
    clear();
    draw(15, WINDOW);
    r.swap_b();
    let k = kicks();
    assert_eq!(k.len(), 2, "{k:?}");
    assert_eq!((k[0].width, k[0].draws.last()), (PAGE, Some(&3)), "the page, before the kick that samples its depth");
    assert_eq!((k[1].width, k[1].draws.last()), (WINDOW, Some(&15)));
    assert_eq!(parked_counters().2, 1);
}

#[test]
fn an_egl_image_of_the_parked_page_submits_it() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: live handles; the client buffer of EGL_GL_TEXTURE_2D is the
    // texture's name.
    let img = unsafe {
        eglCreateImage(
            p.r.dpy,
            p.r.b,
            EGL_GL_TEXTURE_2D as EGLenum,
            p.pg.tex as usize as EGLClientBuffer,
            core::ptr::null(),
        )
    };
    assert!(!img.is_null(), "{:#x}", unsafe { eglGetError() });
    let _ = p.page_kick();
    assert_eq!(parked_counters(), (1, 0, 1));
    /* and a frame into storage an image shares is not parked again */
    p.r.to_a();
    draw(9, PAGE);
    p.r.to_b();
    assert_eq!(parked_counters().0, 1, "the switch submitted it");
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 2);
    assert_eq!(page[1].draws, [QUAD, 9]);
}
