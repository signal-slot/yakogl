// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The tests of framebuffer.rs: what they share; each topic is a file of tests/.

use super::*;
use crate::gl::state::{glClear, glClearColor, glFlush, glGetError, glPixelStorei};
use crate::gl::texture::{
    glBindTexture, glCopyTexSubImage2D, glDeleteTextures, glGenTextures, glIsTexture, glTexImage2D,
};
use crate::osal::OSAL_MEM_DATA;
use crate::testutil::{gpu_render, CacheOp, MemEvent, TestGl, HEAP_DATA};
use std::vec::Vec;

mod attachment_queries;
mod attachments;
mod colour_attachments;
mod completeness;
mod contents_gone;
mod deleting_attached;
mod es3_entry_points;
#[cfg(not(feature = "report-es2"))]
mod es3_texture_bits;
mod external_storage;
mod integer_surface;
mod level_face_layer;
mod negative_api_enums;
mod objects;
mod orphan_rule;
mod pure_helpers;
mod read_pixels;
mod readback_cache;
mod render_target;
mod renderbuffer_objects;
mod renderbuffer_queries;
mod renderbuffer_storage;
mod round2_regressions;
mod upstream_sync;

fn gen_fb() -> GLuint {
    let mut n: GLuint = 0;
    // SAFETY: room for one name.
    unsafe { glGenFramebuffers(1, &mut n) };
    n
}

fn gen_rb() -> GLuint {
    let mut n: GLuint = 0;
    // SAFETY: room for one name.
    unsafe { glGenRenderbuffers(1, &mut n) };
    n
}

/// A new framebuffer, bound.
fn bound_fb() -> GLuint {
    let fb = gen_fb();
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    fb
}

/// A new renderbuffer, bound, with storage.
fn rb_with_storage(format: GLenum, w: GLsizei, h: GLsizei) -> GLuint {
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, format, w, h);
    }
    rb
}

/// A name only: generated, never bound, so no texture object yet.
fn gen_tex() -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: room for one name.
    unsafe { glGenTextures(1, &mut t) };
    t
}

fn attachment_param(attachment: GLenum, pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: room for one value.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, attachment, pname, &mut v) };
    v
}

/// A new 2D texture, bound, with (uninitialised) RGBA storage.
fn tex_with_storage(w: GLsizei, h: GLsizei) -> GLuint {
    let mut t: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    t
}

/// A 24-bit depth texture's internal format: GL_DEPTH_COMPONENT24 is
/// ES 3.0's; the ES 2.0 surface (GL_OES_depth_texture) names it unsized.
const DEPTH24_TEX: GLenum = if crate::REPORT_ES2 { GL_DEPTH_COMPONENT } else { GL_DEPTH_COMPONENT24 };

/// A new 2D depth texture (`GL_DEPTH_COMPONENT`, `GL_UNSIGNED_SHORT`) or
/// depth-stencil texture (`GL_DEPTH_STENCIL`, `GL_UNSIGNED_INT_24_8`),
/// bound, with storage: the formats dEQP-GLES2 fbo.completeness makes
/// through GL_OES_depth_texture and GL_OES_packed_depth_stencil. The
/// ES 3.0 report has no such extension and makes only a sized depth
/// format an attachment (4.4.4.2), so there the internal format is the
/// sized one of the same upload (GL_DEPTH_COMPONENT16,
/// GL_DEPTH24_STENCIL8).
fn depth_tex(format: GLenum, w: GLsizei, h: GLsizei) -> GLuint {
    let type_ = if format == GL_DEPTH_STENCIL { GL_UNSIGNED_INT_24_8 } else { GL_UNSIGNED_SHORT };
    let internal = match format {
        _ if crate::REPORT_ES2 => format,
        GL_DEPTH_STENCIL => GL_DEPTH24_STENCIL8,
        _ => GL_DEPTH_COMPONENT16,
    };
    let mut t: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, w, h, 0, format, type_, core::ptr::null());
    }
    t
}

fn attach_tex(attachment: GLenum, tex: GLuint) {
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, attachment, GL_TEXTURE_2D, tex, 0) };
}

