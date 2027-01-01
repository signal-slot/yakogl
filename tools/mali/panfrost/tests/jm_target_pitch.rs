// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Each colour target of a frame of several is written, and read back by the
//! next frame's preload, at the row pitch of its own storage: an image of its
//! width, a level of a chain (level 0's pitch), a native pixmap behind an
//! EGLImage (packed rows). A pixmap with rows that are not a multiple of 64
//! bytes is refused by name, and nothing is written: at a pitch rounded up,
//! its last rows would be past its end.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_target_pitch`
#![cfg(not(feature = "report-es2"))]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use yakogl::backend::draws_refused;
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::mali::genxml::v7::{
    Draw, FragmentJob, FragmentJobPayload, FramebufferParameters, RgbRenderTarget, SurfaceWithStride, Texture,
};
use yakogl_mali_panfrost::mock_g31;

/// The `N` bytes at the GPU address `at`.
fn bytes_at<const N: usize>(at: u64) -> [u8; N] {
    mock_g31::with(|m| {
        let (gpu, mem, _) = m
            .bufs
            .iter()
            .find(|(gpu, mem, _)| at >= *gpu && at - gpu + N as u64 <= mem.len() as u64)
            .unwrap_or_else(|| panic!("no buffer holds {N} bytes at {at:#x}"));
        mem[(at - gpu) as usize..][..N].try_into().unwrap()
    })
}

/// Two targets, each by its address and its row stride.
type Two = [(u64, u32); 2];

/// The last frame's two targets as it writes them, and as its preload reads
/// them (none when it starts from a clear).
fn two_targets() -> (Two, Option<Two>) {
    let job = mock_g31::with(|m| m.kicks.last().expect("a kick").fragment);
    let payload = bytes_at(job + FragmentJob::PAYLOAD_OFFSET as u64);
    let tagged = FragmentJobPayload::unpack(&payload).unwrap().framebuffer;
    /* the parameters and the padding, the depth/stencil's extension (tag bit
     * 1), then the targets */
    let fbd = tagged & !63;
    let first = fbd + 128 + if tagged & 2 != 0 { 64 } else { 0 };
    let written = [0, 1].map(|k| {
        let t = RgbRenderTarget::unpack(&bytes_at(first + k * RgbRenderTarget::LENGTH as u64)).unwrap();
        (t.writeback_buffer.base, t.writeback_buffer.row_stride)
    });
    let dcds = FramebufferParameters::unpack(&bytes_at(fbd)).unwrap().frame_shader_dcds;
    let read = (dcds != 0).then(|| {
        let textures = Draw::unpack(&bytes_at(dcds)).unwrap().textures;
        [0, 1].map(|k| {
            let t = Texture::unpack(&bytes_at(textures + k * Texture::LENGTH as u64)).unwrap();
            let s = SurfaceWithStride::unpack(&bytes_at(t.surfaces)).unwrap();
            (s.pointer, s.row_stride as u32)
        })
    });
    (written, read)
}

unsafe fn context() {
    mock_g31::install();
    let dpy = eglGetDisplay(null_mut());
    assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
    let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
    let (mut cfg, mut n) = (null_mut(), 0);
    assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
    let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
    let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE].as_ptr());
    assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
    let p = glCreateProgram();
    for (kind, text) in [
        (GL_VERTEX_SHADER, c"#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n"),
        (
            GL_FRAGMENT_SHADER,
            c"#version 300 es\nlayout(location = 0) out highp vec4 a;\nlayout(location = 1) out highp vec4 b;\n\
              void main() { a = vec4(0.25); b = vec4(0.75); }\n",
        ),
    ] {
        let s = glCreateShader(kind);
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glLinkProgram(p);
    glUseProgram(p);
    let mut fbo = 0;
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT0 + 1].as_ptr());
    assert_eq!(glGetError(), GL_NO_ERROR);
}

/// A renderbuffer of the GL core's own storage.
unsafe fn own(w: i32) -> u32 {
    let mut r = 0;
    glGenRenderbuffers(1, &mut r);
    glBindRenderbuffer(GL_RENDERBUFFER, r);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, w, w);
    r
}

