// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 back end finds a draw's programs in the open frame without
//! reading the GPU's memory, which the boards map uncached
//! (src/mali/backend_jm.rs `jm_arenas`): the code there is overwritten
//! between two draws of one program, and the second draw still finds it. A
//! lookup that read it back would upload the program again.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_program_copy`

use std::ffi::CString;
use std::ptr::null_mut;

use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::program::{glAttachShader, glCreateProgram, glLinkProgram, glUseProgram};
use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use yakogl::gl::state::{glClear, glFlush, glGetError};
use yakogl::osal::OSAL_MEM_GPU_EXEC;
use yakogl_mali_panfrost::mock_g31;

const VS: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }\n";

/// A pbuffer's ES 2.0 context, current.
fn context() {
    // SAFETY: EGL 1.5's calls with NUL-terminated attribute lists.
    unsafe {
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
    }
}

/// The bytes that are not zero in the buffers the GPU executes from.
fn code_bytes() -> usize {
    mock_g31::with(|m| {
        let code = m.bufs.iter().filter(|b| b.2 & OSAL_MEM_GPU_EXEC != 0);
        code.map(|b| b.1.iter().filter(|x| **x != 0).count()).sum()
    })
}

#[test]
fn a_second_draw_finds_its_program_without_reading_the_gpu_memory() {
    mock_g31::install();
    context();
    // SAFETY: GL ES 2.0's calls on the current context.
    unsafe {
        let program = glCreateProgram();
        for (kind, text) in [(GL_VERTEX_SHADER, VS), (GL_FRAGMENT_SHADER, FS)] {
            let s = glCreateShader(kind);
            let text = CString::new(text).unwrap();
            glShaderSource(s, 1, &text.as_ptr(), std::ptr::null());
            glCompileShader(s);
            glAttachShader(program, s);
        }
        glLinkProgram(program);
        glUseProgram(program);
        glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_ne!(code_bytes(), 0, "the first draw uploads the program");
        mock_g31::with(|m| {
            for b in m.bufs.iter_mut().filter(|b| b.2 & OSAL_MEM_GPU_EXEC != 0) {
                b.1.fill(0);
            }
        });
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(code_bytes(), 0, "the second draw uploads it again");
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
}
