// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attach / detach.

use super::*;

#[test]
fn attach_and_detach_track_the_attached_shaders() {
    let gl = fresh();
    let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 2);
    // SAFETY: plain GL calls.
    unsafe {
        glDetachShader(p, v);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
        glDetachShader(p, f);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
        glAttachShader(p, f);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attach_needs_no_compiled_shader() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        let s = glCreateShader(GL_VERTEX_SHADER);
        glAttachShader(p, s);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 1);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attach_twice_or_a_second_shader_of_a_stage_is_invalid_operation() {
    let gl = fresh();
    let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    let v2 = gl.shader(GL_VERTEX_SHADER, "uv.vert");
    // SAFETY: plain GL calls.
    unsafe {
        glAttachShader(p, v);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "already attached");
        glAttachShader(p, v2);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "GL ES: one shader per stage");
        glAttachShader(p, f);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    let c = gl.ctx();
    assert_eq!((c.objs().programs[obj_index(p)].vs, c.objs().programs[obj_index(p)].fs), (v, f));
}

#[test]
fn a_shader_can_be_attached_to_several_programs() {
    let gl = fresh();
    let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        let q = glCreateProgram();
        glAttachShader(q, v);
        assert_eq!(get_iv(q, GL_ATTACHED_SHADERS), 1);
    }
    assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attach_and_detach_reject_unknown_names() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        let s = glCreateShader(GL_VERTEX_SHADER);
        glAttachShader(p, 99);
        assert_ne!(gl.error(), GL_NO_ERROR);
        glAttachShader(40, s);
        assert_ne!(gl.error(), GL_NO_ERROR);
        glDetachShader(40, s);
        assert_ne!(gl.error(), GL_NO_ERROR);
        assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
    }
}

#[test]
fn detach_of_a_shader_that_is_not_attached_is_invalid_operation() {
    let gl = fresh();
    let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    let other = gl.shader(GL_VERTEX_SHADER, "uv.vert");
    // SAFETY: plain GL calls.
    unsafe {
        glDetachShader(p, other);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glDetachShader(p, v);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDetachShader(p, v);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "already detached");
    }
}

#[test]
fn detach_of_shader_zero_is_an_error() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glDetachShader(p, 0);
    }
    assert_ne!(gl.error(), GL_NO_ERROR);
}

#[test]
fn detach_keeps_a_linked_program_linked() {
    let gl = fresh();
    let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        glDetachShader(p, v);
        glDetachShader(p, f);
    }
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "the executable is independent of the attachments");
    assert_eq!(loc(p, "u_color"), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_attached_shaders_lists_vs_then_fs() {
    let gl = fresh();
    let (p, v, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: the output arrays hold maxCount handles.
    unsafe {
        let mut out = [0xffu32; 4];
        let mut n: GLsizei = -1;
        glGetAttachedShaders(p, 4, &mut n, out.as_mut_ptr());
        assert_eq!((n, out), (2, [v, f, 0xff, 0xff]));

        let mut out = [0xffu32; 4];
        glGetAttachedShaders(p, 1, &mut n, out.as_mut_ptr());
        assert_eq!((n, out), (1, [v, 0xff, 0xff, 0xff]), "maxCount limits what is written");

        glGetAttachedShaders(p, 0, &mut n, out.as_mut_ptr());
        assert_eq!(n, 0);

        glDetachShader(p, v);
        let mut out = [0xffu32; 4];
        glGetAttachedShaders(p, 4, &mut n, out.as_mut_ptr());
        assert_eq!((n, out), (1, [f, 0xff, 0xff, 0xff]));

        /* a null count is fine */
        glGetAttachedShaders(p, 4, core::ptr::null_mut(), out.as_mut_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}

#[test]
fn get_attached_shaders_errors() {
    let gl = fresh();
    // SAFETY: nothing may be written on error.
    unsafe {
        let p = glCreateProgram();
        let mut out = [0xffu32; 2];
        let mut n: GLsizei = -1;
        glGetAttachedShaders(p, -1, &mut n, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetAttachedShaders(p + 1, 2, &mut n, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!((n, out), (-1, [0xff; 2]));
    }
}
