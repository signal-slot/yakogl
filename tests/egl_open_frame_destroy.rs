// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! No parked page is left behind
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "A frame
//! left behind"; rule 5).
//!
//! With A's page parked and B current, each of these submits the page
//! before any memory goes, and leaves no frame parked: eglDestroyContext of
//! A, eglDestroySurface of A's surface, the release to no context (which
//! also waits), eglTerminate.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_destroy
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::egl::*;

/// The page was submitted once, before every free of `events`.
fn submitted_before_any_free(p: &Parked, what: &str) {
    let page = p.page_kick();
    let ev = events();
    let submit = submit_at(&ev, page.fence).expect("the page's submit");
    let first_free = ev.iter().position(|e| matches!(e, Ev::Free { .. }));
    assert!(first_free.is_none_or(|f| f > submit), "{what}: a free before the page's submit: {ev:?}");
    assert_eq!(parked_counters(), (1, 0, 1), "{what}");
}

#[test]
fn egl_destroy_context_of_the_page_s_context() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: live handles.
    assert_eq!(unsafe { eglDestroyContext(p.r.dpy, p.r.a) }, 1);
    submitted_before_any_free(&p, "eglDestroyContext");
}

#[test]
fn egl_destroy_surface_of_the_page_s_context() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: live handles.
    assert_eq!(unsafe { eglDestroySurface(p.r.dpy, p.r.sa) }, 1);
    submitted_before_any_free(&p, "eglDestroySurface");
}

#[test]
fn the_release_to_no_context_submits_and_waits() {
    let p = parked_page(Setup::PARKS);
    let none = core::ptr::null_mut();
    // SAFETY: live display.
    assert_eq!(unsafe { eglMakeCurrent(p.r.dpy, none, none, none) }, 1);
    submitted_before_any_free(&p, "the release");
    assert!(fences().1 >= p.page_kick().fence, "and its kick has completed");
}

#[test]
fn egl_terminate_submits_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    // SAFETY: live display.
    assert_eq!(unsafe { eglTerminate(p.r.dpy) }, 1);
    submitted_before_any_free(&p, "eglTerminate");
    assert!(fences().1 >= p.page_kick().fence);
}
