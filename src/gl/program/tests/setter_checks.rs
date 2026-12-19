// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! setter checks.

use super::*;

#[test]
fn a_sampler_takes_glUniform1i_only() {
    let gl = fresh();
    let p = setter_program(&gl);
    let one: [GLuint; 1] = [1];
    // SAFETY: the array holds the value announced.
    unsafe {
        glUniform1ui(loc(p, "tex"), 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "ES 3.0: samplers are set with the signed setter");
        glUniform1uiv(loc(p, "tex"), 1, one.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1fv(loc(p, "tex"), 1, [1.0f32].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1i(loc(p, "tex"), 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], 1);
}

#[test]
fn a_sampler_unit_out_of_range_changes_nothing() {
    let gl = fresh();
    let p = setter_program(&gl);
    let units: [GLint; 2] = [1, CAP_COMBINED_TEXTURE_UNITS as GLint];
    // SAFETY: the array holds the two values announced.
    unsafe {
        glUniform1i(loc(p, "tex"), 2);
        glUniform1iv(loc(p, "tex"), 1, units.as_ptr().add(1));
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], 2, "a failing command has no effect");
}

#[test]
fn count_zero_after_a_failed_check_still_reports_the_error() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v = [1.0f32; 4];
    // SAFETY: v holds the values announced.
    unsafe {
        glUniform1fv(loc(p, "i1"), 0, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the type is wrong whatever the count");
        glUniform4fv(loc(p, "v4"), -3, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "a negative count is checked first");
    }
}

#[test]
fn array_setters_take_a_count_beyond_the_array_but_not_a_non_array() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v: Vec<f32> = (1..=16).map(|i| i as f32).collect();
    // SAFETY: v holds the values announced.
    unsafe {
        glUniform1fv(loc(p, "fa"), 6, v.as_ptr()); /* 4 elements: the rest is ignored */
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(3.0), Some(4.0), None]));
        glUniform1fv(loc(p, "fa[2]"), 6, v.as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(vs_bits(&gl, p, 12, 5), bits(&[Some(1.0), Some(2.0), Some(1.0), Some(2.0), None]));
        glUniform1fv(loc(p, "f1"), 2, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "f1 is not an array");
    }
}

#[test]
fn plain_array_elements_have_their_own_locations() {
    let gl = fresh();
    let p = setter_program(&gl);
    let l = loc(p, "v3a[2]");
    assert_eq!(l, loc(p, "v3a") | (2 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "v3a[3]"), -1, "past the array");
    assert_eq!(loc(p, "v2a[1]"), loc(p, "v2a") | (1 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "m3a[1]"), loc(p, "m3a") | (1 << LOC_ELEM_SHIFT));
    // SAFETY: plain GL calls.
    unsafe {
        glUniform3f(l, 7.0, 8.0, 9.0);
        /* v3a: 3 vec3 at dword 24, vec4-strided */
        assert_eq!(vs_bits(&gl, p, 32, 4), bits(&[Some(7.0), Some(8.0), Some(9.0), None]));
        glUniformMatrix3fv(loc(p, "m3a[1]"), 1, GL_FALSE_B, [1.0f32; 9].as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 88, 3), fbits(&[1.0, 1.0, 1.0]), "m3a element 1 is 12 dwords in");
    assert_eq!(vs_bits(&gl, p, 76, 1), [SENTINEL], "element 0 untouched");
}
