// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A draw's uniforms are in GPU memory once on the arch-7 path (the
//! Mali-G31), where the draw's frame has them for the GPU: the GL core
//! writes no copy of its own into that memory, which the boards map
//! uncached (`YakoglBackend::uniforms_host_only`). The CSF path's test, and
//! what the copy cost, is tests/mali_uniform_copies.rs.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_uniform_copies`, with and
//! without `--features report-es2`

use std::ffi::CString;
use std::ptr::{null, null_mut};

use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glFramebufferRenderbuffer, glGenFramebuffers,
    glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl_mali_panfrost::mock_g31;

const VS: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nvarying vec4 v;\n\
                  void main() { gl_Position = p + off; v = a; }\n";
const FS: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\n\
                  void main() { gl_FragColor = v * tint; }\n";

/// An ES `version` context with a 64x64 framebuffer of colour, depth and
/// stencil, current.
fn context(version: i32) {
    mock_g31::install();
    // SAFETY: EGL 1.5's and GL ES 2.0's calls on this thread; the attribute
    // lists end with EGL_NONE.
    unsafe {
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
        let (mut fbo, mut rb) = (0, [0; 2]);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glGenRenderbuffers(2, rb.as_mut_ptr());
        for (r, format) in rb.into_iter().zip([GL_RGBA8, GL_DEPTH24_STENCIL8_OES]) {
            glBindRenderbuffer(GL_RENDERBUFFER, r);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        }
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[0]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 64, 64);
    }
}

/// `vs` and `fs` linked, `p` and `a` at locations 0 and 1, and in use.
unsafe fn program(vs: &str, fs: &str) -> u32 {
    let p = glCreateProgram();
    for (kind, text) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
        let s = glCreateShader(kind);
        let text = CString::new(text).unwrap();
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glBindAttribLocation(p, 0, c"p".as_ptr());
    glBindAttribLocation(p, 1, c"a".as_ptr());
    glLinkProgram(p);
    let mut ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    assert_eq!(ok, 1, "{fs}");
    glUseProgram(p);
    p
}

/// How many times `v` is in GPU memory.
fn copies(v: [f32; 4]) -> usize {
    let v: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    let count = |b: &[u8]| (0..b.len() / 4).filter(|i| b[4 * i..].starts_with(&v)).count();
    mock_g31::with(|m| m.bufs.iter().map(|(_, b, _)| count(b)).sum())
}

#[test]
fn a_draw_s_uniforms_are_in_gpu_memory_once() {
    context(2);
    // SAFETY: GL ES 2.0's calls on the current context, with live pointers.
    unsafe {
        let p = program(VS, FS);
        let (off, tint) = (glGetUniformLocation(p, c"off".as_ptr()), glGetUniformLocation(p, c"tint".as_ptr()));
        glClear(GL_COLOR_BUFFER_BIT);
        for k in 0..3 {
            let v = [100.5, 200.5].map(|at| [0, 1, 2, 3].map(|c| (4 * k + c) as f32 + at));
            glUniform4fv(off, 1, v[0].as_ptr());
            glUniform4fv(tint, 1, v[1].as_ptr());
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(glGetError(), GL_NO_ERROR);
            /* the open frame's last descriptors reach GPU memory at its end */
            glFlush();
            assert_eq!(v.map(copies), [1, 1], "draw {k}");
        }
        glFinish();
    }
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
}
