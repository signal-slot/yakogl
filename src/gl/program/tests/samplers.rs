// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! samplers.

use super::*;

#[test]
fn sampler_uniform_records_the_texture_unit_per_binding() {
    let gl = fresh();
    let p = setter_program(&gl);
    let seven: [GLint; 1] = [7];
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1i(loc(p, "tex"), 5);
        glUniform1iv(loc(p, "tex7"), 1, seven.as_ptr());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* tex has binding 3, tex7 binding 7 */
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[..8], [0, 0, 0, 5, 0, 0, 0, 7]);
    assert!(fs_bits(&gl, p, 0, 64).iter().all(|b| *b == SENTINEL), "a sampler has no block storage");
}

#[test]
fn real_sampler_uniforms_map_to_their_bindings() {
    let gl = fresh();
    let p = gl.program("uv.vert", "texture2.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glUniform1i(loc(p, "u_tex0"), 2);
        glUniform1i(loc(p, "u_tex1"), 6);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(&gl.ctx().objs_ref().programs[obj_index(p)].fs_sampler_unit[..2], &[2, 6]);
}

#[test]
fn sampler_unit_out_of_range_is_invalid_value() {
    let gl = fresh();
    let p = setter_program(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glUniform1i(loc(p, "tex"), 4);
        glUniform1i(loc(p, "tex"), CAP_COMBINED_TEXTURE_UNITS as GLint);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glUniform1i(loc(p, "tex"), -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glUniform1i(loc(p, "tex"), CAP_COMBINED_TEXTURE_UNITS as GLint - 1);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[3], CAP_COMBINED_TEXTURE_UNITS as u8 - 1);
}
