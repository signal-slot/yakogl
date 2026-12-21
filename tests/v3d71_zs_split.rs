// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 7.1 table keeps a depth renderbuffer and a stencil renderbuffer of
//! one framebuffer each in a buffer of its own, keyed by the object
//! (`GlesDraw::depth_id`, `stencil_id`; src/v3d/table71.rs `ds_keys`,
//! `ds_place`), as the 4.2 table's split keys and Mesa's separate stencil
//! surface do: the depth's buffer is the job's Z/S image as depth only, the
//! stencil's the separate stencil surface (v3d_job71's `t->s`, zskeep71's
//! `Split`).
//!
//! The Pi 5's dEQP-GLES2 cases fbo.render.recreate_stencilbuffer.no_rebind_*
//! and fbo.render.shared_depthbuffer.* with DEPTH_COMPONENT16 +
//! STENCIL_INDEX8 (tools/cts/pi5-gles2-families/zs-d16-s8-shared-history.txt)
//! drew the wrong picture while the table kept one buffer per
//! `GlesDraw::ds_id`, the framebuffer's (depth name, stencil name) pair:
//!
//! * recreate_stencilbuffer.no_rebind: the stencil renderbuffer is deleted
//!   while the framebuffer is not bound (it stays attached, an orphan) and
//!   its name made again. The GL core renames the orphan, so `ds_id` moved
//!   from (3 << 16 | 3) to (3 << 16 | 4) while both objects stayed: the
//!   second frame got a new buffer and drew against an undefined depth, not
//!   the first frame's.
//! * shared_depthbuffer: framebuffers A and B share one depth renderbuffer
//!   and have stencils of their own, so their `ds_id`s differ: B's draw
//!   tested against B's buffer, never against the depth A's draw wrote.
//!
//! Nothing renders on the host; each test replays the dEQP calls through
//! the GL core's entry points (as tests/v3d71_gl_zs_free.rs does, on the
//! rig of tests/v3d71_table_rig/mod.rs) and reads the Z and stencil loads
//! and stores of each submitted job's generic tile list. `report-es2`: the
//! ES 2.0 report the dEQP-GLES2 image builds, where a depth and a stencil
//! renderbuffer of one framebuffer are complete (ES 3.0 makes them
//! GL_FRAMEBUFFER_UNSUPPORTED).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2 --test v3d71_zs_split
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online", feature = "report-es2"))]

#[path = "v3d71_table_cases.rs"]
mod cases;

use std::ffi::c_void;

use cases::v3d71_table_rig::{kicks, log_lines, Kick, GPU_BASE, GPU_BYTES};
use cases::{gl, refusals, Gl};
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::v3d::table71;

/// dEQP's FBO size in these cases.
const SIZE: GLsizei = 128;

/// `Start Address of Generic Tile List` (code 20), `Store Tile Buffer
/// General` (29) and `Load Tile Buffer General` (30), whose Buffer field is
/// the low nibble after the code byte and whose Address starts at bit 64
/// (v3d_packet.xml, version 71).
const GENERIC_TILE_LIST: u8 = 20;
const STORE: u8 = 29;
const LOAD: u8 = 30;
const PACKET_BYTES: usize = 13;

/// A Z or stencil move of a job: Buffer 9 Z, 10 Stencil, 11 Z+Stencil.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plane {
    Z,
    S,
    Zs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    store: bool,
    plane: Plane,
    address: u32,
}

/// The job's generic tile list, as its render list names it.
fn generic_tile_list(k: &Kick) -> Vec<u8> {
    let rcl = k.rcl();
    let word = |i: usize| u32::from_le_bytes(rcl[i..i + 4].try_into().unwrap());
    let (start, end) = (0..rcl.len().saturating_sub(8))
        .filter(|&i| rcl[i] == GENERIC_TILE_LIST)
        .map(|i| (word(i + 1), word(i + 5)))
        .find(|&(s, e)| s >= GPU_BASE && s < e && ((e - GPU_BASE) as usize) <= GPU_BYTES && e - s < 4096)
        .expect("the render list names no generic tile list");
    k.at(start, (end - start) as usize).to_vec()
}