/// An EGLImage of a native pixmap `w` by `w`, its rows packed, and where its
/// memory is: `off` bytes into a buffer.
unsafe fn pixmap(w: i32, off: u64) -> (*mut c_void, u64) {
    own(w + 64);
    let phys = mock_g31::with(|m| m.bufs.last().expect("the storage just made").0) + off;
    let mut native = GlesNativeWindow {
        phys,
        width: w as u32,
        height: w as u32,
        stride_bytes: 4 * w as u32,
        format: GLES_NATIVE_FORMAT_RGBA8888,
    };
    let of = (&raw mut native).cast();
    let img = eglCreateImageKHR(eglGetDisplay(null_mut()), null_mut(), EGL_NATIVE_PIXMAP_KHR as _, of, null());
    assert!(!img.is_null());
    (img, phys)
}

/// A renderbuffer whose storage is an EGLImage's.
unsafe fn imported(img: *mut c_void) -> u32 {
    let mut r = 0;
    glGenRenderbuffers(1, &mut r);
    glBindRenderbuffer(GL_RENDERBUFFER, r);
    glEGLImageTargetRenderbufferStorageOES(GL_RENDERBUFFER, img);
    r
}

unsafe fn attach(point: u32, r: u32) {
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + point, GL_RENDERBUFFER, r);
}

/// A frame of one draw, after a clear or from the old images.
unsafe fn frame(w: i32, clear: bool) {
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glViewport(0, 0, w, w);
    if clear {
        glClear(GL_COLOR_BUFFER_BIT);
    }
    glDrawArrays(GL_TRIANGLES, 0, 3);
    glFinish();
}

/// Two frames of the bound framebuffer, `w` wide: each target at its own row
/// stride (`strides`) in the write and in the second frame's preload.
unsafe fn drawn(what: &str, w: i32, strides: [u32; 2]) -> [u64; 2] {
    frame(w, true);
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}");
    let (cleared, none) = two_targets();
    assert!(none.is_none(), "{what}: a frame that starts from a clear loads nothing");
    assert_eq!(cleared.map(|t| t.1), strides, "{what}: written");
    frame(w, false);
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: again");
    assert_eq!(two_targets(), (cleared, Some(cleared)), "{what}: read back and written");
    cleared.map(|t| t.0)
}

#[test]
fn each_target_has_the_row_pitch_of_its_own_storage() {
    // SAFETY: EGL's and GL's calls on this thread, their pointers live.
    unsafe {
        context();
        attach(0, own(100));
        attach(1, own(100));
        drawn("two of the GL core's, 100 wide", 100, [448, 448]);

        /* 100 RGBA8 pixels a row in 400 bytes: 448 a row ends past it */
        let (img, _) = pixmap(100, 0);
        let packed = imported(img);
        for (a, b) in [(own(100), packed), (packed, own(100))] {
            attach(0, a);
            attach(1, b);
            let (kicks, refused) = (mock_g31::with(|m| m.kicks.len()), draws_refused());
            for clear in [true, false] {
                frame(100, clear);
                assert_ne!(glGetError(), GL_NO_ERROR);
            }
            assert!(draws_refused() > refused);
            assert_eq!(mock_g31::with(|m| m.kicks.len()), kicks, "nothing is written");
        }

        /* rows that are 64 bytes' multiple as they came */
        let (img, phys) = pixmap(96, 0);
        attach(0, own(96));
        attach(1, imported(img));
        assert_eq!(drawn("a pixmap 96 wide", 96, [384, 384])[1], phys);

        /* the same rows, 32 bytes past a multiple of 64: the GPU's texture
         * unit, which reads the old image back, refuses it */
        let (img, _) = pixmap(96, 32);
        attach(1, imported(img));
        let kicks = mock_g31::with(|m| m.kicks.len());
        frame(96, false);
        assert_ne!(glGetError(), GL_NO_ERROR);
        assert_eq!(mock_g31::with(|m| m.kicks.len()), kicks);

        /* level 1 of a chain 128 wide: level 0's pitch */
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, 128, 128);
        let level = |point| {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + point, GL_TEXTURE_2D, t, 1);
        };
        attach(0, own(64));
        level(1);
        drawn("a level second", 64, [256, 512]);
        level(0);
        attach(1, own(64));
        drawn("a level first", 64, [512, 256]);
    }
}
