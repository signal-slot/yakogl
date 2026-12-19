// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGetUniform.

use super::*;

#[test]
fn get_uniformfv_reads_back_what_was_set() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut out = [-1.0f32; 6];
    // SAFETY: out is larger than the vec4 read.
    unsafe {
        glUniform4f(loc(p, "v4"), 0.25, 0.5, 0.75, 1.0);
        glUseProgram(0); /* the query names its program */
        glGetUniformfv(p, loc(p, "v4"), out.as_mut_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(out, [0.25, 0.5, 0.75, 1.0, -1.0, -1.0]);
}

#[test]
fn get_uniformfv_reads_an_fs_only_uniform_and_a_matrix() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
    let mut one = [-1.0f32; 2];
    let mut mat = [-1.0f32; 17];
    // SAFETY: the outputs are larger than the values read.
    unsafe {
        glUniform1f(loc(p, "fonly"), 42.0);
        glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, m.as_ptr());
        glGetUniformfv(p, loc(p, "fonly"), one.as_mut_ptr());
        glGetUniformfv(p, loc(p, "m4"), mat.as_mut_ptr());
    }
    assert_eq!(one, [42.0, -1.0]);
    assert_eq!(&mat[..16], &m[..]);
    assert_eq!(mat[16], -1.0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_uniformiv_reads_ints_and_sampler_units() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut iv = [-99 as GLint; 5];
    let mut unit = [-99 as GLint; 2];
    // SAFETY: the outputs are larger than the values read.
    unsafe {
        glUniform4i(loc(p, "i4"), -1, 2, -3, 4);
        glUniform1i(loc(p, "tex7"), 6);
        glGetUniformiv(p, loc(p, "i4"), iv.as_mut_ptr());
        glGetUniformiv(p, loc(p, "tex7"), unit.as_mut_ptr());
    }
    assert_eq!(iv, [-1, 2, -3, 4, -99]);
    assert_eq!(unit, [6, -99]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_uniform_errors() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut out = [-1.0f32; 4];
    // SAFETY: nothing is written on error; a null output is tolerated.
    unsafe {
        glGetUniformfv(p, get_iv(p, GL_ACTIVE_UNIFORMS), out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "location beyond the table");
        let unlinked = glCreateProgram();
        glGetUniformfv(unlinked, 0, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "not linked");
        glGetUniformiv(60, 0, out.as_mut_ptr() as *mut GLint);
        assert_ne!(gl.error(), GL_NO_ERROR, "no such program");
        glGetUniformfv(p, loc(p, "v4"), core::ptr::null_mut());
        glGetUniformiv(p, loc(p, "tex"), core::ptr::null_mut());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(out, [-1.0; 4]);
}

#[test]
fn get_uniformfv_on_an_array_returns_one_element() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let v: Vec<f32> = (1..=56).map(|i| i as f32).collect();
    let mut out = [-1.0f32; 64];
    // SAFETY: out is large enough even for the whole array.
    unsafe {
        glUseProgram(p);
        glUniform4fv(loc(p, "frag"), 14, v.as_ptr());
        glGetUniformfv(p, loc(p, "frag"), out.as_mut_ptr());
    }
    assert_eq!(&out[..4], &[1.0, 2.0, 3.0, 4.0]);
    assert!(out[4..].iter().all(|f| *f == -1.0), "nothing behind the first vec4 is written");
}

#[test]
fn get_uniformfv_on_a_mat3_returns_nine_floats() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    let mut out = [-1.0f32; 12];
    // SAFETY: out is large enough even for the strided copy.
    unsafe {
        glUniformMatrix3fv(loc(p, "m3"), 1, GL_FALSE_B, m.as_ptr());
        glGetUniformfv(p, loc(p, "m3"), out.as_mut_ptr());
    }
    assert_eq!(&out[..9], &m[..]);
    assert_eq!(&out[9..], &[-1.0; 3]);
}

#[test]
fn get_uniform_converts_between_float_and_int() {
    let gl = fresh();
    let p = setter_program(&gl);
    let mut i: GLint = 0;
    let mut f: GLfloat = 0.0;
    // SAFETY: one value each.
    unsafe {
        glUniform1f(loc(p, "f1"), 3.0);
        glUniform1i(loc(p, "i1"), 5);
        glGetUniformiv(p, loc(p, "f1"), &mut i);
        glGetUniformfv(p, loc(p, "i1"), &mut f);
    }
    assert_eq!((i, f), (3, 5.0));
}