/// The job's Z and stencil loads and stores, in list order.
fn moves(k: &Kick) -> Vec<Move> {
    let l = generic_tile_list(k);
    (0..l.len().saturating_sub(PACKET_BYTES))
        .filter(|&i| l[i] == STORE || l[i] == LOAD)
        .filter_map(|i| {
            let plane = match l[i + 1] & 0xf {
                9 => Plane::Z,
                10 => Plane::S,
                11 => Plane::Zs,
                _ => return None,
            };
            let address = u32::from_le_bytes(l[i + 9..i + 13].try_into().unwrap());
            Some(Move { store: l[i] == STORE, plane, address })
        })
        .collect()
}

fn job_moves() -> Vec<Vec<Move>> {
    kicks().iter().map(moves).collect()
}

fn stores(m: &[Move], plane: Plane) -> Vec<u32> {
    m.iter().filter(|m| m.store && m.plane == plane).map(|m| m.address).collect()
}

fn loads(m: &[Move], plane: Plane) -> Vec<u32> {
    m.iter().filter(|m| !m.store && m.plane == plane).map(|m| m.address).collect()
}

/// A renderbuffer of `format` at SIZE x SIZE.
///
/// # Safety
/// A context is current.
unsafe fn renderbuffer(format: GLenum) -> GLuint {
    let mut rb = 0;
    glGenRenderbuffers(1, &mut rb);
    glBindRenderbuffer(GL_RENDERBUFFER, rb);
    glRenderbufferStorage(GL_RENDERBUFFER, format, SIZE, SIZE);
    rb
}

/// A framebuffer with these renderbuffers (0: that point left empty),
/// bound.
///
/// # Safety
/// A context is current.
unsafe fn framebuffer(color: GLuint, depth: GLuint, stencil: GLuint) -> GLuint {
    let mut fbo = 0;
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, color);
    if depth != 0 {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth);
    }
    if stencil != 0 {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, stencil);
    }
    fbo
}

/// The program and two full quads: at depth 0 (vertices 0..6) and at 0.5
/// (6..12). dEQP draws textured quads; the depth and stencil moves are the
/// same for these.
///
/// # Safety
/// A context is current.
unsafe fn quads() {
    glUseProgram(gl::link_program());
    let mut v = cases::solid_quad(1.0, 0.0, 0.0, 0.0);
    v.extend(cases::solid_quad(0.0, 1.0, 0.0, 0.5));
    gl::upload(&v);
}

/// # Safety
/// A context is current.
unsafe fn no_gl_error(what: &str) {
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: {:?}", log_lines());
}

/// # Safety
/// A context is current.
unsafe fn read_pixels() {
    let mut px = vec![0u32; (SIZE * SIZE) as usize];
    glReadPixels(0, 0, SIZE, SIZE, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
}

fn nothing_refused() {
    assert!(refusals().is_empty(), "{:?}", refusals());
    assert_eq!(table71::refused_draws(), 0, "{:?}", log_lines());
}

/// dEQP RecreateBuffersTest<GL_STENCIL_BUFFER_BIT>, no rebind
/// (es2fFboRenderTest.cpp): a depth-tested quad and a scissored stencil
/// clear, the framebuffer unbound, its stencil renderbuffer deleted and its
/// name made again, the framebuffer bound again, a stencil clear and a
/// depth- and stencil-tested quad. `finish` adds a glFinish after the first
/// frame, so the second one is a job of its own that must load the depth.
///
/// # Safety
/// A context is current.
unsafe fn recreate_stencil_no_rebind(finish: bool) {
    quads();
    let (color, depth, stencil) =
        (renderbuffer(GL_RGBA4), renderbuffer(GL_DEPTH_COMPONENT16), renderbuffer(GL_STENCIL_INDEX8));
    let fbo = framebuffer(color, depth, stencil);
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, SIZE, SIZE);
    glClearColor(1.0, 0.0, 0.0, 1.0);
    glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    glEnable(GL_DEPTH_TEST);
    glDrawArrays(GL_TRIANGLES, 0, 6);
    glEnable(GL_SCISSOR_TEST);
    glScissor(SIZE / 4, SIZE / 4, SIZE / 2, SIZE / 2);
    glClearStencil(1);
    glClear(GL_STENCIL_BUFFER_BIT);
    glDisable(GL_SCISSOR_TEST);
    if finish {
        glFinish();
    }
    no_gl_error("the first frame");

    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glDeleteRenderbuffers(1, &stencil);
    glBindRenderbuffer(GL_RENDERBUFFER, stencil);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_STENCIL_INDEX8, SIZE, SIZE);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    no_gl_error("the recreated stencil");

    glClearColor(0.0, 0.0, 1.0, 0.0);
    glClearStencil(0);
    glClear(GL_STENCIL_BUFFER_BIT);
    glEnable(GL_STENCIL_TEST);
    glStencilFunc(GL_EQUAL, 0, 0xff);
    glDrawArrays(GL_TRIANGLES, 6, 6);
    glDisable(GL_STENCIL_TEST);
    glDisable(GL_DEPTH_TEST);
    read_pixels();
    no_gl_error("the second frame");
}

