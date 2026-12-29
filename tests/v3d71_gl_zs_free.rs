// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 7.1 table frees the D24S8 buffers it keeps per `GlesDraw::ds_id`
//! (src/v3d/table71.rs `ZS_BUFS` slots): when the GL core says the
//! renderbuffer's contents are gone (`attachment_gone`, called on its
//! deletion) and when the table shuts down. More than `ZS_BUFS` depth/stencil
//! renderbuffers made, drawn into and deleted in sequence on one context
//! each draw with its depth/stencil kept, none is refused, and no slot stays
//! taken.
//!
//! The rig and the case helpers are tests/v3d71_table_cases.rs's, included
//! as the module `cases` as v3d71_gl_5967.rs includes it.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_gl_zs_free
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use cases::v3d71_table_rig::{live_allocs, log_lines, logs_with};
use cases::{gl, refusals, Gl, READS_STENCIL};
use yakogl::backend;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::v3d::table71;

const SIZE: i32 = 64;

/// A kept 64x64 D24S8 buffer's allocation: 16 KiB and 4 KiB of alignment.
const KEPT_64: usize = 64 * 64 * 4 + 4096;

fn kept_allocs() -> usize {
    live_allocs().into_iter().filter(|a| a.1 == KEPT_64).count()
}

/// Make a framebuffer with a colour renderbuffer and a D24S8 renderbuffer,
/// draw two depth-tested and stencil-tested quads in two jobs (the second
/// loads what the first stored), and return the names.
///
/// # Safety
/// A context is current.
unsafe fn draw_one() -> (GLuint, GLuint, GLuint) {
    let (mut fbo, mut color, mut ds): (GLuint, GLuint, GLuint) = (0, 0, 0);
    glGenRenderbuffers(1, &mut color);
    glBindRenderbuffer(GL_RENDERBUFFER, color);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIZE, SIZE);
    glGenRenderbuffers(1, &mut ds);
    glBindRenderbuffer(GL_RENDERBUFFER, ds);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, SIZE, SIZE);
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glUseProgram(gl::link_program());
    let mut v = cases::solid_quad(1.0, 0.0, 0.0, -0.5);
    v.extend(cases::solid_quad(0.0, 1.0, 0.0, 0.5));
    gl::upload(&v);
    glViewport(0, 0, SIZE, SIZE);
    glEnable(GL_DEPTH_TEST);
    glDepthFunc(GL_LESS);
    glEnable(GL_STENCIL_TEST);
    glStencilFunc(GL_ALWAYS, 1, 0xff);
    glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
    glClearColor(0.0, 0.0, 1.0, 1.0);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glFinish();
    glStencilFunc(GL_EQUAL, 1, 0xff);
    glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
    glDrawArrays(GL_TRIANGLES, 6, 6);
    glFinish();
    (fbo, color, ds)
}

/// More ids than slots, one after the other: each is drawn with its buffer
/// kept, none is refused, and deleting the renderbuffer frees its slot and
/// its memory.
#[test]
fn more_than_zs_bufs_depth_stencil_ids_in_sequence_are_never_refused() {
    let _g = Gl::new();
    for round in 0..(2 * table71::ZS_BUFS + 4) {
        // SAFETY: `_g`'s context is current.
        let (fbo, color, ds) = unsafe {
            let r = draw_one();
            assert_eq!(table71::kept_zs(), 1, "round {round}: the buffer is kept while it lives");
            r
        };
        assert!(refusals().is_empty(), "round {round}: {:?}", refusals());
        assert!(logs_with(READS_STENCIL).is_empty(), "round {round}: {:?}", log_lines());
        assert!(logs_with("kept in the tile buffer only").is_empty(), "round {round}: {:?}", log_lines());
        // SAFETY: the names `draw_one` made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
            glDeleteRenderbuffers(1, &color);
            glDeleteRenderbuffers(1, &ds);
        }
        assert_eq!(table71::kept_zs(), 0, "round {round}: deleting the renderbuffer frees the slot");
        assert_eq!(kept_allocs(), 0, "round {round}: and its memory");
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", refusals());
}

/// A buffer still kept when the table shuts down is freed with it.
#[test]
fn shutdown_frees_the_kept_buffers() {
    let g = Gl::new();
    // SAFETY: `g`'s context is current.
    unsafe { draw_one() };
    assert_eq!(table71::kept_zs(), 1);
    assert_eq!(kept_allocs(), 1);
    backend::shutdown();
    assert_eq!(kept_allocs(), 0, "{:?}", live_allocs());
    drop(g);
}
