// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The shaders of the pictures `const_array` and `const_loop`
//! (src/pictures/names.rs) are compiled as the same shaders with a name of
//! its own for each constant and variable: the GPU executes the same bytes.
//! The library is the one `pf_app` links and the calls are its calls, so
//! that this fails where a board would show the wrong colour.
//!
//! `cargo test -p yakogl-mali-panfrost --test pictures_names`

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
use yakogl_mali_panfrost::pictures::names::NAMES;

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

/// The bytes the GPU executes in a draw of the program of `vs` and `fs`.
fn code(vs: &str, fs: &str) -> Vec<u8> {
    let executed = |clear: bool| {
        mock_g31::with(|m| {
            let mut all = vec![];
            for b in m.bufs.iter_mut().filter(|b| b.2 & OSAL_MEM_GPU_EXEC != 0) {
                all.extend(b.1.iter().copied());
                if clear {
                    b.1.fill(0);
                }
            }
            let first = all.iter().position(|x| *x != 0).unwrap_or(all.len());
            let last = all.iter().rposition(|x| *x != 0).map_or(first, |l| l + 1);
            all[first..last].to_vec()
        })
    };
    executed(true);
    // SAFETY: GL ES 2.0's calls on the current context.
    unsafe {
        let program = glCreateProgram();
        for (kind, text) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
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
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
    executed(false)
}

/// `text` with `old` renamed to `new` from `from` up to `to`.
fn renamed(text: &str, from: &str, to: &str, old: &str, new: &str) -> String {
    let (head, rest) = text.split_once(from).expect(from);
    let (part, tail) = rest.split_once(to).expect(to);
    assert!(part.contains(old));
    format!("{head}{from}{}{to}{tail}", part.replace(old, new))
}

#[test]
fn a_name_of_two_scopes_is_compiled_as_two_names() {
    mock_g31::install();
    context();
    for p in NAMES {
        let free = match p.name {
            "const_array" => renamed(p.fs, "vec4 g()", "void main", "N", "Count"),
            "const_loop" => renamed(p.fs, "for (int ", "gl_FragColor", "i", "k"),
            n => panic!("{n}: say which name to free"),
        };
        assert_ne!(free, p.fs);
        let (own, want) = (code(p.vs, p.fs), code(p.vs, &free));
        assert!(!want.is_empty(), "{}: no program", p.name);
        assert!(own == want, "{}: another program than with free names", p.name);
    }
}
