// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Objects deleted while a page that uses them is parked
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "Delete
//! while open"; rule 5 and "Frees held back").
//!
//! * B deletes the page texture: the page's kick is submitted before the
//!   storage is handed to the OSAL, and the OSAL is told to keep it until
//!   that kick or a later one has completed;
//! * B deletes a buffer and a texture the page's draws use, and a texture
//!   of its own: no free reaches the OSAL while the page is parked, through
//!   B's window frames and their completion; they go once the page's kick
//!   is submitted, kept for that kick or a later one.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_delete
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::buffer::glDeleteBuffers;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::glFinish;
use yakogl::gl::texture::*;

/// The frees among `ev`: where, and the kick each is kept for.
fn frees(ev: &[Ev]) -> Vec<(usize, i64)> {
    ev.iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            Ev::Free { tag, .. } => Some((i, *tag)),
            _ => None,
        })
        .collect()
}

#[test]
fn deleting_the_page_texture_submits_the_page_before_its_storage_goes() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: plain GL calls; one name.
    unsafe {
        /* A's framebuffer object still names it; the name goes, and with
         * the last attachment gone the storage does */
        glDeleteTextures(1, &p.pg.tex);
    }
    p.r.to_a();
    // SAFETY: plain GL calls; one name.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &p.pg.fbo);
    }
    /* the release of the storage itself submitted the page: nothing else
     * asked for it yet */
    let page = p.page_kick();
    assert_eq!(parked_counters(), (1, 0, 1));
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let ev = events();
    let submit = submit_at(&ev, page.fence).expect("the page's submit");
    let frees = frees(&ev);
    assert!(!frees.is_empty(), "the texture's storage was freed: {ev:?}");
    for (at, tag) in frees {
        assert!(at > submit, "a free before the page's kick was submitted: {ev:?}");
        assert!(tag >= page.fence, "a free the OSAL may release before the page's kick is done: {ev:?}");
    }
}

#[test]
fn what_the_parked_page_uses_is_not_freed_before_its_kick() {
    let r = rig(Setup::PARKS);
    let pg = page();
    let tex = program_tex();
    let x = texture(8);
    r.to_b();
    let vbo_b = vertices();
    r.to_a();
    let vbo_a = vertices();
    use_vertices(pg.vbo);
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, x);
    }
    complete_all();
    forget();
    clear();
    draw(3, PAGE); /* reads pg.vbo, samples X */
    // SAFETY: plain GL calls.
    unsafe { glBindTexture(GL_TEXTURE_2D, 0) };
    /* A lets go of the buffer too: one a context of the share group still
     * holds outlives its delete */
    use_vertices(vbo_a);
    r.to_b();
    assert_eq!(parked_counters(), (1, 0, 0));
    let own = texture(8);
    // SAFETY: plain GL calls; one name each.
    unsafe {
        glUseProgram(pg.flat);
        glDeleteBuffers(1, &pg.vbo);
        glDeleteTextures(1, &x);
        glDeleteTextures(1, &own);
    }
    use_vertices(vbo_b);
    for _ in 0..2 {
        clear();
        draw(15, WINDOW);
        r.swap_b();
        complete_all();
    }
    assert!(kicks_of(PAGE).is_empty(), "the deletes leave the page parked");
    assert!(frees(&events()).is_empty(), "nothing reaches the OSAL under the parked page: {:?}", events());
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1);
    let ev = events();
    let submit = submit_at(&ev, page[0].fence).expect("the page's submit");
    let frees = frees(&ev);
    assert!(frees.len() >= 3, "the buffer and the two textures: {ev:?}");
    for (at, tag) in frees {
        assert!(at > submit && tag >= page[0].fence, "{ev:?}");
    }
}
