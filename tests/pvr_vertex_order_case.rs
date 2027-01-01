// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The shaders of gl_test case 273 (`vtxorder`,
//! driver/tools/pvrlab/gl_test.c `case_vtxorder`) on the PowerVR compiler:
//! each compiles, links through the GL API and draws as the case draws it
//! (the slow pass blended with `GL_ONE, GL_ONE`, a grid program with its
//! samplers bound), with no GL error. The sources are read from gl_test.c's
//! string literals, so what is compiled here is what the board compiles.
//!
//! What the case says about the GPU only a board run shows; that the back end
//! fences such a kick's geometry is tests/pvr_vertex_tex_order.rs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vertex_order_case
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::{c_char, CStr};
use std::ffi::CString;

use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;

const GL_TEST_C: &str = include_str!("../driver/tools/pvrlab/gl_test.c");

/// The text of `static const char <sym>[] = "..." "...";` in gl_test.c
/// (C string literals whose only escape is `\n`).
fn source(sym: &str) -> String {
    let head = format!("static const char {sym}[] =\n");
    let at = GL_TEST_C.find(&head).unwrap_or_else(|| panic!("{sym} not in gl_test.c"));
    let rest = &GL_TEST_C[at + head.len()..];
    let mut out = String::new();
    for line in rest.lines() {
        let line = line.trim();
        let last = line.ends_with(';');
        let lit = line
            .trim_end_matches(';')
            .strip_prefix('"')
            .and_then(|l| l.strip_suffix('"'))
            .unwrap_or_else(|| panic!("{sym}: {line:?}"));
        out.push_str(&lit.replace("\\n", "\n"));
        if last {
            return out;
        }
    }
    panic!("{sym} has no end");
}

fn shader(ty: GLenum, sym: &str) -> GLuint {
    let c = CString::new(source(sym)).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{sym} did not compile: {:?}", logs());
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs} with {fs} does not link: {:?}", logs());
        p
    }
}

fn uniform(p: GLuint, name: &CStr) -> GLint {
    // SAFETY: a NUL-terminated name.
    let at = unsafe { glGetUniformLocation(p, name.as_ptr()) };
    assert!(at >= 0, "{name:?} is an active uniform");
    at
}

/// The program's one attribute, fed from client memory for `draw`.
fn with_attribute(p: GLuint, name: &CStr, draw: impl FnOnce()) {
    static VERTS: [f32; 12] = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0];
    // SAFETY: plain GL calls; VERTS holds the six vec2 that are drawn.
    unsafe {
        let a = glGetAttribLocation(p, name.as_ptr());
        assert!(a >= 0, "{name:?} is an active attribute");
        glVertexAttribPointer(a as GLuint, 2, GL_FLOAT, 0, 0, VERTS.as_ptr().cast());
        glEnableVertexAttribArray(a as GLuint);
        draw();
        glDisableVertexAttribArray(a as GLuint);
    }
}

#[test]
fn the_cases_shaders_link_and_draw_on_the_powervr_compiler() {
    let _r = rig(Setup::TODAY);
    let (map0, map1, out) = (texture(PAGE), texture(PAGE), texture(PAGE));
    let (f0, f_out) = (fbo(map0), fbo(out));

    let slow = program("vor_slow_vs", "vor_slow_fs");
    let (col, zero, one) = (uniform(slow, c"u_col"), uniform(slow, c"u_zero"), uniform(slow, c"u_one"));
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, f0);
        glUseProgram(slow);
        glUniform1f(zero, 0.0);
        glUniform1f(one, 1.0);
        glUniform4f(col, 0.5, 0.0, 0.0, 1.0);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    with_attribute(slow, c"a_pos", || unsafe { glDrawArrays(GL_TRIANGLES, 0, 6) });
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_BLEND);
        assert_eq!(glGetError(), GL_NO_ERROR, "the slow pass: {:?}", logs());
    }

    for (vs, maps) in [("vor_one_vs", 1), ("vor_two_vs", 2), ("vor_mip_vs", 1)] {
        let p = program(vs, "vor_grid_fs");
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, f_out);
            glUseProgram(p);
            glUniform1i(uniform(p, c"u_map0"), 0);
            if maps > 1 {
                glUniform1i(uniform(p, c"u_map1"), 1);
                glActiveTexture(GL_TEXTURE1);
                glBindTexture(GL_TEXTURE_2D, map1);
                glActiveTexture(GL_TEXTURE0);
            }
            glBindTexture(GL_TEXTURE_2D, map0);
        }
        with_attribute(p, c"a_uv", || unsafe { glDrawArrays(GL_TRIANGLES, 0, 6) });
        // SAFETY: a plain GL call.
        assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{vs}: {:?}", logs());
    }
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let kicks = kicks();
    assert!(kicks.len() >= 2, "the passes reached the back end: {kicks:?}");
}
