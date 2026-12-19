// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! task #46: struct and array-of-struct uniforms, from the spec side These say what GL answers for struct Light { highp vec3 color; highp float atten[3]; }; uniform Light u_lights[3]; They are written from dEQP's expectations (es2fUniformApiTests.cpp, `UniformCase::generateBasicUniforms`), not from the reflection the ES 1.00 front end happens to produce, so that the reflection shape has to meet them rather than the other way round. If that shape changes, the ONE helper below changes and none of the assertions do..

use super::*;

/// `(name, size, type)` of every active uniform, in no particular order:
/// GL does not fix the order, so a test that depended on it would be
/// testing this implementation rather than the specification.
fn active_uniforms(prog: GLuint) -> Vec<(String, GLint, GLenum)> {
    let mut out = Vec::new();
    for i in 0..get_iv(prog, GL_ACTIVE_UNIFORMS) as GLuint {
        let mut name = [0u8; 64];
        let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
        // SAFETY: name holds the announced bytes.
        unsafe {
            glGetActiveUniform(prog, i, 64, &mut len, &mut size, &mut ty, name.as_mut_ptr() as *mut GLchar);
        }
        out.push((String::from_utf8_lossy(&name[..len as usize]).into_owned(), size, ty));
    }
    out.sort();
    out
}

/* The three tests on `light_array_reflection` hand the GL core the
 * OFFLINE table's reflection shape (one flattened row per struct member)
 * on a program whose stages the build's back end compiled. build_locations
 * flattens only rows of an offline-compiled stage (`!shaderc::is_online`),
 * so they run on `fake_offline_program`, which marks the stages offline
 * (`TestGl::mark_stage_offline`): a `no-shader-table` build has no
 * offline stage of its own. The online shape of the same dEQP contract
 * is pinned by
 * `nested_struct_array_uniforms_reach_the_shader_as_deqp_sets_them`. */
#[test]
fn get_active_uniform_enumerates_one_entry_per_struct_array_element() {
    /* dEQP recurses per outer index for an array of structs and collapses
     * to a single "name[0]" entry ONLY where the element type is basic.
     * So `u_lights[3]` of a struct is six active uniforms, not two, and
     * `atten` reports the size of the INNER array (3), not of the nine
     * leaves the reflection flattens it into. */
    let gl = fresh();
    let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);
    let want: Vec<(String, GLint, GLenum)> = std::vec![
        ("u_lights[0].atten[0]".into(), 3, GL_FLOAT),
        ("u_lights[0].color".into(), 1, GL_FLOAT_VEC3),
        ("u_lights[1].atten[0]".into(), 3, GL_FLOAT),
        ("u_lights[1].color".into(), 1, GL_FLOAT_VEC3),
        ("u_lights[2].atten[0]".into(), 3, GL_FLOAT),
        ("u_lights[2].color".into(), 1, GL_FLOAT_VEC3),
    ];
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 6);
    assert_eq!(active_uniforms(p), want);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn active_uniform_max_length_spans_the_indexed_struct_names() {
    /* the longest is "u_lights[0].atten[0]", 20 characters, and GL counts
     * the NUL */
    let gl = fresh();
    let p = fake_program(&gl, light_array_reflection(), std::vec![]);
    let longest = active_uniforms(p).iter().map(|(n, _, _)| n.len()).max().unwrap();
    assert_eq!(longest, 20);
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH), 21);
}

/// ES 3.0 section 2.12.6: a name with the reserved prefix `gl_` has no
/// location, even when the program carries a row of that name (the
/// online compiler's gl_DepthRange rows, which the GL core fills).
///
/// Revert check: drop the prefix test in glGetUniformLocation and the
/// row answers a location.
#[test]
fn a_gl_prefixed_name_has_no_location() {
    let gl = fresh();
    let p = fake_program(
        &gl,
        std::vec![],
        std::vec![uni("k", 0, 1, GL_FLOAT, 1), uni("gl_DepthRange.near", 1, 1, GL_FLOAT, 1)],
    );
    assert!(loc(p, "k") >= 0);
    assert_eq!(loc(p, "gl_DepthRange.near"), -1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn struct_array_uniform_locations_follow_the_gl_naming_rules() {
    let gl = fresh();
    let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);

    /* every element of the struct array has its own location */
    let l0 = loc(p, "u_lights[0].color");
    let l1 = loc(p, "u_lights[1].color");
    let l2 = loc(p, "u_lights[2].color");
    assert!(l0 >= 0 && l1 >= 0 && l2 >= 0, "{l0} {l1} {l2}");
    assert!(l0 != l1 && l1 != l2 && l0 != l2, "each element is its own uniform");

    /* ... and so does every element of a member's own array */
    assert!(loc(p, "u_lights[2].atten[1]") >= 0);
    assert_ne!(loc(p, "u_lights[2].atten[1]"), loc(p, "u_lights[2].atten[0]"));

    /* "[0]" of an array names the array itself (GL ES 2.0 2.10.4) */
    assert_eq!(loc(p, "u_lights[0].atten[0]"), loc(p, "u_lights[0].atten"));

    /* the struct array itself is not an active uniform, with or without
     * an index: only its leaves are */
    assert_eq!(loc(p, "u_lights"), -1, "the array of structs is not a uniform");
    assert_eq!(loc(p, "u_lights[0]"), -1, "nor is one of its structs");
    assert_eq!(loc(p, "u_lights[3].color"), -1, "past the end");
    assert_eq!(loc(p, "u_lights[0].atten[3]"), -1, "past the inner array");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn a_write_to_a_struct_members_array_stops_at_that_array() {
    /* GL ES 2.0 2.10.4: a count that runs past the end of the array is
     * clamped to the elements that remain -- and the array that bounds it
     * is `atten`'s own three, not the nine leaves the flattening makes of
     * it, so light 0's write must not spill into light 1's. */
    let gl = fresh();
    let p = fake_offline_program(&gl, light_array_reflection(), std::vec![]);
    let v = [7.0f32; 8];
    // SAFETY: v holds the eight elements announced.
    unsafe { glUniform1fv(loc(p, "u_lights[0].atten[1]"), 8, v.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);

    let block = vs_bits(&gl, p, 12, 9);
    assert_eq!(&block[1..3], &[7.0f32.to_bits(); 2], "atten[1] and atten[2] of light 0");
    assert_eq!(block[0], SENTINEL, "atten[0] was not in the range");
    assert_eq!(&block[3..9], &[SENTINEL; 6], "lights 1 and 2 are untouched");
}
