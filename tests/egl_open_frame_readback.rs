// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Reads and copies of a page that is parked
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "Read back
//! of stale pixels"; rule 3).
//!
//! B reaches the page texture A left open, through a framebuffer object of
//! its own or by name. Each of these has the page's kick submitted first,
//! and where the CPU reads or writes the texels, completed first:
//! glReadPixels, glCopyTexSubImage2D, glBlitFramebuffer, glTexSubImage2D.
//! glGenerateMipmap draws the levels from level 0 on the GPU: the page's
//! kick is submitted before the first level's.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_readback
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::c_void;

use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::texture::*;

/// The page was submitted, and its kick had completed when the call
/// returned.
fn submitted_and_completed(p: &Parked, what: &str) {
    let page = p.page_kick();
    assert!(fences().1 >= page.fence, "{what}: the page's kick completed before the CPU touched the texels");
    assert_eq!(parked_counters().2, 1, "{what}");
}

#[test]
fn gl_read_pixels_of_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    let _f = fbo(p.pg.tex);
    let mut px = [0u8; 4];
    // SAFETY: plain GL calls; room for one pixel.
    unsafe { glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl_error(), GL_NO_ERROR);
    submitted_and_completed(&p, "glReadPixels");
}

#[test]
fn gl_copy_tex_sub_image_from_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    let dst = texture(PAGE);
    let _f = fbo(p.pg.tex);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, dst);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 4, 4);
    }
    assert_eq!(gl_error(), GL_NO_ERROR);
    submitted_and_completed(&p, "glCopyTexSubImage2D");
}

#[cfg(not(feature = "report-es2"))] /* glBlitFramebuffer and the read framebuffer are OpenGL ES 3.0 */
#[test]
fn gl_blit_framebuffer_from_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    let f = fbo(p.pg.tex);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, f);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    assert_eq!(gl_error(), GL_NO_ERROR);
    submitted_and_completed(&p, "glBlitFramebuffer");
}

#[test]
fn gl_tex_sub_image_into_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    let texel = [0xffu8; 4];
    // SAFETY: plain GL calls; one texel.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, p.pg.tex);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr() as *const c_void);
    }
    assert_eq!(gl_error(), GL_NO_ERROR);
    submitted_and_completed(&p, "glTexSubImage2D");
}

#[test]
fn gl_generate_mipmap_of_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, p.pg.tex);
        glGenerateMipmap(GL_TEXTURE_2D);
    }
    assert_eq!(gl_error(), GL_NO_ERROR);
    let k = kicks();
    assert!(!k.is_empty(), "the page was submitted");
    assert_eq!((k[0].width, k[0].draws.as_slice()), (PAGE, &[3u32][..]), "level 0's render first: {k:?}");
    assert_eq!(parked_counters().2, 1);
}
