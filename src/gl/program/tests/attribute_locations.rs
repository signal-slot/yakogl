// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attribute locations.

use super::*;

#[test]
fn attrib_location_defaults_to_the_compiled_location() {
    let gl = fresh();
    let p = gl.program("color_uv.vert", "color_uv.frag");
    assert_eq!(attrib_loc(p, "a_pos"), 0);
    assert_eq!(attrib_loc(p, "a_color"), 1);
    assert_eq!(attrib_loc(p, "a_uv"), 2);
    assert_eq!(attrib_loc(p, "a_u"), -1);
    assert_eq!(attrib_loc(p, "a_uvw"), -1);
    assert_eq!(attrib_loc(p, ""), -1);
    // SAFETY: a null name is tolerated.
    assert_eq!(unsafe { glGetAttribLocation(p, core::ptr::null()) }, -1);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attrib_location_on_an_unlinked_program_is_invalid_operation() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    assert_eq!(attrib_loc(p, "a_pos"), -1);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn bind_attrib_location_takes_effect_at_the_next_link() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        bind_attrib(p, 5, "a_color");
        assert_eq!(attrib_loc(p, "a_color"), 1, "not before the relink");
        glLinkProgram(p);
    }
    assert_eq!(attrib_loc(p, "a_color"), 5);
    assert_eq!(attrib_loc(p, "a_pos"), 0);
    assert_eq!(
        gl.ctx().objs().programs[obj_index(p)].attrib_app_index[1],
        5,
        "VS input 1 is fed from generic attribute 5"
    );
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_attrib_location_can_swap_two_attributes() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    bind_attrib(p, 1, "a_pos");
    bind_attrib(p, 0, "a_color");
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (1, 0));
}

#[test]
fn rebinding_a_name_replaces_the_earlier_binding() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    bind_attrib(p, 5, "a_color");
    bind_attrib(p, 9, "a_color");
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 1);
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(attrib_loc(p, "a_color"), 9);
}

#[test]
fn binding_a_name_the_shader_does_not_have_is_harmless() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    bind_attrib(p, 0, "not_in_the_shader");
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (0, 1));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn two_attributes_bound_to_one_index_alias_and_link() {
    /* ES 2.0 2.10.4 allows aliasing, and a link error is permitted only
     * when EVERY path through the shader consumes several of a set bound
     * together -- which an implementation "is not required" to detect,
     * and which this one cannot: the reflection carries no control flow.
     * This used to fail the link, which refused programs the GL says must
     * link; `attribute_location.bind_aliasing.cond_*` is dEQP holding us
     * to it.
     *
     * Both names then report the index they were bound to, and both
     * inputs read that one vertex attribute. */
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    bind_attrib(p, 3, "a_pos");
    bind_attrib(p, 3, "a_color");
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(info_log(p), "", "a link that succeeds writes no error");
    assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (3, 3));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn rebinding_and_relinking_moves_the_attributes_and_leaves_a_hole() {
    /* `dEQP-GLES2.functional.attribute_location.bind_relink_hole.*` from
     * the 8b5428a sweep. A binding takes effect at the NEXT link, and the
     * one before it must leave nothing behind: the case binds, links,
     * draws, then rebinds so a different index goes unused ("the hole"),
     * relinks and draws again. A location cached from the first link is
     * what it is built to catch. */
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    bind_attrib(p, 0, "a_pos");
    bind_attrib(p, 2, "a_color"); /* 1 is the hole */
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!((attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")), (0, 2));

    /* the binding changes; the linked program does NOT, until it relinks */
    bind_attrib(p, 3, "a_pos");
    bind_attrib(p, 1, "a_color"); /* 0 and 2 are the holes now */
    assert_eq!(
        (attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")),
        (0, 2),
        "glBindAttribLocation takes effect at the next link, not at the call"
    );

    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(
        (attrib_loc(p, "a_pos"), attrib_loc(p, "a_color")),
        (3, 1),
        "the relink moves both, and nothing is left at the old indices"
    );
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_attrib_location_errors() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls; a null name is rejected.
    unsafe {
        bind_attrib(p, MAX_VERTEX_ATTRIBS as GLuint, "a_pos");
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        bind_attrib(p, 0, "gl_Vertex");
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the gl_ prefix is reserved");
        glBindAttribLocation(p, 0, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        bind_attrib(p + 1, 0, "a_pos");
        assert_ne!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 0);
    bind_attrib(p, MAX_VERTEX_ATTRIBS as GLuint - 1, "a_pos");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn one_binding_per_vertex_attribute_is_accepted() {
    let gl = fresh();
    // SAFETY: plain GL call.
    let p = unsafe { glCreateProgram() };
    for i in 0..MAX_VERTEX_ATTRIBS {
        bind_attrib(p, i as GLuint, &std::format!("attr{i}"));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds as usize, MAX_VERTEX_ATTRIBS);
}
