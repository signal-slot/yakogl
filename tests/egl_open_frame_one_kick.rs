// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A page drawn into a texture across `eglMakeCurrent` is one kick
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "The
//! design does not give one kick"; issue #31691).
//!
//! Context A draws half a page into a texture through a framebuffer object,
//! context B (same share group) draws and swaps a window frame that does not
//! sample it, A draws the rest, B samples the page and swaps.
//!
//! * with `egl_set_open_frame_parks(1)`: the page is one kick holding every
//!   page draw and no load quad; the first window kick is submitted before
//!   it and the second after;
//! * with the option off (every build's default): the same calls give the
//!   kicks of before, two for the page, the second starting with the quad
//!   that loads what the first stored;
//! * the one kick is the kick the same page draws give with no context
//!   switch at all: the same target, the same background, the same draws in
//!   the same order. The host has no PowerVR rasteriser, so this stands for
//!   "the same texels";
//! * B in a share group of its own: the page stays parked across B's
//!   frames, and what B frees is held until the page's kick is submitted.
//!
//! The rig is tests/common/pvr_egl_rig.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_one_kick
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::consts::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::glFinish;
use yakogl::gl::texture::{glBindTexture, glDeleteTextures};
use yakogl::gl::types::*;

/// The page frame of the issue: half the page by A, a window frame by B,
/// the rest of the page by A, a window frame by B that samples the page.
/// Returns every kick, in submission order.
fn page_frame(setup: Setup) -> (Vec<Kick>, Rig) {
    let r = rig(setup);
    let pg = page();
    r.to_b();
    let (flat, tex) = (program_flat(), program_tex());
    vertices();
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    forget();

    clear();
    draw(3, PAGE);
    r.to_b();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(flat) };
    clear();
    draw(15, WINDOW);
    r.swap_b();
    r.to_a();
    draw(9, PAGE);
    r.to_b();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(tex);
        if setup.shared {
            glBindTexture(GL_TEXTURE_2D, pg.tex);
        }
    }
    clear();
    draw(12, WINDOW);
    r.swap_b();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    (kicks(), r)
}

#[test]
fn the_page_is_one_kick_across_the_switch() {
    let (kicks, r) = page_frame(Setup::PARKS);
    let page: Vec<&Kick> = kicks.iter().filter(|k| k.width == PAGE).collect();
    let window: Vec<&Kick> = kicks.iter().filter(|k| k.width == WINDOW).collect();
    assert_eq!(page.len(), 1, "one kick for the page: {kicks:?}");
    assert_eq!(page[0].draws, [3, 9], "every page draw, and no load quad");
    assert_eq!(page[0].ctx, r.id_a, "the page's kick is A's, whoever was current at its submit");
    assert_eq!(window.len(), 2, "one kick a window frame: {kicks:?}");
    assert!(window[0].draws.ends_with(&[15]) && window[1].draws.ends_with(&[12]));
    assert!(window[0].fence < page[0].fence, "the first window frame did not wait for the page");
    assert!(page[0].fence < window[1].fence, "the page goes before the frame that samples it");
    let (parks, resumes, submits) = parked_counters();
    assert_eq!((parks, resumes, submits), (2, 1, 1), "parked at each switch, resumed once, submitted for the sampler");
}

#[test]
fn with_the_option_off_the_kicks_are_those_of_before() {
    let (kicks, _r) = page_frame(Setup::TODAY);
    let page: Vec<&Kick> = kicks.iter().filter(|k| k.width == PAGE).collect();
    assert_eq!(page.len(), 2, "the switch submits the page: {kicks:?}");
    assert_eq!(page[0].draws, [3]);
    assert_eq!(page[1].draws, [QUAD, 9], "the rest starts with the quad that loads the first kick's colour");
    assert_eq!(parked_counters(), (0, 0, 0));
    /* in GL's order: page, window, page, window */
    let order: Vec<u32> = kicks.iter().map(|k| k.width).collect();
    assert_eq!(order, [PAGE, WINDOW, PAGE, WINDOW]);
}

#[test]
fn the_one_kick_is_the_kick_of_the_same_draws_without_a_switch() {
    let (kicks, r) = page_frame(Setup::PARKS);
    let switched = kicks.iter().find(|k| k.width == PAGE).expect("the page's kick").shape();
    drop(r);

    let r = rig(Setup::TODAY);
    let _pg = page();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    forget();
    clear();
    draw(3, PAGE);
    draw(9, PAGE);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let alone = kicks_of(PAGE);
    assert_eq!(alone.len(), 1);
    assert_eq!(switched, alone[0].shape(), "the same target, background and draws");
    drop(r);
}

#[test]
fn another_share_group_leaves_the_page_parked_and_its_frees_wait() {
    let r = rig(Setup { shared: false, ..Setup::PARKS });
    let _pg = page();
    r.to_b();
    let flat = program_flat();
    vertices();
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    forget();

    clear();
    draw(3, PAGE);
    r.to_b();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(flat) };
    for _ in 0..3 {
        /* B's own texture, made and deleted in its frame */
        let t: GLuint = texture(8);
        clear();
        draw(15, WINDOW);
        // SAFETY: plain GL calls; one name.
        unsafe { glDeleteTextures(1, &t) };
        r.swap_b();
    }
    assert!(kicks_of(PAGE).is_empty(), "B's frames and swaps leave the page parked");
    assert_eq!(kicks_of(WINDOW).len(), 3);
    assert!(!events().iter().any(|e| matches!(e, Ev::Free { .. })), "no free reaches the OSAL under a parked frame");
    r.to_a();
    draw(9, PAGE);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].draws, [3, 9]);
    let ev = events();
    let submit = ev.iter().position(|e| *e == Ev::Submit(page[0].fence)).expect("the page's submit");
    let frees: Vec<usize> =
        ev.iter().enumerate().filter(|(_, e)| matches!(e, Ev::Free { .. })).map(|(i, _)| i).collect();
    assert_eq!(frees.len(), 3, "B's three textures: {ev:?}");
    assert!(frees.iter().all(|&i| i > submit), "each free after the page's submit: {ev:?}");
}
