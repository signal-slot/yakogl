// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGetUniform conversions and single elements.

use super::*;

#[test]
fn get_uniformfv_on_an_array_element_reads_that_element() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let v: Vec<f32> = (1..=56).map(|i| i as f32).collect();
    let mut out = [-1.0f32; 8];
    // SAFETY: out is larger than the vec4 read.
    unsafe {
        glUseProgram(p);
        glUniform4fv(loc(p, "frag"), 14, v.as_ptr());
        glGetUniformfv(p, loc(p, "frag[3]"), out.as_mut_ptr());
    }
    assert_eq!(out, [13.0, 14.0, 15.0, 16.0, -1.0, -1.0, -1.0, -1.0]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_uniform_of_bools_and_unsigned_values() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut i: GLint = -7;
    let mut f: GLfloat = -7.0;
    // SAFETY: one value each.
    unsafe {
        glUniform1f(loc(p, "b1"), -0.5); /* any non-zero float is true */
        glGetUniformiv(p, loc(p, "b1"), &mut i);
        assert_eq!(i, 1);
        glGetUniformfv(p, loc(p, "b1"), &mut f);
        assert_eq!(f, 1.0);
        glUniform1i(loc(p, "b1"), 0);
        glGetUniformiv(p, loc(p, "b1"), &mut i);
        assert_eq!((i, vs_bits(&gl, p, 156, 1)), (0, std::vec![0]), "a bool holds 0 or 1");
        glUniform1f(loc(p, "f1"), -2.5);
        glGetUniformiv(p, loc(p, "f1"), &mut i);
        assert_eq!(i, -3, "rounded to the nearest integer (ES 3.0 6.1.2)");
        glUniform1f(loc(p, "f1"), f32::NAN);
        glGetUniformiv(p, loc(p, "f1"), &mut i);
        assert_eq!(i, 0, "NaN has no integer value");
        glUniform1ui(loc(p, "i1"), 0xffff_ffff);
        glGetUniformiv(p, loc(p, "i1"), &mut i);
        assert_eq!(i, -1, "an int uniform keeps its bits");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_uniform_of_a_location_that_is_not_one_is_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut out = [-1.0f32; 4];
    // SAFETY: nothing is written on error.
    unsafe {
        glGetUniformfv(p, -1, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "-1 is not a location of the program");
        glGetUniformfv(p, -2, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert_eq!(out, [-1.0; 4]);
}
