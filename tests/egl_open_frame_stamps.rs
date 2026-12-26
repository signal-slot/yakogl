// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Writes to data a parked page and a later kick both read
//! (docs/notes/egl-open-frame-across-make-current.md, section 5, "A write
//! to shared data under an open frame"; "Stamps that are not overwritten").
//!
//! A stamp is one kick number, the newest reader. A parked page is a reader
//! that has not run while the window's kicks complete, so its number stays
//! on what it read when a window draw stamps the same object:
//!
//! * a buffer the page and the window both draw from, written by B after
//!   the window's kick completed: the buffer moves to other pages (an
//!   allocation), the page is not submitted, and it is still one kick;
//! * a texture the page and the window both sample, written by B after the
//!   window's kick completed: the page is submitted and waited for before
//!   the texels change;
//! * with nothing parked the same writes cost nothing: no allocation, no
//!   wait (the stamps name a completed kick).
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_stamps
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::c_void;

use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::glFinish;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;

const X: u32 = 8;

/// A drew the page from the shared buffer, sampling X; B drew a window
/// frame from the same buffer, sampling X, swapped, and the GPU finished
/// every kick submitted. Returns the rig and X.
fn both_read(setup: Setup) -> (Rig, Page, GLuint) {
    let r = rig(setup);
    let pg = page();
    let tex = program_tex();
    let x = texture(X);
    r.to_b();
    use_vertices(pg.vbo);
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
    draw(3, PAGE);
    r.to_b();
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, x);
    }
    clear();
    draw(15, WINDOW);
    r.swap_b();
    complete_all();
    (r, pg, x)
}

fn write_buffer() {
    let v = [0.5f32; 8];
    // SAFETY: plain GL calls; `v` is live for the call; the buffer is bound.
    unsafe { glBufferSubData(GL_ARRAY_BUFFER, 0, size_of_val(&v) as GLsizeiptr, v.as_ptr() as *const c_void) };
    assert_eq!(gl_error(), GL_NO_ERROR);
}

fn write_texture(x: GLuint) {
    let texel = [0xffu8; 4];
    // SAFETY: plain GL calls; one texel.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, x);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, texel.as_ptr() as *const c_void);
    }
    assert_eq!(gl_error(), GL_NO_ERROR);
}

#[test]
fn a_buffer_the_parked_page_reads_moves_when_it_is_written() {
    let (r, pg, _x) = both_read(Setup::PARKS);
    assert!(kicks_of(PAGE).is_empty());
    let before = allocations();
    write_buffer();
    assert_eq!(allocations(), before + 1, "the write went to other pages");
    assert!(kicks_of(PAGE).is_empty(), "a buffer write does not submit the page");
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe { glUseProgram(pg.flat) };
    draw(9, PAGE);
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].draws, [3, 9]);
}

#[test]
fn a_texture_the_parked_page_samples_waits_for_the_page_when_it_is_written() {
    let (_r, _pg, x) = both_read(Setup::PARKS);
    assert!(kicks_of(PAGE).is_empty());
    write_texture(x);
    let page = kicks_of(PAGE);
    assert_eq!(page.len(), 1, "the write submitted the page");
    assert_eq!(page[0].draws, [3]);
    let ev = events();
    let submit = submit_at(&ev, page[0].fence).expect("the page's submit");
    assert!(ev[submit..].contains(&Ev::Wait(page[0].fence)), "and waited for its kick: {ev:?}");
    assert!(fences().1 >= page[0].fence);
}

#[test]
fn with_nothing_parked_the_same_writes_find_completed_kicks() {
    let (_r, _pg, x) = both_read(Setup::TODAY);
    let (allocs, waits) = (allocations(), events().iter().filter(|e| matches!(e, Ev::Wait(_))).count());
    write_buffer();
    write_texture(x);
    assert_eq!(allocations(), allocs, "the buffer is written in place");
    assert_eq!(events().iter().filter(|e| matches!(e, Ev::Wait(_))).count(), waits, "and nothing is waited for");
}
