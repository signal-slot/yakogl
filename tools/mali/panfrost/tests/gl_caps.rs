// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the library reports on a G31 (arch 7, over the mock OSAL) is what
//! src/mali/jm/ draws (issue #34284): the bring-up installs arch 7's table
//! (`mali::backend::jm_table`) and the facts beside it, over the installed
//! one (pf_deqp's instrument has wrapped it by then), so an ES 3.0 context
//! is told of one draw buffer, no samples, no integer colour target and no 4x
//! config, where arch 10's table reports each. An instanced draw is one draw
//! of jm/, whatever its divisors, and an occlusion query counts it. When jm/
//! gains one of
//! these, its table and this test change together.
//!
//! `cargo test -p yakogl-mali-panfrost --test gl_caps`
#![cfg(not(feature = "report-es2"))]

use std::ffi::CStr;

use yakogl::backend::{
    rt_format_drawable, yakogl_draws_refused, GLES_SURF_RGBA32UI, GLES_SURF_RGBA8888, GLES_SURF_SRGB8_A8,
};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArraysInstanced;
use yakogl::gl::egl::{eglChooseConfig, eglGetDisplay, eglTerminate};
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries, glGetQueryObjectuiv};
use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::{glGetError, glGetIntegerv, glGetString};
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribDivisor, glVertexAttribPointer};
use yakogl_mali_panfrost::gl_tri::{self, GlScene};
use yakogl_mali_panfrost::{instrument, mock_g31};

fn geti(p: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: a plain GL query of one integer.
    unsafe { glGetIntegerv(p, &mut v) };
    v
}

fn table() -> *const yakogl::backend::YakoglBackend {
    // SAFETY: the one test of this binary runs on one thread.
    unsafe { yakogl::backend::g_backend }
}

#[test]
fn a_g31_reports_what_the_job_manager_path_draws() {
    mock_g31::install();
    // SAFETY: single-threaded, before the first EGL or GL call, once.
    unsafe { instrument::install_backend() };
    let wrapped = table();
    /* EGL, a context, a program of attributes 0 and 1, one frame */
    gl_tri::run(GlScene::PfTri).expect("the triangle runs");
    // SAFETY: both are the installed tables, live statics.
    let (jm, base) = unsafe { (&*table(), &*wrapped) };
    assert!(!core::ptr::eq(jm, base), "the bring-up installs arch 7's table");
    assert_eq!(jm.draw.map(|f| f as usize), base.draw.map(|f| f as usize), "with the instrument's draw");

    // SAFETY: plain GL and EGL calls on the thread the context is current on.
    unsafe {
        let version = CStr::from_ptr(glGetString(GL_VERSION).cast()).to_string_lossy();
        assert!(version.starts_with("OpenGL ES 3.0"), "{version}");
        assert_eq!(geti(GL_MAX_DRAW_BUFFERS), 1);
        assert_eq!(geti(GL_MAX_COLOR_ATTACHMENTS), 1);
        assert_eq!(geti(GL_MAX_SAMPLES), 1);
        assert_eq!(glGetError(), GL_NO_ERROR);

        assert!(rt_format_drawable(GLES_SURF_RGBA8888));
        assert!(rt_format_drawable(GLES_SURF_SRGB8_A8), "which arch 10 does not render");
        assert!(!rt_format_drawable(GLES_SURF_RGBA32UI));

        let dpy = eglGetDisplay(core::ptr::null_mut());
        let (mut cfg, mut n) = (core::ptr::null_mut(), -1);
        assert_ne!(eglChooseConfig(dpy, [EGL_SAMPLES, 4, EGL_NONE].as_ptr(), &mut cfg, 1, &mut n), 0);
        assert_eq!(n, 0, "no 4x config");

        /* the triangle's program is still current; the arrays are fresh:
         * colours advance every second instance */
        let pos = yakogl_mali_panfrost::tri::POSITIONS;
        let col = [[1.0f32, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0]];
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, pos.as_ptr().cast());
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 0, col.as_ptr().cast());
        let refused = yakogl_draws_refused();
        for divisor in [1, 2, 3] {
            glVertexAttribDivisor(1, divisor);
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2 * divisor as GLsizei);
            assert_eq!((glGetError(), yakogl_draws_refused() - refused), (GL_NO_ERROR, 0), "divisor {divisor}");
        }
        /* the mock runs no draw, so the counter keeps the 0 of its begin */
        for target in [GL_ANY_SAMPLES_PASSED, GL_ANY_SAMPLES_PASSED_CONSERVATIVE] {
            let (mut q, mut passed) = (0, 7);
            glGenQueries(1, &mut q);
            glBeginQuery(target, q);
            glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
            glEndQuery(target);
            glGetQueryObjectuiv(q, GL_QUERY_RESULT, &mut passed);
            assert_eq!((glGetError(), yakogl_draws_refused() - refused, passed), (GL_NO_ERROR, 0, 0), "{target:#x}");
        }

        glUseProgram(0);
        assert_ne!(eglTerminate(dpy), 0);
    }
    /* eglTerminate leaves the GPU up for the next eglInitialize */
    yakogl::backend::shutdown();
    assert!(core::ptr::eq(table(), wrapped), "the shutdown puts the table back");
}
