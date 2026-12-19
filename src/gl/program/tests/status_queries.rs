// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 state_query.shader.*: the object status queries.

use super::*;

/// `delete_status`: glDeleteShader / glDeleteProgram of an object that is
/// still in use only FLAGS it (ES 3.0 2.12.1, 2.12.3). The object stays
/// queryable, and GL_DELETE_STATUS reads GL_TRUE.
#[test]
fn a_deleted_but_still_used_object_stays_queryable_and_says_so() {
    let gl = fresh();
    let vs = gl.shader(GL_VERTEX_SHADER, "passthrough.vert");
    let fs = gl.shader(GL_FRAGMENT_SHADER, "uniform_color.frag");
    // SAFETY: plain GL calls on live handles.
    let prog = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glLinkProgram(p);
        p
    };
    assert_eq!(get_iv(prog, GL_LINK_STATUS), GL_TRUE as GLint);
    assert_eq!(shader_iv(vs, GL_DELETE_STATUS), GL_FALSE as GLint);
    assert_eq!(shader_iv(fs, GL_DELETE_STATUS), GL_FALSE as GLint);
    assert_eq!(get_iv(prog, GL_DELETE_STATUS), GL_FALSE as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);

    // SAFETY: plain GL calls on live handles.
    unsafe {
        glUseProgram(prog);
        shader::glDeleteShader(vs);
        shader::glDeleteShader(fs);
        glDeleteProgram(prog);
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "deleting an object in use is not an error");
    assert_eq!(shader_iv(vs, GL_DELETE_STATUS), GL_TRUE as GLint, "the vertex shader is still attached");
    assert_eq!(shader_iv(fs, GL_DELETE_STATUS), GL_TRUE as GLint, "the fragment shader is still attached");
    assert_eq!(get_iv(prog, GL_DELETE_STATUS), GL_TRUE as GLint, "the program is still current");
    assert_eq!(gl.error(), GL_NO_ERROR, "all three are still queryable");
}

/// `program_validate_status`: GL_VALIDATE_STATUS is what the LAST
/// glValidateProgram decided, and GL_FALSE until one is called at all
/// (ES 2.0 2.10 / table 6.20). It is not the link status.
#[test]
fn validate_status_is_what_gl_validate_program_decided() {
    let gl = fresh();
    let prog = gl.program("passthrough.vert", "uniform_color.frag");
    assert_eq!(get_iv(prog, GL_LINK_STATUS), GL_TRUE as GLint);
    assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_FALSE as GLint, "nothing has validated it yet");

    // SAFETY: plain GL call on a live program.
    unsafe { glValidateProgram(prog) };
    assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_TRUE as GLint, "a linked program validates");
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* a program that never linked cannot validate */
    // SAFETY: plain GL calls.
    let empty = unsafe {
        let p = glCreateProgram();
        glValidateProgram(p);
        p
    };
    assert_eq!(get_iv(empty, GL_VALIDATE_STATUS), GL_FALSE as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* relinking clears it again: the new program was never validated */
    // SAFETY: plain GL call on a live program.
    unsafe { glLinkProgram(prog) };
    assert_eq!(get_iv(prog, GL_VALIDATE_STATUS), GL_FALSE as GLint, "a relink undoes the validation");
}

