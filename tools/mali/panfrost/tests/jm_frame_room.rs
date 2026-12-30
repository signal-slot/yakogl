// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame that its draws have filled can still be ended: the draws leave
//! room for the descriptors and the shaders its end takes
//! (src/mali/jm/frame.rs `END_DESC_BYTES`, `END_CODE_BYTES`). Before, a frame
//! was split only when a draw did not fit, and when less was left than the
//! end needs, every draw of the frame was lost and glDraw* gave
//! GL_OUT_OF_MEMORY. How much is left depends on the sizes of the draws
//! before, so the frames here are filled from different places.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_frame_room`, with and
//! without `--features report-es2`

use std::ffi::CString;
use std::ptr::{null, null_mut};

use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glDeleteShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl_mali_panfrost::mock_g31;

/// A program that draws points at `at`, in the colour the text `colour`
/// makes of the uniform `u` and the varying `v`; in use.
unsafe fn program(colour: &str) -> u32 {
    let p = glCreateProgram();
    let vs = "attribute vec4 a;\nuniform vec4 at;\nvarying vec4 v;\nvoid main() { gl_Position = at; gl_PointSize = 1.0; v = a; }\n";
    let fs = format!(
        "precision highp float;\nuniform vec4 u;\nvarying vec4 v;\nvoid main() {{ gl_FragColor = {colour}; }}\n"
    );
    for (kind, text) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, &fs)] {
        let s = glCreateShader(kind);
        let text = CString::new(text).unwrap();
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
        glDeleteShader(s);
    }
    glLinkProgram(p);
    let mut ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    assert_eq!(ok, 1, "{colour}");
    glUseProgram(p);
    p
}

fn kicks() -> usize {
    mock_g31::with(|m| m.kicks.len())
}

fn nothing_lost(what: &str) {
    // SAFETY: a plain GL call.
    let error = unsafe { glGetError() };
    let lost = yakogl::backend::yakogl_gpu_work_lost();
    assert_eq!((error, lost, yakogl::backend::yakogl_draws_refused()), (0, 0, 0), "{what}: GL error, lost, refused");
}

#[test]
fn a_full_frame_can_be_ended() {
    mock_g31::install();
    // SAFETY: EGL 1.5's and GL ES 2.0's calls on this thread, with live
    // pointers; the attribute lists end with EGL_NONE.
    unsafe {
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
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
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);

        /* two programs whose draws take different room */
        let programs = [program("u"), program("u + v")];

        /* a cleared frame, then two that start from the one before: their
         * ends load the colour, the depth and the stencil */
        for shift in 0..16 {
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            let start = kicks();
            for k in 0.. {
                glUseProgram(programs[usize::from(k % 200 >= shift)]);
                glDrawArrays(GL_POINTS, 0, 1);
                if kicks() == start + 3 {
                    break;
                }
                assert!(k < 20000, "no frame was split");
            }
            nothing_lost(&format!("{shift} small draws first"));
            glFlush();
            nothing_lost(&format!("{shift} small draws first, the last frame"));
        }

        /* the code: programs of their own, drawn once each */
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        let start = kicks();
        for k in 0.. {
            let p = program(&format!("sin(u * {k}.5) + cos(u.yzwx * {k}.25) * exp2(u.zwxy + {k}.0)"));
            glDrawArrays(GL_POINTS, 0, 1);
            glUseProgram(0);
            glDeleteProgram(p);
            if kicks() == start + 2 {
                break;
            }
            assert!(k < 2000, "no frame was split");
        }
        nothing_lost("a frame full of programs");
        glFlush();
        nothing_lost("a frame full of programs, the last frame");
    }
}
