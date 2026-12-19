// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! matrices.

use super::*;

#[test]
fn matrix4_is_stored_column_major_as_given() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&m));
    assert_eq!(vs_bits(&gl, p, 59, 1), [SENTINEL]);
    assert_eq!(vs_bits(&gl, p, 76, 1), [SENTINEL]);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
fn matrix4_transpose_flag_swaps_rows_and_columns() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: Vec<f32> = (0..16).map(|i| i as f32).collect();
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix4fv(loc(p, "m4"), 1, GL_TRUE_B, m.as_ptr()) };
    /* row-major input: block[col * 4 + row] = m[row * 4 + col] */
    let want: Vec<f32> = (0..16).map(|i| ((i % 4) * 4 + i / 4) as f32).collect();
    assert_eq!(vs_bits(&gl, p, 60, 16), fbits(&want));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn matrix3_columns_are_vec4_strided_in_the_block() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix3fv(loc(p, "m3"), 1, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let got = vs_bits(&gl, p, 48, 12);
    for col in 0..3 {
        assert_eq!(&got[col * 4..col * 4 + 3], &fbits(&m[col * 3..col * 3 + 3])[..], "column {col}");
    }
    assert_eq!(vs_bits(&gl, p, 47, 1), [SENTINEL]);
    assert_eq!(vs_bits(&gl, p, 60, 1), [SENTINEL], "m4 behind it is untouched");
}

#[test]
#[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
fn matrix3_transposed() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix3fv(loc(p, "m3"), 1, GL_TRUE_B, m.as_ptr()) };
    let got = vs_bits(&gl, p, 48, 12);
    assert_eq!(&got[0..3], &fbits(&[1.0, 4.0, 7.0])[..]);
    assert_eq!(&got[4..7], &fbits(&[2.0, 5.0, 8.0])[..]);
    assert_eq!(&got[8..11], &fbits(&[3.0, 6.0, 9.0])[..]);
}

#[test]
fn real_normal_matrix_is_strided_in_the_vs_block() {
    let gl = fresh();
    let p = lit_program(&gl);
    let m: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    // SAFETY: m holds one matrix.
    unsafe { glUniformMatrix3fv(loc(p, "u_xf.normalMatrix"), 1, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* u_xf.normalMatrix mat3 @32, 12 dwords: a column in each of three rows */
    let got = vs_bits(&gl, p, 32, 12);
    assert_eq!(&got[0..3], &fbits(&[1.0, 2.0, 3.0])[..]);
    assert_eq!(&got[4..7], &fbits(&[4.0, 5.0, 6.0])[..]);
    assert_eq!(&got[8..11], &fbits(&[7.0, 8.0, 9.0])[..]);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
fn matrix2_plain_and_transposed() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
    // SAFETY: m holds one matrix.
    unsafe {
        glUniformMatrix2fv(loc(p, "m2"), 1, GL_FALSE_B, m.as_ptr());
        assert_eq!(vs_bits(&gl, p, 44, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
        glUniformMatrix2fv(loc(p, "m2"), 1, GL_TRUE_B, m.as_ptr());
        assert_eq!(vs_bits(&gl, p, 44, 4), fbits(&[1.0, 3.0, 2.0, 4.0]));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
#[cfg(not(feature = "report-es2"))] /* the transposing upload is ES 3.0's */
fn matrix_arrays_are_clamped_to_the_array_length() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: Vec<f32> = (0..48).map(|i| i as f32).collect();
    // SAFETY: m holds the three matrices announced.
    unsafe { glUniformMatrix4fv(loc(p, "m4a"), 3, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(vs_bits(&gl, p, 100, 32), fbits(&m[..32]));
    assert_eq!(vs_bits(&gl, p, 132, 1), [SENTINEL], "i1 behind the array is untouched");

    // SAFETY: as above.
    unsafe { glUniformMatrix4fv(loc(p, "m4a"), 3, GL_TRUE_B, m.as_ptr()) };
    let got = vs_bits(&gl, p, 100, 32);
    assert_eq!(got[1], 4.0f32.to_bits(), "matrix 0: row 1, column 0 of the row-major input");
    assert_eq!(got[16 + 1], 20.0f32.to_bits(), "matrix 1");
    assert_eq!(vs_bits(&gl, p, 132, 1), [SENTINEL]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn matrix3_array_elements_are_twelve_dwords_apart() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m: Vec<f32> = (1..=27).map(|i| i as f32).collect();
    // SAFETY: m holds the three matrices announced (one more than the array).
    unsafe { glUniformMatrix3fv(loc(p, "m3a"), 3, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let got = vs_bits(&gl, p, 76, 24);
    assert_eq!(&got[0..3], &fbits(&[1.0, 2.0, 3.0])[..]);
    assert_eq!(&got[8..11], &fbits(&[7.0, 8.0, 9.0])[..]);
    assert_eq!(&got[12..15], &fbits(&[10.0, 11.0, 12.0])[..]);
    assert_eq!(&got[20..23], &fbits(&[16.0, 17.0, 18.0])[..]);
    assert_eq!(vs_bits(&gl, p, 100, 1), [SENTINEL], "m4a behind the array is untouched");
}

#[test]
fn matrix_setter_on_an_int_uniform_is_invalid_operation() {
    let gl = fresh();
    let p = setter_program(&gl);
    let m = [1.0f32; 16];
    // SAFETY: m holds one matrix.
    unsafe {
        glUniformMatrix4fv(loc(p, "i4"), 1, GL_FALSE_B, m.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix4fv(loc(p, "i4"), 1, TRANSPOSE_B, m.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniformMatrix3fv(loc(p, "i4"), 1, GL_FALSE_B, m.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert_eq!(vs_bits(&gl, p, 140, 4), [SENTINEL; 4]);
}
