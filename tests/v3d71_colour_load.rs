// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A V3D 7.1 job loads each colour target it does not clear whole, whoever
//! wrote the target's contents (issue #34069). The table used to load a
//! target only when an earlier job had stored to its address, so a texture
//! filled by `glTexImage2D` and then drawn into without a clear lost every
//! pixel the draw left alone.
//!
//! GL calls go through `yakogl_backend_v3d71` on the OSAL mock of
//! tests/v3d71_table_rig/mod.rs, and each submitted job's generic tile list
//! (written by the real driver/src/v3d/v3d_job71.c) is read for its colour
//! loads and stores:
//!
//! * an uploaded texture, a small quad, no clear: the job loads the texture's
//!   storage, which holds the uploaded texels when the job is submitted;
//! * a whole clear first: no load; a scissored clear: a load;
//! * two targets: each is loaded from its own storage, and a `GL_NONE` draw
//!   buffer, which has none, is not;
//! * a frame cut by `glFlush` after its clear: the first job loads nothing,
//!   the second loads what the first stored;
//! * the first frame of the window surface, drawn without a clear: a load, as
//!   on V3D 4.2 (src/v3d/backend.rs `Job::ZERO`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_colour_load
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//!
//! ES 3.0 only: two draw buffers.
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
#![cfg(not(feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with, rig, Kick, Rig, GPU_BASE, GPU_BYTES};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

/// The side of the window and of every texture.
const W: GLsizei = 64;
const TEXEL_BYTES: usize = (W * W * 4) as usize;

const VS: &str = "#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n\0";
const FS: &str = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 o_0;\n\
                  void main() { o_0 = vec4(1.0, 0.5, 0.0, 1.0); }\n\0";
const FS_TWO: &str = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 o_0;\n\
                      layout(location = 1) out vec4 o_1;\n\
                      void main() { o_0 = vec4(1.0, 0.5, 0.0, 1.0); o_1 = vec4(0.0, 0.5, 1.0, 1.0); }\n\0";

/* ---- the jobs ------------------------------------------------------------------------- */

/// `Start Address of Generic Tile List` (code 20), `Store Tile Buffer
/// General` (29) and `Load Tile Buffer General` (30), whose Buffer field is
/// the low nibble after the code byte (0..7: that render target) and whose
/// Address starts at bit 64 (v3d_packet.xml, version 71).
const GENERIC_TILE_LIST: u8 = 20;
const STORE: u8 = 29;
const LOAD: u8 = 30;
const PACKET_BYTES: usize = 13;

/// The (render target, address) pairs of one job's colour loads and stores.
#[derive(Debug, PartialEq, Eq)]
struct Moves {
    loads: Vec<(u8, u32)>,
    stores: Vec<(u8, u32)>,
}

fn moves(k: &Kick) -> Moves {
    let rcl = k.rcl();
    let word = |i: usize| u32::from_le_bytes(rcl[i..i + 4].try_into().unwrap());
    let (start, end) = (0..rcl.len().saturating_sub(8))
        .filter(|&i| rcl[i] == GENERIC_TILE_LIST)
        .map(|i| (word(i + 1), word(i + 5)))
        .find(|&(s, e)| s >= GPU_BASE && s < e && ((e - GPU_BASE) as usize) <= GPU_BYTES && e - s < 4096)
        .expect("the render list names no generic tile list");
    let l = k.at(start, (end - start) as usize);
    let of = |code: u8| {
        (0..l.len().saturating_sub(PACKET_BYTES))
            .filter(|&i| l[i] == code && l[i + 1] & 0xf < 8)
            .map(|i| (l[i + 1] & 0xf, u32::from_le_bytes(l[i + 9..i + 13].try_into().unwrap())))
            /* a byte of another packet with the same value names no memory */
            .filter(|&(_, a)| a >= GPU_BASE && ((a - GPU_BASE) as usize) < GPU_BYTES)
            .collect()
    };
    Moves { loads: of(LOAD), stores: of(STORE) }
}

/// Every job submitted so far, none of its draws refused.
fn jobs() -> Vec<Moves> {
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    kicks().iter().map(moves).collect()
}

/* ---- the GL calls --------------------------------------------------------------------- */

struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

