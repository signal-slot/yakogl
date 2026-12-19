// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! one name space for shader and program objects (GL ES 2.0 2.10), as dEQP's negative_api.shader.* and negative_api.state.* ask for it..

use super::*;

/// A name nothing created is GL_INVALID_VALUE; a name of the other kind is
/// GL_INVALID_OPERATION. Both errors have to exist, so the two kinds
/// cannot be numbered from 1 each.
#[test]
fn a_shader_name_and_a_program_name_are_never_the_same_number() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    let (sh, pr) = unsafe { (glCreateShader(GL_VERTEX_SHADER), glCreateProgram()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_ne!(sh, pr);
    assert!(sh > 1 && pr > 1, "0 and 1 are never handed out: {sh}, {pr}");
    let c = gl.ctx();
    assert!(c.shader_ref(sh).is_some() && c.program_ref(sh).is_none());
    assert!(c.program_ref(pr).is_some() && c.shader_ref(pr).is_none());
}

/// The program entry points: a shader name is GL_INVALID_OPERATION, a name
/// nothing created GL_INVALID_VALUE.
#[test]
fn the_program_entry_points_tell_a_shader_name_from_an_unknown_one() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    let sh = unsafe { glCreateShader(GL_VERTEX_SHADER) };
    let unknown = obj_name(MAX_PROGRAMS - 1, OBJ_PROGRAM); /* in range, never created */
    let calls: [(&str, &dyn Fn(GLuint)); 7] = [
        ("glLinkProgram", &|n| unsafe { glLinkProgram(n) }),
        ("glUseProgram", &|n| unsafe { glUseProgram(n) }),
        ("glValidateProgram", &|n| unsafe { glValidateProgram(n) }),
        ("glGetProgramiv", &|n| unsafe {
            let mut iv: GLint = 0;
            glGetProgramiv(n, GL_LINK_STATUS, &mut iv)
        }),
        ("glGetProgramInfoLog", &|n| unsafe {
            let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
            glGetProgramInfoLog(n, 32, &mut len, buf.as_mut_ptr())
        }),
        ("glAttachShader", &|n| unsafe { glAttachShader(n, sh) }),
        ("glBindAttribLocation", &|n| unsafe { glBindAttribLocation(n, 0, c"a".as_ptr()) }),
    ];
    for (name, call) in calls {
        call(sh);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name} of a shader name");
        call(unknown);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "{name} of a name nothing created");
    }
}

/// The mirror: the shader entry points on a program name.
#[test]
fn the_shader_entry_points_tell_a_program_name_from_an_unknown_one() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    let pr = unsafe { glCreateProgram() };
    let unknown = obj_name(crate::gl::context::MAX_SHADERS - 1, crate::gl::context::OBJ_SHADER);
    let src = c"void main(){}".as_ptr();
    let calls: [(&str, &dyn Fn(GLuint)); 5] = [
        ("glShaderSource", &|n| unsafe { shader::glShaderSource(n, 1, &src, core::ptr::null()) }),
        ("glCompileShader", &|n| unsafe { shader::glCompileShader(n) }),
        ("glGetShaderiv", &|n| unsafe {
            let mut iv: GLint = 0;
            shader::glGetShaderiv(n, GL_COMPILE_STATUS, &mut iv)
        }),
        ("glGetShaderInfoLog", &|n| unsafe {
            let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
            shader::glGetShaderInfoLog(n, 32, &mut len, buf.as_mut_ptr())
        }),
        ("glGetShaderSource", &|n| unsafe {
            let (mut len, mut buf) = (0 as GLsizei, [0 as GLchar; 32]);
            shader::glGetShaderSource(n, 32, &mut len, buf.as_mut_ptr())
        }),
    ];
    for (name, call) in calls {
        call(pr);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name} of a program name");
        call(unknown);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "{name} of a name nothing created");
    }
}

/// `uniform_matrixfv_invalid_transpose`: ES 2.0 has no transposing upload
/// at all, and the argument error comes before the program and location
/// rules. ES 3.0 added it, so this is what the build reports.
#[test]
fn the_matrix_setters_take_transpose_only_where_the_version_has_it() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m = [1.0f32; 16];
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_TRUE_B, m.as_ptr()) };
    let want = if crate::REPORT_ES2 { GL_INVALID_VALUE } else { GL_NO_ERROR };
    assert_eq!(gl.error(), want);

    /* and it outranks the program: with none current, ES 2.0 still says
     * GL_INVALID_VALUE for the flag it cannot take */
    // SAFETY: plain GL calls; m holds one matrix.
    unsafe {
        glUseProgram(0);
        glUniformMatrix4fv(0, 1, GL_TRUE_B, m.as_ptr());
    }
    let want = if crate::REPORT_ES2 { GL_INVALID_VALUE } else { GL_INVALID_OPERATION };
    assert_eq!(gl.error(), want);
}