/// The dEQP sequence: both frames are one job (nothing ends it: the
/// framebuffer's depth and stencil objects are the same), and its depth
/// and stencil are two images.
#[test]
fn recreate_stencil_without_rebind_stays_one_frame() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe { recreate_stencil_no_rebind(false) };
    nothing_refused();
    let jobs = job_moves();
    assert_eq!(jobs.len(), 1, "one job: {jobs:x?}");
    let (z, s) = (stores(&jobs[0], Plane::Z), stores(&jobs[0], Plane::S));
    assert_eq!((z.len(), s.len()), (1, 1), "depth and stencil stored apart: {jobs:x?}");
    assert_ne!(z[0], s[0], "{jobs:x?}");
    assert!(stores(&jobs[0], Plane::Zs).is_empty(), "{jobs:x?}");
    assert_eq!(table71::kept_zs(), 2, "the depth object's buffer and the stencil object's");
}

/// With a glFinish between the frames: the second job loads the depth the
/// first stored, from the same buffer. Its stencil clear leaves the colour
/// alone, so clearplan71 draws it as a quad over the loaded stencil, from
/// the stencil object's own buffer.
#[test]
fn recreate_stencil_without_rebind_loads_the_first_frames_depth() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe { recreate_stencil_no_rebind(true) };
    nothing_refused();
    let jobs = job_moves();
    assert_eq!(jobs.len(), 2, "{jobs:x?}");
    let (z, s) = (stores(&jobs[0], Plane::Z), stores(&jobs[0], Plane::S));
    assert_eq!((z.len(), s.len()), (1, 1), "the first frame stores its depth and stencil apart: {jobs:x?}");
    assert_ne!(z, s, "{jobs:x?}");
    assert_eq!(loads(&jobs[1], Plane::Z), z, "the second frame loads the depth: {jobs:x?}");
    assert_eq!(loads(&jobs[1], Plane::S), s, "and the stencil, from its own buffer: {jobs:x?}");
    assert_eq!(stores(&jobs[1], Plane::S), s, "{jobs:x?}");
    assert!(jobs.iter().all(|j| stores(j, Plane::Zs).is_empty() && loads(j, Plane::Zs).is_empty()));
}

/// dEQP SharedDepthbufferTest (es2fFboRenderTest.cpp): framebuffer B takes
/// framebuffer A's depth renderbuffer beside a stencil of its own. B is
/// cleared, A is cleared and drawn, B is drawn depth-tested against what A
/// drew, then B's stencil is cleared in a box and a stencil-tested quad
/// drawn.
#[test]
fn depth_shared_by_two_framebuffers_is_one_buffer() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        quads();
        let (color_a, depth, stencil_a) =
            (renderbuffer(GL_RGBA4), renderbuffer(GL_DEPTH_COMPONENT16), renderbuffer(GL_STENCIL_INDEX8));
        let (color_b, stencil_b) = (renderbuffer(GL_RGBA4), renderbuffer(GL_STENCIL_INDEX8));
        let a = framebuffer(color_a, depth, stencil_a);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let b = framebuffer(color_b, 0, stencil_b);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, depth);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, SIZE, SIZE);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClearStencil(1);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, a);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glBindFramebuffer(GL_FRAMEBUFFER, b);
        glDrawArrays(GL_TRIANGLES, 6, 6);
        glDisable(GL_DEPTH_TEST);
        glEnable(GL_SCISSOR_TEST);
        glScissor(10, 10, 12, 25);
        glClearStencil(0);
        glClear(GL_STENCIL_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, 0, 0xff);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glDisable(GL_STENCIL_TEST);
        read_pixels();
        no_gl_error("shared depth");
    }
    nothing_refused();
    let jobs = job_moves();
    /* B's clear, A's frame, B's frame */
    assert_eq!(jobs.len(), 3, "{jobs:x?}");
    let z_a = stores(&jobs[1], Plane::Z);
    assert_eq!(z_a.len(), 1, "A stores the depth it drew: {jobs:x?}");
    assert_eq!(loads(&jobs[2], Plane::Z), z_a, "B tests against it, from the same buffer: {jobs:x?}");
    let s_b = stores(&jobs[2], Plane::S);
    assert_eq!(s_b.len(), 1, "B stores its own stencil: {jobs:x?}");
    assert_ne!(s_b[0], z_a[0], "{jobs:x?}");
    assert!(loads(&jobs[2], Plane::S).is_empty(), "B's stencil starts from its clear: {jobs:x?}");
}