/// A context with a small quad (a quarter of the target's side) bound.
fn gl() -> Gl {
    let rig = rig();
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    // SAFETY: the OSAL and the table are installed; the rig's lock makes this
    // the only context, current until `Gl` is dropped.
    unsafe {
        let ctx = gl_context_create(W as u32, W as u32);
        assert!(!ctx.is_null());
        let v: [f32; 12] = [-0.25, -0.25, 0.25, -0.25, 0.25, 0.25, -0.25, -0.25, 0.25, 0.25, -0.25, 0.25];
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        let bytes = core::mem::size_of_val(&v) as GLsizeiptr;
        glBufferData(GL_ARRAY_BUFFER, bytes, v.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, core::ptr::null());
        glEnableVertexAttribArray(0);
        glViewport(0, 0, W, W);
        Gl { ctx, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `gl` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn use_program(fs: &str) {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
}

/// The texels uploaded into texture `n`.
fn texels(n: u8) -> Vec<u8> {
    (0..TEXEL_BYTES / 4).flat_map(|i| [(i & 0xff) as u8, (i >> 8) as u8, n, 0xff]).collect()
}

/// A framebuffer, bound, whose colour attachment n is a texture holding
/// `texels(n)`.
unsafe fn uploaded_targets(count: u8) {
    let mut fbo: GLuint = 0;
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    let points: Vec<GLenum> = (0..count).map(|n| GL_COLOR_ATTACHMENT0 + GLenum::from(n)).collect();
    for (n, &point) in points.iter().enumerate() {
        let data = texels(n as u8);
        let p = data.as_ptr() as *const c_void;
        let mut t: GLuint = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        glFramebufferTexture2D(GL_FRAMEBUFFER, point, GL_TEXTURE_2D, t, 0);
    }
    glDrawBuffers(points.len() as GLsizei, points.as_ptr());
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
}

unsafe fn draw() {
    glDrawArrays(GL_TRIANGLES, 0, 6);
    assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
}

/* ---- the tests ------------------------------------------------------------------------ */

#[test]
fn an_uploaded_texture_is_loaded_by_the_first_draw_into_it() {
    let _gl = gl();
    // SAFETY: `_gl`'s context is current.
    unsafe {
        use_program(FS);
        uploaded_targets(1);
        draw();
        glFinish();
    }
    let j = jobs();
    assert_eq!(j.len(), 1, "{j:x?}");
    assert_eq!(j[0].stores.len(), 1, "{j:x?}");
    assert_eq!(j[0].loads, j[0].stores, "the target's own pixels are loaded");
    let found = kicks()[0].at(j[0].loads[0].1, TEXEL_BYTES).to_vec();
    assert!(found == texels(0), "the loaded image holds the uploaded texels");
}

#[test]
fn a_whole_clear_needs_no_load_and_a_scissored_one_does() {
    let _gl = gl();
    // SAFETY: as above.
    unsafe {
        use_program(FS);
        uploaded_targets(1);
        glClear(GL_COLOR_BUFFER_BIT);
        draw();
        glFinish();
        uploaded_targets(1);
        glEnable(GL_SCISSOR_TEST);
        glScissor(4, 4, 16, 16);
        glClear(GL_COLOR_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        draw();
        glFinish();
    }
    let j = jobs();
    assert_eq!(j.len(), 2, "{j:x?}");
    assert_eq!((j[0].loads.len(), j[0].stores.len()), (0, 1), "cleared whole: {j:x?}");
    assert_eq!(j[1].stores.len(), 1, "{j:x?}");
    assert_eq!(j[1].loads, j[1].stores, "cleared in a box: {j:x?}");
}

#[test]
fn each_of_two_targets_is_loaded_from_its_own_storage() {
    let _gl = gl();
    // SAFETY: as above.
    unsafe {
        use_program(FS_TWO);
        uploaded_targets(2);
        draw();
        glFinish();
        glDrawBuffers(2, [GL_NONE, GL_COLOR_ATTACHMENT1].as_ptr());
        draw();
        glFinish();
    }
    let j = jobs();
    assert_eq!(j.len(), 2, "{j:x?}");
    assert_eq!(j[0].stores.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 1], "{j:x?}");
    assert_eq!(j[0].loads, j[0].stores, "{j:x?}");
    let first = &kicks()[0];
    for &(n, address) in &j[0].loads {
        assert!(first.at(address, TEXEL_BYTES) == texels(n), "target {n} holds its uploaded texels");
    }
    assert_eq!(j[1].stores, j[0].stores[1..], "target 1 alone has a buffer: {j:x?}");
    assert_eq!(j[1].loads, j[1].stores, "{j:x?}");
}

#[test]
fn a_frame_cut_after_its_clear_loads_in_the_second_job_only() {
    let _gl = gl();
    // SAFETY: as above.
    unsafe {
        use_program(FS);
        uploaded_targets(1);
        glClear(GL_COLOR_BUFFER_BIT);
        draw();
        glFlush();
        draw();
        glFinish();
    }
    let j = jobs();
    assert_eq!(j.len(), 2, "{j:x?}");
    assert!(j[0].loads.is_empty(), "{j:x?}");
    assert_eq!(j[1].loads, j[0].stores, "{j:x?}");
}

#[test]
fn the_windows_first_frame_without_a_clear_loads_it() {
    let _gl = gl();
    // SAFETY: as above.
    unsafe {
        use_program(FS);
        draw();
        glFinish();
    }
    let j = jobs();
    assert_eq!(j.len(), 1, "{j:x?}");
    assert_eq!(j[0].stores.len(), 1, "{j:x?}");
    assert_eq!(j[0].loads, j[0].stores, "{j:x?}");
}
