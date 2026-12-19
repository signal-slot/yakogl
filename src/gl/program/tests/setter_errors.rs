// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! setter errors.

use super::*;

#[test]
fn float_setter_on_int_and_int_setter_on_float_are_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let fv = [1.0f32; 4];
    let iv = [1 as GLint; 4];
    // SAFETY: the arrays hold the values announced.
    unsafe {
        glUniform1f(loc(p, "i1"), 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform4fv(loc(p, "i4"), 1, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1i(loc(p, "f1"), 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform4iv(loc(p, "v4"), 1, iv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1ui(loc(p, "f1"), 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1f(loc(p, "tex"), 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "samplers are set with glUniform1i only");
    }
    assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL), "nothing was stored");
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit, [0; CAP_SAMPLERS]);
}

#[test]
fn location_minus_one_is_silently_ignored_by_every_setter() {
    let gl = fresh();
    let p = setter_program(&gl);
    let fv = [1.0f32; 16];
    let iv = [1 as GLint; 4];
    // SAFETY: the arrays hold the values announced.
    unsafe {
        glUniform1f(-1, 1.0);
        glUniform2f(-1, 1.0, 1.0);
        glUniform3f(-1, 1.0, 1.0, 1.0);
        glUniform4f(-1, 1.0, 1.0, 1.0, 1.0);
        glUniform1fv(-1, 1, fv.as_ptr());
        glUniform3fv(-1, 2, fv.as_ptr());
        glUniform1i(-1, 1);
        glUniform4i(-1, 1, 1, 1, 1);
        glUniform4iv(-1, 1, iv.as_ptr());
        glUniform1ui(-1, 1);
        glUniformMatrix4fv(-1, 1, GL_FALSE_B, fv.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL));

    /* Without a current program the call is GL_INVALID_OPERATION, and
     * that outranks location -1: -1 is ignored only while a linked
     * program is in use (dEQP negative_api.shader.uniformf_invalid_program). */
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(0);
        glUniform1f(-1, 1.0);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

/// The same, entry point by entry point: dEQP asks it of the four scalar
/// setters, the four vector ones and glUniformMatrix*fv.
#[test]
fn a_uniform_setter_with_no_current_program_is_invalid_operation() {
    let gl = fresh();
    setter_program(&gl);
    let fv = [1.0f32; 16];
    let iv = [1 as GLint; 4];
    // SAFETY: the arrays hold the values announced.
    unsafe { glUseProgram(0) };
    let calls: [(&str, &dyn Fn()); 10] = [
        ("glUniform1f", &|| unsafe { glUniform1f(-1, 0.0) }),
        ("glUniform2f", &|| unsafe { glUniform2f(-1, 0.0, 0.0) }),
        ("glUniform3f", &|| unsafe { glUniform3f(-1, 0.0, 0.0, 0.0) }),
        ("glUniform4f", &|| unsafe { glUniform4f(-1, 0.0, 0.0, 0.0, 0.0) }),
        ("glUniform1fv", &|| unsafe { glUniform1fv(-1, 1, fv.as_ptr()) }),
        ("glUniform4fv", &|| unsafe { glUniform4fv(-1, 1, fv.as_ptr()) }),
        ("glUniform1i", &|| unsafe { glUniform1i(-1, 0) }),
        ("glUniform4i", &|| unsafe { glUniform4i(-1, 0, 0, 0, 0) }),
        ("glUniform1iv", &|| unsafe { glUniform1iv(-1, 1, iv.as_ptr()) }),
        ("glUniformMatrix4fv", &|| unsafe { glUniformMatrix4fv(-1, 1, GL_FALSE_B, fv.as_ptr()) }),
    ];
    for (name, call) in calls {
        call();
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "{name}");
    }
}

#[test]
fn invalid_location_is_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let count = get_iv(p, GL_ACTIVE_UNIFORMS);
    let fv = [1.0f32; 16];
    // SAFETY: fv holds the values announced.
    unsafe {
        glUniform1f(count, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1i(200, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform3fv(count, 2, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix4fv(count, 1, TRANSPOSE_B, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1f(-2, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "only -1 is exempt");
    }
}

#[test]
fn setters_without_a_current_program_are_invalid_operation() {
    let gl = fresh();
    let fv = [1.0f32; 16];
    // SAFETY: fv holds the values announced.
    unsafe {
        glUniform1f(0, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1i(0, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform3fv(0, 2, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix4fv(0, 1, TRANSPOSE_B, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn setter_size_mismatch_is_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let fv = [1.0f32; 16];
    // SAFETY: fv holds the values announced.
    unsafe {
        glUniform1f(loc(p, "v4"), 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform4f(loc(p, "f1"), 1.0, 1.0, 1.0, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix2fv(loc(p, "v4"), 1, GL_FALSE_B, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform2f(loc(p, "m4"), 1.0, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform2i(loc(p, "i4"), 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform2i(loc(p, "tex"), 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert!(vs_bits(&gl, p, 0, 160).iter().all(|b| *b == SENTINEL), "nothing was stored");
}

#[test]
fn count_above_one_on_a_non_array_is_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let fv = [1.0f32; 32];
    // SAFETY: fv holds the values announced.
    unsafe {
        glUniform4fv(loc(p, "v4"), 2, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix4fv(loc(p, "m4"), 2, GL_FALSE_B, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn uniform_3fv_array_path_checks_the_type() {
    let gl = fresh();
    let p = setter_program(&gl);
    let fv = [1.0f32; 6];
    // SAFETY: fv holds the two vec3 announced.
    unsafe {
        glUniform3fv(loc(p, "i4a"), 2, fv.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert_eq!(vs_bits(&gl, p, 148, 8), [SENTINEL; 8]);
}
