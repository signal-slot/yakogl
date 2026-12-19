// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGetActiveUniform / glGetActiveAttrib.

use super::*;

#[test]
fn get_active_uniform_reports_name_type_and_array_size() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let mut name = [0x55u8; 32];
    let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0);
    // SAFETY: name holds the announced 32 bytes.
    unsafe {
        glGetActiveUniform(p, 0, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!((&name[..9], len, size, type_), (&b"viewSize\0"[..], 8, 1, GL_FLOAT_VEC2));
        /* `frag` is declared vec4[14], and GL reports an ARRAY by the name
         * of its element zero. This used to answer "frag", which dEQP
         * fails on an exact string compare against the `name + "[0]"` it
         * builds (es2fUniformApiTests.cpp, "invalid non-built-in uniform
         * name reported") -- and every array uniform was reported that
         * way, not only the struct-array ones task #46 is about. */
        glGetActiveUniform(p, 1, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!((len, size, type_), (7, 14, GL_FLOAT_VEC4));
        assert_eq!(&name[..8], b"frag[0]\0");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_active_uniform_reports_samplers() {
    let gl = fresh();
    let p = gl.program("uv.vert", "texture.frag");
    let mut name = [0x55u8; 32];
    let (mut size, mut type_): (GLint, GLenum) = (-1, 0);
    // SAFETY: name holds the announced 32 bytes; a null length is allowed.
    unsafe {
        glGetActiveUniform(p, 0, 32, core::ptr::null_mut(), &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar)
    };
    assert_eq!((&name[..6], size, type_), (&b"u_tex\0"[..], 1, GL_SAMPLER_2D));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_active_uniform_truncates_the_name() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let mut name = [0x55u8; 8];
    let mut len: GLsizei = -1;
    // SAFETY: only the announced bytes may be written; null size/type are allowed.
    unsafe {
        glGetActiveUniform(
            p,
            0,
            5,
            &mut len,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            name.as_mut_ptr() as *mut GLchar,
        );
        assert_eq!((len, &name[..6]), (4, &b"view\0\x55"[..]));
        let mut name = [0x55u8; 8];
        glGetActiveUniform(
            p,
            0,
            0,
            &mut len,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            name.as_mut_ptr() as *mut GLchar,
        );
        assert_eq!((len, name), (0, [0x55; 8]));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn get_active_uniform_errors() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let mut name = [0x55u8; 8];
    let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0x55);
    // SAFETY: nothing is written on error.
    unsafe {
        glGetActiveUniform(p, 2, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "index == ACTIVE_UNIFORMS");
        glGetActiveUniform(p, 0, -1, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "negative bufSize");
        glGetActiveUniform(p + 1, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_ne!(gl.error(), GL_NO_ERROR, "no such program");
        let unlinked = glCreateProgram();
        glGetActiveUniform(unlinked, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "an unlinked program has no active uniforms");
    }
    assert_eq!((len, size, type_, name), (-1, -1, 0x55, [0x55; 8]));
}

#[test]
fn get_active_attrib_reports_name_type_and_size_one() {
    let gl = fresh();
    let p = gl.program("uv.vert", "texture.frag");
    let mut name = [0x55u8; 32];
    let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0);
    // SAFETY: name holds the announced bytes.
    unsafe {
        glGetActiveAttrib(p, 0, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!((&name[..6], len, size, type_), (&b"a_pos\0"[..], 5, 1, GL_FLOAT_VEC4));
        glGetActiveAttrib(p, 1, 32, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!((&name[..5], len, size, type_), (&b"a_uv\0"[..], 4, 1, GL_FLOAT_VEC2));
        /* truncation */
        let mut name = [0x55u8; 8];
        glGetActiveAttrib(
            p,
            0,
            3,
            &mut len,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            name.as_mut_ptr() as *mut GLchar,
        );
        assert_eq!((len, &name[..4]), (2, &b"a_\0\x55"[..]));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_active_attrib_errors() {
    let gl = fresh();
    let p = gl.program("uv.vert", "texture.frag");
    let mut name = [0x55u8; 8];
    let (mut len, mut size, mut type_): (GLsizei, GLint, GLenum) = (-1, -1, 0x55);
    // SAFETY: nothing is written on error.
    unsafe {
        glGetActiveAttrib(p, 2, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetActiveAttrib(p, 0, -1, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetActiveAttrib(p + 1, 0, 8, &mut len, &mut size, &mut type_, name.as_mut_ptr() as *mut GLchar);
        assert_ne!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!((len, size, type_, name), (-1, -1, 0x55, [0x55; 8]));
}
