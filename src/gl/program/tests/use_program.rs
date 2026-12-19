// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glUseProgram.

use super::*;

#[test]
fn use_program_selects_the_target_of_the_uniform_setters() {
    let gl = fresh();
    let a = gl.program("passthrough.vert", "uniform_color.frag");
    let b = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(a);
        assert_eq!(gl.ctx().cur_program, a);
        glUniform4f(0, 1.0, 2.0, 3.0, 4.0);
        glUseProgram(b);
        glUniform4f(0, 5.0, 6.0, 7.0, 8.0);
        glUseProgram(0);
        assert_eq!(gl.ctx().cur_program, 0);
    }
    assert_eq!(fs_bits(&gl, a, 0, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
    assert_eq!(fs_bits(&gl, b, 0, 4), fbits(&[5.0, 6.0, 7.0, 8.0]));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn use_program_of_an_unknown_name_is_an_error_and_keeps_the_binding() {
    let gl = fresh();
    let a = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(a);
        glUseProgram(a + 1);
        assert_ne!(gl.error(), GL_NO_ERROR);
        glUseProgram(GLuint::MAX);
        assert_ne!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(gl.ctx().cur_program, a);
}

#[test]
fn use_program_rejects_an_unlinked_program() {
    let gl = fresh();
    let a = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(a);
        let unlinked = glCreateProgram();
        glUseProgram(unlinked);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert_eq!(gl.ctx().cur_program, a);
}

#[test]
fn uniform_setter_on_an_unlinked_current_program_is_invalid_operation() {
    /* whether or not glUseProgram accepts it, nothing can be set on a program without an executable */
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let unlinked = glCreateProgram();
        glUseProgram(unlinked);
        let _ = gl.error();
        glUniform1f(0, 1.0);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn program_entry_points_raise_invalid_value_for_unknown_names() {
    let gl = fresh();
    let mut iv: GLint = 0;
    let mut buf = [0u8; 8];
    // SAFETY: plain GL calls; nothing is written for an unknown program.
    unsafe {
        let s = glCreateShader(GL_VERTEX_SHADER);
        glUseProgram(9);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glLinkProgram(9);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glAttachShader(9, s);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetProgramiv(9, GL_LINK_STATUS, &mut iv);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetProgramInfoLog(9, 8, core::ptr::null_mut(), buf.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetUniformLocation(9, c"x".as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetAttribLocation(9, c"x".as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glBindAttribLocation(9, 0, c"x".as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}
