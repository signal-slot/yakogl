// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The precompiled table as an image's whole shader back end
//! (`precompiled-shaders` without `shaderc-online`), through the GL entry
//! points. The back end's own tests are yakogl-shaderc's
//! (src/shaderc/precompiled.rs).
//!
//! Feature set: `--no-default-features --features
//! host-test,gpu-powervr,precompiled-shaders,no-shader-table` (or
//! `gpu-vivante`), with YAKOGL_PRECOMPILED_TABLE naming the gl_test_es100
//! table of that GPU.

use super::consts::*;
use super::program::{glAttachShader, glCreateProgram, glGetProgramiv, glLinkProgram, glUseProgram};
use super::shader::{glCompileShader, glCreateShader, glGetShaderInfoLog, glGetShaderiv, glShaderSource};
use super::types::*;

/// What a GL client sees of a refusal: COMPILE_STATUS false with the line
/// in the info log, a program of it that does not link, and
/// GL_INVALID_OPERATION when it is used.
///
/// The build this describes is one whose only shader back end is the
/// precompiled table, so `not(mesa_reference)` is part of this module's cfg
/// (src/gl/mod.rs): a host-test build compiles the Mesa reference table in
/// as well (`mesa_reference`), `g_shaderc` starts there (`shaderc/mod.rs`),
/// and the refused text is answered from Mesa's row instead. The gate's arm
/// for the build this test is about is
/// `host-test,gpu-<name>,precompiled-shaders,no-shader-table`, which is
/// what turns `mesa_reference` off.
#[test]
fn a_gl_client_sees_the_refusal() {
    let gl = crate::testutil::TestGl::new(8, 8);
    let text =
        std::ffi::CString::new("precision mediump float; void main(){ gl_FragColor = vec4(0.5); } // gl\n").unwrap();
    let vtext = std::ffi::CString::new(include_str!("../../tools/shaders/gl_test_es100/passthrough.vert")).unwrap();
    // SAFETY: plain GL calls on the test's context; every pointer is valid for the call.
    unsafe {
        let compile = |kind: GLenum, t: &std::ffi::CString| {
            let s = glCreateShader(kind);
            let p = [t.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        };
        let fs = compile(GL_FRAGMENT_SHADER, &text);
        let mut ok: GLint = -1;
        glGetShaderiv(fs, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, GL_FALSE as GLint, "a refused shader does not compile");
        let mut buf = [0u8; 512];
        let mut len: GLsizei = 0;
        glGetShaderInfoLog(fs, buf.len() as GLsizei, &mut len, buf.as_mut_ptr() as *mut GLchar);
        let log = core::str::from_utf8(&buf[..len as usize]).unwrap();
        assert!(
            log.starts_with("precompiled shaders: fragment shader sha256=")
                && log.ends_with(
                    "the image has no shader compiler; add it to tools/shaders/precompiled.list and rebuild"
                ),
            "{log}"
        );
        let vs = compile(GL_VERTEX_SHADER, &vtext);
        glGetShaderiv(vs, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, GL_TRUE as GLint, "the listed vertex shader compiles");
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glLinkProgram(p);
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, GL_FALSE as GLint, "a program of a refused shader does not link");
        glUseProgram(p);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

/// A program of the table answers glGetFragDataLocation from its row's
/// reflection (ES 3.0 3.9.2), with no compiler in the image: es300/mrt2's
/// two outputs at their declared locations, -1 for a name that is no
/// output (issue #29148).
///
/// Revert check: print `ShcBlocks` without its outputs in
/// tools/precompile/src/table.rs (the rows then carry none) and the
/// locations are -1.
#[cfg(not(feature = "report-es2"))] // GLSL ES 3.00, which a report-es2 table does not hold
#[test]
fn a_table_program_names_its_fragment_outputs() {
    let gl = crate::testutil::TestGl::new(8, 8);
    let vs = std::ffi::CString::new(include_str!("../../tools/shaders/es300/mrt2.vert")).unwrap();
    let fs = std::ffi::CString::new(include_str!("../../tools/shaders/es300/mrt2.frag")).unwrap();
    // SAFETY: plain GL calls on the test's context; every pointer is valid for the call.
    unsafe {
        let compile = |kind: GLenum, t: &std::ffi::CString| {
            let s = glCreateShader(kind);
            let p = [t.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        };
        let p = glCreateProgram();
        glAttachShader(p, compile(GL_VERTEX_SHADER, &vs));
        glAttachShader(p, compile(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(p);
        let mut ok: GLint = -1;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, GL_TRUE as GLint, "the listed pair links");
        let at = |name: &core::ffi::CStr| super::es3::glGetFragDataLocation(p, name.as_ptr());
        assert_eq!((at(c"o_first"), at(c"o_second"), at(c"o_none")), (0, 1, -1));
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}
