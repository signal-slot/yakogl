// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 163 `drawbuf0` on the V3D 7.1 table: draw buffers
//! {GL_NONE, GL_COLOR_ATTACHMENT1} over two GL_RGBA8 attachments. The Pi 5
//! logged `yakogl/v3d71: flush: the job does not assemble (backend71:
//! v3d_job71 chose a 64x64 tile, limits71 64x32): not submitted` and lost
//! the draw (tools/cts/log/2026-12-24-pi5-gltest-0e958d2a-wide/).
//!
//! The tile size has two sources that backend71 compares: the C builder
//! (`v3d_job71_begin`, driver/src/v3d/v3d_job71.c) sums the bytes a pixel
//! of every render target with an address, and `backend71::admit_framebuffer`
//! (limits71's `choose_tile_size71_total`). Mesa 26.2.1's
//! `v3d_get_tile_buffer_size` (src/gallium/drivers/v3d/v3d_context.c) sums
//! only the colour buffers that have a texture: a GL_NONE slot keeps its
//! place but takes no tile-buffer bytes, so {NONE, ATT1} of RGBA8 is 4
//! bytes a pixel and `v3d_choose_tile_size` picks 64x64. The admission
//! counted the GL_NONE slot's format too (8 bytes: 64x32) and the job was
//! refused. Now it counts the slots with a buffer, as Mesa and the C do.
//!
//! * `admit_framebuffer` gives 64x64 for {NONE, RGBA8} and still 64x32 for
//!   two RGBA8 buffers;
//! * case 163's GL calls through the hooked table (the rig of
//!   tests/v3d71_table_rig, the C builder in the build) submit both jobs,
//!   log no `does not assemble` line and lose no work; the draw's job bins
//!   and renders with 64x64 tiles over its two render targets.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_case163_drawbuf0
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// glDrawBuffers is ES 3.0: an ES 2.0 build has no case 163.
#![cfg_attr(feature = "report-es2", allow(dead_code, unused_imports))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with, rig, Rig};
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
use yakogl::v3d::{backend71, ffi71, fill71};

/// gl_test's TW x TH.
const W: u32 = 64;
const H: u32 = 64;
const GL_RGBA8_SIZED: u32 = 0x8058;

/// gl_test's mrt3 pair (driver/tools/pvrlab/gl_test_shaders_es100.h).
const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 a_pos;\n\
                  void main()\n{\n    gl_Position = a_pos;\n}\n";
const FS: &str = "#version 300 es\nprecision mediump float;\n\
                  layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
                  layout(location = 2) out vec4 o2;\nvoid main()\n{\n\
                  \x20   o0 = vec4(1.0, 0.0, 0.0, 1.0);\n    o1 = vec4(0.0, 1.0, 0.0, 1.0);\n\
                  \x20   o2 = vec4(0.0, 0.0, 1.0, 1.0);\n}\n";

fn color(address: u32) -> fill71::ColorBuffer {
    fill71::ColorBuffer {
        gl_format: GL_RGBA8_SIZED,
        address,
        memory_format: ffi71::V3D_MEMORY_FORMAT_RASTER,
        height_in_ub_or_stride: W * 4,
    }
}

fn admitted_tile(colors: &[fill71::ColorBuffer]) -> (u32, u32) {
    let fb = fill71::Framebuffer { width: W, height: H, tile_alloc: 0x2000, flip_y: false, colors, ds: None };
    backend71::admit_framebuffer(&fb).unwrap_or_else(|e| panic!("{e}")).tile
}

#[test]
fn a_gl_none_slot_takes_no_tile_buffer_bytes() {
    // Mesa: {NONE, RGBA8} sums 4 bytes a pixel -> 64x64
    assert_eq!(admitted_tile(&[color(0), color(0x10_0000)]), (64, 64));
    // two RGBA8 buffers sum 8 -> 64x32, as before
    assert_eq!(admitted_tile(&[color(0x10_0000), color(0x20_0000)]), (64, 32));
    // the hole after a buffer is the same rule
    assert_eq!(admitted_tile(&[color(0x10_0000), color(0)]), (64, 64));
}

struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

impl Gl {
    fn new() -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W, H) };
        assert!(!ctx.is_null());
        Gl { ctx, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

unsafe fn program() {
    let compile = |ty: GLenum, src: &str| {
        let src = format!("{src}\0");
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, FS));
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
}

/// The binning list's tile size: its `NUMBER_OF_LAYERS` (code 119) then
/// `TILE_BINNING_MODE_CFG` (code 120; v3d_packet.xml at 7.1: Log2 Tile
/// Width at bit 8, Log2 Tile Height at bit 11, 8 pixels for 0).
fn bcl_tile(bcl: &[u8]) -> (u32, u32) {
    assert!(bcl.len() >= 4 && bcl[0] == 119 && bcl[2] == 120, "binning list starts {:02x?}", &bcl[..bcl.len().min(8)]);
    let b = u32::from(bcl[4]);
    (8 << (b & 7), 8 << ((b >> 3) & 7))
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn case_163_draws_with_mesas_64x64_tile() {
    let _gl = Gl::new();
    let quad: [[f32; 4]; 6] = [
        [-1.0, -1.0, 0.0, 1.0],
        [1.0, -1.0, 0.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0],
        [1.0, -1.0, 0.0, 1.0],
        [1.0, 1.0, 0.0, 1.0],
        [-1.0, 1.0, 0.0, 1.0],
    ];
    let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    let hole0 = [GL_NONE, GL_COLOR_ATTACHMENT1];
    // SAFETY: the context `Gl::new` made is current; every pointer is live.
    let err = unsafe {
        program();
        let mut tex: [GLuint; 2] = [0; 2];
        glGenTextures(2, tex.as_mut_ptr());
        let mut fbo: GLuint = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for n in 0..2 {
            glBindTexture(GL_TEXTURE_2D, tex[n]);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as GLint,
                W as GLsizei,
                H as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                core::ptr::null(),
            );
            glFramebufferTexture2D(GL_FRAMEBUFFER, both[n], GL_TEXTURE_2D, tex[n], 0);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glDrawBuffers(2, both.as_ptr());
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&quad) as GLsizeiptr,
            quad.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, core::ptr::null());
        glEnableVertexAttribArray(0);
        glDisable(GL_BLEND);
        glViewport(0, 0, W as GLsizei, H as GLsizei);
        glClearColor(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        glDrawBuffers(2, hole0.as_ptr());
        glDrawArrays(GL_TRIANGLES, 0, 6);
        let err = glGetError();
        glFinish();
        err
    };
    let logs = log_lines();
    assert_eq!(err, GL_NO_ERROR, "{logs:#?}");
    assert!(logs_with("does not assemble").is_empty(), "{logs:#?}");
    assert!(logs_with("GPU work lost").is_empty(), "{logs:#?}");
    let ks = kicks();
    assert_eq!(ks.len(), 2, "the clear's job and the draw's: {logs:#?}");
    // the control clear has two RGBA8 buffers: 8 bytes a pixel, 64x32
    assert_eq!(bcl_tile(ks[0].bcl()), (64, 32));
    // the draw's job: {NONE, ATT1}, 4 bytes a pixel, Mesa's 64x64
    assert_eq!(bcl_tile(ks[1].bcl()), (64, 64));
}
