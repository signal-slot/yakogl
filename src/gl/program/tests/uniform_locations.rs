// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! uniform locations.

use super::*;

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn locations_number_vs_uniforms_first_then_fs_only_names() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    /* main.vert: viewSize; fill_color.frag: frag[14], viewSize */
    assert_eq!(loc(p, "viewSize"), 0);
    assert_eq!(loc(p, "frag"), 1);
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2, "a name in both stages is one uniform");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn location_of_array_element_zero_is_the_arrays_location() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    assert_eq!(loc(p, "frag[0]"), loc(p, "frag"));
    /* a non-array may not be addressed as [0]... but the offline reflection cannot tell; only pin arrays */
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn location_of_an_inactive_or_malformed_name_is_minus_one_without_error() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    for name in ["", "nope", "fra", "frag2", "frag[", "frag[x]", "frag[0", "[0]", "[0].x", "frag[14]", "frag[-1]"] {
        assert_eq!(loc(p, name), -1, "{name:?}");
    }
    // SAFETY: a null name is tolerated.
    assert_eq!(unsafe { glGetUniformLocation(p, core::ptr::null()) }, -1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn location_lookup_survives_an_over_long_name() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let long = std::format!("{}[3].{}", "a".repeat(40), "b".repeat(200));
    assert_eq!(loc(p, &long), -1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn location_on_an_unlinked_program_is_invalid_operation() {
    let gl = fresh();
    // SAFETY: plain GL call.
    let p = unsafe { glCreateProgram() };
    assert_eq!(loc(p, "u_color"), -1);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn location_of_a_plain_array_element() {
    let gl = fresh();
    let p = gl.program("main.vert", "fill_color.frag");
    let l = loc(p, "frag[3]");
    assert_ne!(l, -1);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform4f(l, 1.0, 2.0, 3.0, 4.0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(fs_bits(&gl, p, 12, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
}