/// A stencil renderbuffer respecified (glRenderbufferStorage again) while
/// its framebuffer keeps it: its buffer and history go
/// (`table71::attachment_gone`), the depth's stay, so the next job loads
/// the depth and not the stencil.
#[test]
fn a_respecified_stencil_drops_only_its_own_history() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        quads();
        let (color, depth, stencil) =
            (renderbuffer(GL_RGBA4), renderbuffer(GL_DEPTH_COMPONENT16), renderbuffer(GL_STENCIL_INDEX8));
        framebuffer(color, depth, stencil);
        glViewport(0, 0, SIZE, SIZE);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        no_gl_error("the first frame");
        assert_eq!(table71::kept_zs(), 2);
        glBindRenderbuffer(GL_RENDERBUFFER, stencil);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_STENCIL_INDEX8, SIZE, SIZE);
        assert_eq!(table71::kept_zs(), 1, "the stencil's buffer is freed, the depth's kept");
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        glDrawArrays(GL_TRIANGLES, 6, 6);
        glFinish();
        no_gl_error("the second frame");
    }
    nothing_refused();
    let jobs = job_moves();
    assert_eq!(jobs.len(), 2, "{jobs:x?}");
    let (z, s) = (stores(&jobs[0], Plane::Z), stores(&jobs[0], Plane::S));
    assert_eq!((z.len(), s.len()), (1, 1), "{jobs:x?}");
    assert_eq!(loads(&jobs[1], Plane::Z), z, "the depth is kept: {jobs:x?}");
    assert!(loads(&jobs[1], Plane::S).is_empty(), "the new stencil storage holds nothing: {jobs:x?}");
}

/// One DEPTH24_STENCIL8 renderbuffer on both points is one object: one
/// buffer, no separate stencil surface. The first job writes both planes
/// (Z+Stencil); the second tests the stencil and writes only depth, so it
/// loads both and stores Z.
#[test]
fn a_packed_depth_stencil_renderbuffer_stays_one_image() {
    let _g = Gl::new();
    // SAFETY: `_g`'s context is current.
    unsafe {
        quads();
        let (color, ds) = (renderbuffer(GL_RGBA4), renderbuffer(GL_DEPTH24_STENCIL8));
        framebuffer(color, ds, ds);
        glViewport(0, 0, SIZE, SIZE);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        glStencilFunc(GL_EQUAL, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        glDrawArrays(GL_TRIANGLES, 6, 6);
        glFinish();
        no_gl_error("packed");
    }
    nothing_refused();
    let jobs = job_moves();
    assert_eq!(jobs.len(), 2, "{jobs:x?}");
    let zs = stores(&jobs[0], Plane::Zs);
    assert_eq!(zs.len(), 1, "{jobs:x?}");
    assert_eq!(loads(&jobs[1], Plane::Zs), zs, "{jobs:x?}");
    assert_eq!(stores(&jobs[1], Plane::Z), zs, "{jobs:x?}");
    assert!(jobs.iter().flatten().all(|m| m.plane != Plane::S && m.address == zs[0]), "{jobs:x?}");
    assert_eq!(table71::kept_zs(), 1);
}