fn attach_rb(attachment: GLenum, rb: GLuint) {
    // SAFETY: plain GL call.
    unsafe { glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rb) };
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
}

/// glGetFramebufferAttachmentParameteriv; -1 when nothing was written.
fn fb_param(attachment: GLenum, pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: `v` is a writable GLint.
    unsafe { glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, attachment, pname, &mut v) };
    v
}

/// glGetRenderbufferParameteriv; -1 when nothing was written.
fn rb_param(pname: GLenum) -> GLint {
    let mut v: GLint = -1;
    // SAFETY: `v` is a writable GLint.
    unsafe { glGetRenderbufferParameteriv(GL_RENDERBUFFER, pname, &mut v) };
    v
}

/// The test pattern's RGBA texel at column `x` of stored row `row`.
fn px(x: usize, row: usize) -> [u8; 4] {
    [x as u8 + 1, row as u8 + 0x10, 0xAB, 0xCD]
}

/// The GPU renders a linear RGBA8888 store of `h` rows at `pitch` texels
/// per row: [`px`], the padding texels beyond `w` get 0xEE. The CPU view
/// sees it only after glReadPixels invalidates it.
fn fill_rgba(mem: &OsalGpuMem, pitch: usize, w: usize, h: usize) {
    assert!(mem.size >= pitch * h * 4);
    let mut bytes = std::vec![0u8; pitch * h * 4];
    for row in 0..h {
        for x in 0..pitch {
            let v = if x < w { px(x, row) } else { [0xEE; 4] };
            bytes[(row * pitch + x) * 4..][..4].copy_from_slice(&v);
        }
    }
    gpu_render(mem.gpu, &bytes);
}

const SENTINEL: u8 = 0x77;

/// glReadPixels(RGBA, UNSIGNED_BYTE) into a buffer pre-filled with SENTINEL.
fn read(x: GLint, y: GLint, w: GLsizei, h: GLsizei) -> Vec<u8> {
    let mut out = std::vec![SENTINEL; w as usize * h as usize * 4];
    // SAFETY: `out` holds h rows of w RGBA pixels.
    unsafe { glReadPixels(x, y, w, h, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void) };
    out
}

fn pixel(buf: &[u8], w: usize, x: usize, j: usize) -> [u8; 4] {
    let o = (j * w + x) * 4;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

/// A second context whose default surface is caller-mapped memory of a
/// given `GLES_SURF_*` format; current while it lives. Dropping it destroys
/// the context, frees the surface and makes the TestGl context current again.
struct SurfaceCtx<'a> {
    gl: &'a TestGl,
    ctx: *mut GlContext,
    mem: OsalGpuMem,
}

impl<'a> SurfaceCtx<'a> {
    fn new(gl: &'a TestGl, w: u32, h: u32, format: u8, bytes: usize) -> Self {
        let mut mem = OsalGpuMem::ZERO;
        assert_eq!(osal::gpu_alloc(HEAP_DATA, bytes, OSAL_MEM_DATA, &mut mem), 0);
        // SAFETY: `mem` is a live descriptor; the pool has a free slot.
        let ctx = unsafe { context::gl_context_create_for_surface(&mut mem, w, h, format, 1, context::GROUP_NONE) };
        assert!(!ctx.is_null());
        SurfaceCtx { gl, ctx, mem }
    }

    /// The GPU renders `bytes` at `off` of the surface.
    fn render(&self, off: usize, bytes: &[u8]) {
        gpu_render(self.mem.gpu + off as u64, bytes);
    }
}

impl Drop for SurfaceCtx<'_> {
    fn drop(&mut self) {
        // SAFETY: the context is ours and no reference to it is live.
        unsafe {
            context::gl_context_destroy(self.ctx);
            context::gl_context_set_current(self.gl.ctx());
        }
        osal::gpu_free(&mut self.mem);
    }
}

/// The storage the bound framebuffer renders into.
fn target_gpu(gl: &TestGl) -> u64 {
    fb_target(gl.ctx()).expect("a complete framebuffer").0.gpu
}
