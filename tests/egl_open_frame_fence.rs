// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Flushes, finishes, syncs and swaps beside a parked page
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "A fence
//! or a wait that misses the page"; rule 4 and the swap's own submit).
//!
//! * glFlush of B submits the parked page (and waits for nothing);
//! * glFinish of B submits it and waits for its kick;
//! * a sync B creates while the page is parked covers the page: the page is
//!   submitted, and the sync is signalled only once the page's kick has
//!   completed (glFenceSync and eglCreateSync);
//! * a sync A creates after its draws covers them;
//! * eglSwapBuffers of B's window neither submits the page nor waits for
//!   it, for a window EGL double-buffers and for one rendered in place; the
//!   swap of the double-buffered window still waits for that window's
//!   previous frame, and for that frame alone.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_fence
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
use yakogl::gl::es3::*;
use yakogl::gl::state::{glFinish, glFlush};

fn waits() -> Vec<i64> {
    events()
        .iter()
        .filter_map(|e| match e {
            Ev::Wait(f) => Some(*f),
            _ => None,
        })
        .collect()
}

#[test]
fn gl_flush_of_the_other_context_submits_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    let page = p.page_kick();
    assert!(!waits().contains(&page.fence), "a flush does not wait");
    assert_eq!(parked_counters(), (1, 0, 1));
}

#[test]
fn gl_finish_of_the_other_context_submits_the_parked_page_and_waits() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = p.page_kick();
    assert!(fences().1 >= page.fence, "the page's kick has completed");
}

#[test]
fn a_gl_sync_made_beside_a_parked_page_is_signalled_after_the_page_s_kick() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: plain GL calls.
    let sync = unsafe { glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0) };
    assert!(!sync.is_null());
    let page = p.page_kick();
    assert!(fences().1 < page.fence, "the page's kick is running");
    // SAFETY: plain GL calls.
    assert_eq!(unsafe { glClientWaitSync(sync, 0, 0) }, GL_TIMEOUT_EXPIRED, "not before the page's kick");
    complete_all();
    // SAFETY: plain GL calls.
    assert_eq!(unsafe { glClientWaitSync(sync, 0, 0) }, GL_ALREADY_SIGNALED);
}

#[test]
fn an_egl_sync_made_beside_a_parked_page_is_signalled_after_the_page_s_kick() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: live display; no attributes.
    let sync = unsafe { eglCreateSync(p.r.dpy, EGL_SYNC_FENCE as u32, core::ptr::null()) };
    assert!(!sync.is_null());
    let page = p.page_kick();
    // SAFETY: live handles.
    assert_eq!(unsafe { eglClientWaitSync(p.r.dpy, sync, 0, 0) }, EGL_TIMEOUT_EXPIRED);
    assert!(fences().1 < page.fence);
    complete_all();
    // SAFETY: live handles.
    assert_eq!(unsafe { eglClientWaitSync(p.r.dpy, sync, 0, 0) }, EGL_CONDITION_SATISFIED);
}

#[test]
fn a_sync_the_page_s_context_makes_covers_its_draws() {
    let r = rig(Setup::PARKS);
    let _pg = page();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    complete_all();
    forget();
    clear();
    draw(3, PAGE);
    // SAFETY: plain GL calls.
    let sync = unsafe { glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0) };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1, "the sync submitted the page's draws");
    r.to_b();
    assert_eq!(parked_counters().0, 0, "nothing was left to park");
    // SAFETY: plain GL calls.
    assert_eq!(unsafe { glClientWaitSync(sync, 0, 0) }, GL_TIMEOUT_EXPIRED);
    complete_all();
    // SAFETY: plain GL calls.
    assert_eq!(unsafe { glClientWaitSync(sync, 0, 0) }, GL_ALREADY_SIGNALED);
}

/// Three window frames of B beside the parked page, then the rest of the
/// page.
fn swaps_beside_the_page(setup: Setup) {
    let p = parked_page(setup);
    let mut window = Vec::new();
    for _ in 0..3 {
        clear();
        draw(15, WINDOW);
        p.r.swap_b();
        let k = kicks_of(WINDOW);
        window.push(k.last().expect("the frame's kick").fence);
        assert_eq!(k.len(), window.len(), "one kick a window frame");
    }
    assert!(kicks_of(PAGE).is_empty(), "no swap submitted the page");
    let waited = waits();
    assert!(waited.iter().all(|f| window.contains(f)), "every wait is for a window kick: {waited:?}");
    if setup.back {
        /* each swap waits for the frame before it, never for its own */
        assert!(waited.contains(&window[0]) && waited.contains(&window[1]), "{waited:?}");
        assert!(!waited.contains(&window[2]), "the last frame runs on: {waited:?}");
    } else {
        assert_eq!(fences().1, window[2], "a window drawn in place is complete at each swap");
    }
    p.rest_of_page();
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1, "the page is still one kick");
    assert_eq!(page[0].draws, [3, 9]);
    assert!(page[0].fence > window[2]);
}

#[test]
fn the_swap_of_a_double_buffered_window_leaves_the_parked_page() {
    swaps_beside_the_page(Setup::PARKS);
}

#[test]
fn the_swap_of_a_window_drawn_in_place_leaves_the_parked_page() {
    swaps_beside_the_page(Setup { back: false, ..Setup::PARKS });
}
