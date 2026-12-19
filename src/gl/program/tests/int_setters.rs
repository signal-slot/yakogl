// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! int / uint setters.

use super::*;

#[test]
fn uniform_1i_to_4i_store_raw_bit_patterns() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1i(loc(p, "i1"), -1);
        glUniform2i(loc(p, "i2"), 1, GLint::MIN);
        glUniform3i(loc(p, "i3"), 2, 3, GLint::MAX);
        glUniform4i(loc(p, "i4"), 4, 5, 6, -7);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(
        vs_bits(&gl, p, 132, 12),
        [0xffff_ffff, SENTINEL, 1, 0x8000_0000, 2, 3, 0x7fff_ffff, SENTINEL, 4, 5, 6, 0xffff_fff9]
    );
}

#[test]
fn uniform_iv_forms_store_arrays_and_clamp_the_count() {
    let gl = fresh();
    let p = setter_program(&gl);
    let v: [GLint; 12] = [10, -11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21];
    // SAFETY: v holds the ints announced.
    unsafe {
        glUniform1iv(loc(p, "ia"), 5, v.as_ptr());
        glUniform4iv(loc(p, "i4a"), 3, v.as_ptr());
        glUniform2iv(loc(p, "i2"), 1, v.as_ptr());
        glUniform3iv(loc(p, "i3"), 1, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 144, 4), [10, (-11i32) as u32, 12, SENTINEL]);
    assert_eq!(vs_bits(&gl, p, 148, 9), [10, (-11i32) as u32, 12, 13, 14, 15, 16, 17, SENTINEL]);
    assert_eq!(vs_bits(&gl, p, 134, 2), [10, (-11i32) as u32]);
    assert_eq!(vs_bits(&gl, p, 136, 4), [10, (-11i32) as u32, 12, SENTINEL]);
}

#[test]
fn unsigned_setters_store_the_same_bits_through_the_int_path() {
    /* Known, commented deviation: the ES 3.0 unsigned setters are accepted on int uniforms (Qt's RHI picks
     * them from the SPIR-V type); the bit patterns are identical. */
    let gl = fresh();
    let p = setter_program(&gl);
    let v: [GLuint; 8] = [0xffff_ffff, 0x8000_0000, 3, 4, 5, 6, 7, 8];
    // SAFETY: v holds the values announced.
    unsafe {
        glUniform1ui(loc(p, "i1"), 0xdead_beef);
        glUniform2ui(loc(p, "i2"), 0xffff_fffe, 2);
        glUniform3ui(loc(p, "i3"), 1, 0x8000_0001, 3);
        glUniform4ui(loc(p, "i4"), 1, 2, 3, 0xf000_0000);
        assert_eq!(
            vs_bits(&gl, p, 132, 12),
            [0xdead_beef, SENTINEL, 0xffff_fffe, 2, 1, 0x8000_0001, 3, SENTINEL, 1, 2, 3, 0xf000_0000]
        );
        glUniform1uiv(loc(p, "ia"), 3, v.as_ptr());
        glUniform4uiv(loc(p, "i4a"), 2, v.as_ptr());
        glUniform2uiv(loc(p, "i2"), 1, v.as_ptr());
        glUniform3uiv(loc(p, "i3"), 1, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 144, 3), [0xffff_ffff, 0x8000_0000, 3]);
    assert_eq!(vs_bits(&gl, p, 148, 8), v);
    assert_eq!(vs_bits(&gl, p, 134, 2), [0xffff_ffff, 0x8000_0000]);
    assert_eq!(vs_bits(&gl, p, 136, 3), [0xffff_ffff, 0x8000_0000, 3]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn real_int_uniform_in_both_stages() {
    let gl = fresh();
    let p = gl.program("sharedint.vert", "sharedint.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform1i(loc(p, "u_p.mode"), -3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* blobs.rs: u_p.mode int @37 in both stages */
    assert_eq!(vs_bits(&gl, p, 36, 2), [0, (-3i32) as u32]);
    assert_eq!(fs_bits(&gl, p, 36, 2), [0, (-3i32) as u32]);
}

#[test]
fn bool_uniform_takes_the_int_setter() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL call.
    unsafe { glUniform1i(loc(p, "b1"), 1) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 156, 1), [UNIFORM_TRUE]);
}

#[test]
fn bool_uniform_takes_the_float_setter() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL call.
    unsafe { glUniform1f(loc(p, "b1"), 2.0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 156, 1), [UNIFORM_TRUE], "any non-zero float is the GPU's true word");
}