/// `active_attributes` / the uniform half of the same group:
/// GL_ACTIVE_ATTRIBUTE_MAX_LENGTH and GL_ACTIVE_UNIFORM_MAX_LENGTH are the
/// length of the longest name the program actually has, INCLUDING the NUL
/// -- not the size of the buffer this implementation keeps names in. dEQP
/// compares them against the names it declared, exactly.
#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own shaders */
fn the_max_name_lengths_are_the_longest_name_not_the_buffer() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let mut buf = [0 as GLchar; 128];
    let (mut len, mut size, mut ty) = (0 as GLsizei, 0 as GLint, 0 as GLenum);

    let n_attr = get_iv(p, GL_ACTIVE_ATTRIBUTES);
    let n_unif = get_iv(p, GL_ACTIVE_UNIFORMS);
    assert!(n_attr > 0 && n_unif > 0, "the fixture program has both");

    let mut longest_attr = 0usize;
    for i in 0..n_attr as GLuint {
        // SAFETY: buf holds 128 chars; the out pointers are one value each.
        unsafe { glGetActiveAttrib(p, i, 128, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        longest_attr = longest_attr.max(len as usize);
    }
    let mut longest_unif = 0usize;
    for i in 0..n_unif as GLuint {
        // SAFETY: as above.
        unsafe { glGetActiveUniform(p, i, 128, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        longest_unif = longest_unif.max(len as usize);
    }
    assert!(longest_attr > 0 && longest_unif > 0, "the names are not empty");

    assert_eq!(
        get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH),
        longest_attr as GLint + 1,
        "the longest attribute name plus its NUL"
    );
    assert_eq!(
        get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH),
        longest_unif as GLint + 1,
        "the longest uniform name plus its NUL"
    );

    /* a program that has not linked has no active anything, so both are 0 */
    // SAFETY: plain GL call.
    let empty = unsafe { glCreateProgram() };
    assert_eq!(get_iv(empty, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH), 0);
    assert_eq!(get_iv(empty, GL_ACTIVE_UNIFORM_MAX_LENGTH), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// dEQP `negative_api.shader.get_uniform_location`, the check the board
/// still fails: a program name that was never generated is
/// GL_INVALID_VALUE, not GL_INVALID_OPERATION. dEQP passes -2, which
/// arrives as 0xFFFFFFFE.
#[test]
fn a_program_name_never_generated_is_invalid_value_everywhere() {
    let gl = fresh();
    /* -2 as dEQP passes it, and -1, which is the other kind's low bit */
    for name in [0xFFFF_FFFEu32, 0xFFFF_FFFFu32, 12345, 4242] {
        // SAFETY: plain GL calls; the out pointers hold one value each.
        unsafe { glGetUniformLocation(name, c"test".as_ptr()) };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetUniformLocation({name:#x})");

        // SAFETY: as above.
        unsafe { glGetAttribLocation(name, c"test".as_ptr()) };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetAttribLocation({name:#x})");

        let mut v: GLfloat = 0.0;
        // SAFETY: `v` holds one value.
        unsafe { glGetUniformfv(name, 0, &mut v) };
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glGetUniformfv({name:#x})");
    }

    /* and the contrast: a name that IS a live object of the other kind is
     * GL_INVALID_OPERATION, which is the distinction dEQP is checking */
    // SAFETY: plain GL calls.
    let sh = unsafe { crate::gl::shader::glCreateShader(GL_VERTEX_SHADER) };
    // SAFETY: as above.
    unsafe { glGetUniformLocation(sh, c"test".as_ptr()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "a shader name is the other kind");

    /* an existing program that has not linked is GL_INVALID_OPERATION too */
    // SAFETY: plain GL calls.
    let empty = unsafe { glCreateProgram() };
    // SAFETY: as above.
    unsafe { glGetUniformLocation(empty, c"test".as_ptr()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "a program that has not linked");
}

/// The whole object-name rule, over every entry point that takes one.
///
/// GL ES 2.0 2.10 splits two errors that are easy to collapse into each
/// other: a name that was NEVER GENERATED is GL_INVALID_VALUE, while a
/// generated name of the WRONG KIND is GL_INVALID_OPERATION. dEQP checks
/// the difference on nearly every one of these, so this is the net.
#[test]
fn every_object_name_entry_point_splits_invalid_value_from_invalid_operation() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    let (sh, pr) = unsafe { (shader::glCreateShader(GL_VERTEX_SHADER), glCreateProgram()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* in range but never generated, of each kind, plus dEQP's own -2/-1 */
    let unknown_prog = obj_name(MAX_PROGRAMS - 1, OBJ_PROGRAM);
    let unknown_shad = obj_name(crate::gl::context::MAX_SHADERS - 1, crate::gl::context::OBJ_SHADER);
    let src = c"void main(){}".as_ptr();

    /* takes a PROGRAM: a shader name is the wrong kind, an ungenerated
     * name of either kind was never an object at all */
    let prog_calls: [(&str, &dyn Fn(GLuint)); 12] = [
        ("glLinkProgram", &|n| unsafe { glLinkProgram(n) }),
        ("glUseProgram", &|n| unsafe { glUseProgram(n) }),
        ("glValidateProgram", &|n| unsafe { glValidateProgram(n) }),
        ("glDeleteProgram", &|n| unsafe { glDeleteProgram(n) }),
        ("glGetProgramiv", &|n| unsafe {
            let mut v: GLint = 0;
            glGetProgramiv(n, GL_LINK_STATUS, &mut v)
        }),
        ("glGetProgramInfoLog", &|n| unsafe {
            let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
            glGetProgramInfoLog(n, 32, &mut l, b.as_mut_ptr())
        }),
        ("glBindAttribLocation", &|n| unsafe { glBindAttribLocation(n, 0, c"a".as_ptr()) }),
        ("glGetAttribLocation", &|n| unsafe {
            glGetAttribLocation(n, c"a".as_ptr());
        }),
        ("glGetUniformLocation", &|n| unsafe {
            glGetUniformLocation(n, c"u".as_ptr());
        }),
        ("glGetActiveAttrib", &|n| unsafe {
            let (mut l, mut sz, mut ty, mut b) = (0 as GLsizei, 0 as GLint, 0 as GLenum, [0 as GLchar; 32]);
            glGetActiveAttrib(n, 0, 32, &mut l, &mut sz, &mut ty, b.as_mut_ptr())
        }),
        ("glGetAttachedShaders", &|n| unsafe {
            let (mut c_, mut out) = (0 as GLsizei, [0 as GLuint; 4]);
            glGetAttachedShaders(n, 4, &mut c_, out.as_mut_ptr())
        }),
        ("glGetUniformfv", &|n| unsafe {
            let mut v: GLfloat = 0.0;
            glGetUniformfv(n, 0, &mut v)
        }),
    ];
    for (name, call) in prog_calls {
        call(sh);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}: a live shader name is the wrong kind");
        for bad in [unknown_prog, unknown_shad, 0xFFFF_FFFE, 0xFFFF_FFFF, 4242] {
            call(bad);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "{name}({bad:#x}): never generated");
        }
    }

    /* takes a SHADER: the mirror */
    let shad_calls: [(&str, &dyn Fn(GLuint)); 6] = [
        ("glShaderSource", &|n| unsafe { shader::glShaderSource(n, 1, &src, core::ptr::null()) }),
        ("glCompileShader", &|n| unsafe { shader::glCompileShader(n) }),
        ("glDeleteShader", &|n| unsafe { shader::glDeleteShader(n) }),
        ("glGetShaderiv", &|n| unsafe {
            let mut v: GLint = 0;
            shader::glGetShaderiv(n, GL_COMPILE_STATUS, &mut v)
        }),
        ("glGetShaderInfoLog", &|n| unsafe {
            let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
            shader::glGetShaderInfoLog(n, 32, &mut l, b.as_mut_ptr())
        }),
        ("glGetShaderSource", &|n| unsafe {
            let (mut l, mut b) = (0 as GLsizei, [0 as GLchar; 32]);
            shader::glGetShaderSource(n, 32, &mut l, b.as_mut_ptr())
        }),
    ];
    for (name, call) in shad_calls {
        call(pr);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}: a live program name is the wrong kind");
        for bad in [unknown_prog, unknown_shad, 0xFFFF_FFFE, 0xFFFF_FFFF, 4242] {
            call(bad);
            assert_eq!(gl.error(), GL_INVALID_VALUE, "{name}({bad:#x}): never generated");
        }
    }

    /* the two that take BOTH, one argument at a time */
    // SAFETY: plain GL calls.
    unsafe {
        glAttachShader(unknown_prog, sh);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glAttachShader: the program was never generated");
        glAttachShader(pr, unknown_shad);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glAttachShader: the shader was never generated");
        glAttachShader(sh, sh);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "glAttachShader: a shader name where a program goes");
        glDetachShader(unknown_prog, sh);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glDetachShader: the program was never generated");
        glDetachShader(pr, unknown_shad);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "glDetachShader: the shader was never generated");
    }

    /* glIs* never raise: they answer false for anything that is not one */
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsProgram(unknown_prog), GL_FALSE_B);
        assert_eq!(glIsProgram(sh), GL_FALSE_B, "a shader is not a program");
        assert_eq!(shader::glIsShader(unknown_shad), GL_FALSE_B);
        assert_eq!(shader::glIsShader(pr), GL_FALSE_B, "a program is not a shader");
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "glIs* raise nothing");
}
