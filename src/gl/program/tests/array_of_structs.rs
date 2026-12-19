// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! array-of-structs members (flattened per member by the offline table).

use super::*;

#[test]
fn struct_array_member_location_carries_the_element_in_the_upper_bits() {
    let gl = fresh();
    let p = lit_program(&gl);
    let base = loc(p, "u_spots.spot[0].position");
    assert!((0..1 << LOC_ELEM_SHIFT).contains(&base));
    assert_eq!(loc(p, "u_spots.spot[3].position"), base | (3 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_spots.spot[15].position"), base | (15 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_spots.spot[16].position"), -1, "beyond the array");
    assert_eq!(loc(p, "u_spots.spot[3].nothing"), -1);
    assert_eq!(loc(p, "u_spots.nope[3].position"), -1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn struct_array_member_with_an_inner_array_scales_the_element() {
    let gl = fresh();
    let p = lit_program(&gl);
    let base = loc(p, "u_suns.sun[0].matrices");
    assert!(base >= 0);
    /* each light holds 4 matrices: light 1 starts at element 4 */
    assert_eq!(loc(p, "u_suns.sun[1].matrices"), base | (4 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_suns.sun[3].matrices"), base | (12 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_suns.sun[4].matrices"), -1);
}

#[test]
fn set_vec3_member_of_struct_array_element() {
    let gl = fresh();
    let p = lit_program(&gl);
    // SAFETY: plain GL calls.
    unsafe { glUniform3f(loc(p, "u_spots.spot[3].position"), 1.0, 2.0, 3.0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* vec3 elements are vec4-strided: element 3 starts at 0 + 3 * 4 */
    assert_eq!(
        fs_bits(&gl, p, 11, 5),
        bits(&[None, Some(1.0), Some(2.0), Some(3.0), None]),
        "only the three components of element 3"
    );
}

#[test]
fn set_scalar_members_of_struct_array_elements() {
    let gl = fresh();
    let p = lit_program(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1f(loc(p, "u_spots.spot[15].coneAngle"), 0.5);
        glUniform1i(loc(p, "u_spots.spot[2].pcfSamples"), -2);
        glUniform1f(loc(p, "u_suns.sun[3].shadowBias"), 8.0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 128 + 14, 2), bits(&[None, Some(0.5)]));
    assert_eq!(fs_bits(&gl, p, 144, 4), [SENTINEL, SENTINEL, (-2i32) as u32, SENTINEL]);
    assert_eq!(fs_bits(&gl, p, 436, 4), bits(&[None, None, None, Some(8.0)]));
}

#[test]
fn set_matrices_of_one_struct_array_element() {
    let gl = fresh();
    let p = lit_program(&gl);
    let m: Vec<f32> = (0..64).map(|i| i as f32 + 0.5).collect();
    let l = loc(p, "u_suns.sun[1].matrices");
    // SAFETY: m holds the four matrices announced.
    unsafe { glUniformMatrix4fv(l, 4, GL_FALSE_B, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 164 + 64, 64), fbits(&m));
    assert_eq!(fs_bits(&gl, p, 164 + 63, 1), [SENTINEL]);
    assert_eq!(fs_bits(&gl, p, 164 + 128, 1), [SENTINEL]);
}

#[test]
fn a_struct_member_that_is_not_an_array_takes_count_one_only() {
    /* This test used to expect the write to run on into the following structs' members. GL ES 3.0 2.12.6:
     * "u_spots.spot[14].position" is a vec3, not an array, so count > 1 is GL_INVALID_OPERATION; the
     * struct array around it is not the uniform's array. */
    let gl = fresh();
    let p = lit_program(&gl);
    let v: Vec<f32> = (0..15).map(|i| i as f32 + 1.0).collect();
    let ones = [1.0f32; 8];
    // SAFETY: the arrays hold the values announced.
    unsafe {
        glUniform3fv(loc(p, "u_spots.spot[14].position"), 5, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform1fv(loc(p, "u_suns.sun[2].shadowBias"), 8, ones.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glUniform3fv(loc(p, "u_spots.spot[14].position"), 1, v.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 56, 8), bits(&[Some(1.0), Some(2.0), Some(3.0), None, None, None, None, None]));
    assert_eq!(fs_bits(&gl, p, 436, 4), [SENTINEL; 4]);
}

#[test]
fn an_inner_array_write_is_clamped_to_the_inner_array() {
    /* matrices is mat4[4] per light: the location of light k's matrices addresses a 4-element array */
    let gl = fresh();
    let p = lit_program(&gl);
    let m = [2.0f32; 16 * 8];
    // SAFETY: m holds the eight matrices announced.
    unsafe {
        glUniformMatrix4fv(loc(p, "u_suns.sun[3].matrices"), 8, TRANSPOSE_B, m.as_ptr());
        glUniformMatrix4fv(loc(p, "u_suns.sun[1].matrices"), 8, TRANSPOSE_B, m.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 164 + 192, 64), fbits(&[2.0; 64]));
    assert_eq!(fs_bits(&gl, p, 420, 2), [SENTINEL; 2], "direction, behind the matrices");
    assert_eq!(fs_bits(&gl, p, 164 + 64, 64), fbits(&[2.0; 64]));
    assert_eq!(fs_bits(&gl, p, 164 + 128, 64), [SENTINEL; 64], "light 2's matrices are not light 1's array");
}

#[test]
fn an_inner_array_element_has_its_own_location() {
    let gl = fresh();
    let p = lit_program(&gl);
    let base = loc(p, "u_suns.sun[0].matrices");
    assert_eq!(loc(p, "u_suns.sun[1].matrices[2]"), base | (6 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_suns.sun[0].matrices[3]"), base | (3 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_suns.sun[0].matrices[4]"), -1, "past the inner array");
    assert_eq!(loc(p, "u_suns.sun[3].matrices[3]"), base | (15 << LOC_ELEM_SHIFT));
    assert_eq!(loc(p, "u_spots.spot[2].position[1]"), -1, "position is not an array");
    assert_eq!(loc(p, "u_spots.spot[2].position[0]"), loc(p, "u_spots.spot[2].position"));
    let big = std::format!("u_suns.sun[{}].matrices", u64::MAX / 2);
    assert_eq!(loc(p, &big), -1, "a huge index does not wrap to a valid element");
    let m: Vec<f32> = (0..32).map(|i| i as f32).collect();
    // SAFETY: m holds the two matrices announced.
    unsafe { glUniformMatrix4fv(loc(p, "u_suns.sun[1].matrices[2]"), 2, 0, m.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 164 + 6 * 16, 32), fbits(&m));
    assert_eq!(fs_bits(&gl, p, 164 + 8 * 16, 1), [SENTINEL]);
}

#[test]
fn element_bits_beyond_the_array_write_nothing() {
    let gl = fresh();
    let p = lit_program(&gl);
    let l = loc(p, "u_suns.sun[0].shadowBias") | (4 << LOC_ELEM_SHIFT);
    // SAFETY: plain GL call.
    unsafe { glUniform1f(l, 9.0) };
    assert_eq!(fs_bits(&gl, p, 436, 8), [SENTINEL; 8]);
}

#[test]
fn get_uniform_reads_the_element_the_location_addresses() {
    let gl = fresh();
    let p = lit_program(&gl);
    let l = loc(p, "u_suns.sun[2].shadowBias");
    let mut out = [0f32; 8];
    // SAFETY: plain GL calls; out is larger than the four floats of the member.
    unsafe {
        glUniform1f(loc(p, "u_suns.sun[0].shadowBias"), 3.0);
        glUniform1f(l, 7.0);
        glGetUniformfv(p, l, out.as_mut_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(out, [7.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "one float, element 2");
}
