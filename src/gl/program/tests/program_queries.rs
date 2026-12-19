// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGetProgramiv / glGetProgramInfoLog / glValidateProgram.

use super::*;

#[test]
fn get_programiv_max_lengths_cover_the_longest_names() {
    let gl = fresh();
    let p = lit_program(&gl);
    let longest_uniform = "u_suns.sun[0].dimensionsInverted".len() as GLint;
    assert!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH) > longest_uniform, "includes the NUL");
    let p = gl.program("xlink.vert", "xlink.frag");
    assert!(get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH) > "a_pos".len() as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_programiv_unknown_pname_is_invalid_enum() {
    let gl = fresh();
    // SAFETY: plain GL calls; a null params is tolerated.
    unsafe {
        let p = glCreateProgram();
        let mut v: GLint = -7;
        glGetProgramiv(p, GL_COMPILE_STATUS, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        assert_eq!(v, -7);
        glGetProgramiv(p, GL_LINK_STATUS, core::ptr::null_mut());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glGetProgramiv(p + 1, GL_LINK_STATUS, &mut v);
        assert_ne!(gl.error(), GL_NO_ERROR);
        assert_eq!(v, -7);
    }
}

#[test]
fn program_info_log_buffer_semantics() {
    let gl = fresh();
    // SAFETY: buf holds the announced sizes.
    unsafe {
        let p = glCreateProgram();
        glLinkProgram(p);
        let full = info_log(p);
        assert!(full.starts_with("link error: "), "{full}");

        let mut buf = [0x55u8; 16];
        let mut len: GLsizei = -1;
        glGetProgramInfoLog(p, 5, &mut len, buf.as_mut_ptr() as *mut GLchar);
        assert_eq!((len, &buf[..6]), (4, &b"link\0\x55"[..]));

        let mut buf = [0x55u8; 4];
        glGetProgramInfoLog(p, 0, &mut len, buf.as_mut_ptr() as *mut GLchar);
        assert_eq!((len, buf), (0, [0x55; 4]));

        glGetProgramInfoLog(p, 4, core::ptr::null_mut(), buf.as_mut_ptr() as *mut GLchar);
        assert_eq!(&buf, b"lin\0");
        assert_eq!(gl.error(), GL_NO_ERROR);

        len = -1;
        glGetProgramInfoLog(p, -1, &mut len, buf.as_mut_ptr() as *mut GLchar);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(len, -1);
    }
}

#[test]
fn successful_relink_clears_the_info_log() {
    let gl = fresh();
    let (p, _, f) = attached(&gl, "passthrough.vert", "texture.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
        glDetachShader(p, f);
        glAttachShader(p, gl.shader(GL_FRAGMENT_SHADER, "interp_color.frag"));
        glLinkProgram(p);
    }
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
    assert_eq!(info_log(p), "");
}

#[test]
fn validate_status_follows_the_link_status() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glValidateProgram(p);
        assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
        glLinkProgram(p);
        glValidateProgram(p);
        assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 1);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glValidateProgram(p + 100);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glValidateProgram(p + 1); /* a shader's name */
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}
