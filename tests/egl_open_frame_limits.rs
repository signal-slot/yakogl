// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The limits of parking
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "A limit
//! met while parked"; rule 6). Each ends as the note says, and no draw is
//! lost.
//!
//! * fewer than three frame sets: nothing parks, the switch submits;
//! * a second texture frame at a switch while one is parked: it is
//!   submitted as before, the first stays parked and is still one kick;
//! * a frame parked as often as its number list holds is submitted at the
//!   next switch instead;
//! * an allocation the OSAL refuses while a frame is parked: the parked
//!   frame is submitted, the frees held for it go to the OSAL, and the
//!   allocation is tried again;
//! * more frees than the back end holds: the parked frame is submitted and
//!   the frees go to the OSAL, each kept for a kick not before the page's.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_limits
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
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

const OTHER: u32 = 8;

#[test]
fn with_two_frame_sets_nothing_parks() {
    let p = parked_page(Setup { sets: 2, parks: false, ..Setup::PARKS });
    drop(p);
    let r = rig(Setup { sets: 2, ..Setup::PARKS });
    let _pg = page();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    forget();
    clear();
    draw(3, PAGE);
    r.to_b();
    assert_eq!(parked_counters(), (0, 0, 0));
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1, "the switch submitted the page");
    assert_eq!(page[0].draws, [3]);
}

#[test]
fn a_second_texture_frame_at_a_switch_is_submitted_and_the_first_stays() {
    let p = parked_page(Setup::PARKS);
    let other = texture(OTHER);
    let _f = fbo(other);
    draw(15, OTHER);
    p.r.to_a();
    let k = kicks();
    assert_eq!(k.len(), 1, "B's texture frame went at the switch: {k:?}");
    assert_eq!((k[0].width, k[0].draws.last()), (OTHER, Some(&15)));
    assert_eq!(parked_counters().0, 1, "and was not parked");
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(p.pg.flat) };
    draw(9, PAGE);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1, "the page is one kick");
    assert_eq!(page[0].draws, [3, 9]);
}

#[test]
fn a_frame_parked_as_often_as_its_list_holds_is_submitted_at_the_next_switch() {
    let p = parked_page(Setup::PARKS);
    let mut drawn = vec![3u32];
    let mut n = 9;
    /* A draws a little more at each visit until a switch submits */
    while kicks_of(PAGE).is_empty() {
        assert!(drawn.len() < 16, "the page was never submitted");
        p.r.to_a();
        draw(n, PAGE);
        drawn.push(n);
        n += 3;
        p.r.to_b();
    }
    let (parks, resumes, submits) = parked_counters();
    assert!(parks >= 2 && resumes == parks, "parked {parks} times and taken up again {resumes} times");
    assert_eq!(submits, 0, "nothing depended on it: the switch itself submitted");
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].draws, drawn, "every draw so far, in order, in the one kick");
    /* and the page goes on as a frame that can park again */
    p.r.to_a();
    draw(60, PAGE);
    p.r.to_b();
    assert_eq!(parked_counters().0, parks + 1);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 2);
    assert_eq!(page[1].draws, [QUAD, 60]);
}

#[test]
fn a_refused_allocation_submits_the_parked_page_and_is_tried_again() {
    let p = parked_page(Setup::PARKS);
    /* a texture of 40 x 40 RGBA8 is the only allocation of this size */
    refuse_alloc(40 * 40 * 4);
    let t = texture(40);
    assert_eq!(gl_error(), GL_NO_ERROR, "the second try was served");
    let page = p.page_kick();
    assert_eq!(parked_counters(), (1, 0, 1));
    let _ = (t, page);
}

#[test]
fn more_frees_than_the_back_end_holds_submit_the_parked_page() {
    let p = parked_page(Setup::PARKS);
    let mut made = 0;
    while kicks_of(PAGE).is_empty() {
        assert!(made < 1000, "the page was never submitted");
        let t: GLuint = texture(4);
        // SAFETY: plain GL calls; one name.
        unsafe { glDeleteTextures(1, &t) };
        made += 1;
    }
    let page = p.page_kick();
    let ev = events();
    let submit = submit_at(&ev, page.fence).expect("the page's submit");
    let mut frees = 0;
    for (i, e) in ev.iter().enumerate() {
        if let Ev::Free { tag, .. } = e {
            assert!(i > submit && *tag >= page.fence, "{e:?} at {i}, the page's submit at {submit}");
            frees += 1;
        }
    }
    assert_eq!(frees, made, "every free reached the OSAL once the page was submitted");
    /* and frees pass straight through from here on: nothing is open */
    let t: GLuint = texture(4);
    // SAFETY: plain GL calls; one name.
    unsafe { glDeleteTextures(1, &t) };
    assert_eq!(events().iter().filter(|e| matches!(e, Ev::Free { .. })).count(), made + 1);
}
