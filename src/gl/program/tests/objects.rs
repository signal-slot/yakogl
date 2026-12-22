// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! program objects: create / delete / is.

use super::*;

#[test]
fn create_program_returns_distinct_nonzero_handles() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let (a, b) = (glCreateProgram(), glCreateProgram());
        assert!(a != 0 && b != 0 && a != b);
        assert_eq!(glIsProgram(a), GL_TRUE_B);
        assert_eq!(glIsProgram(0), GL_FALSE_B);
        assert_eq!(glIsProgram(b + 1), GL_FALSE_B);
        assert_eq!(glIsProgram(MAX_PROGRAMS as GLuint), GL_FALSE_B);
        assert_eq!(glIsProgram(GLuint::MAX), GL_FALSE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn new_program_state() {
    let gl = fresh();
    // SAFETY: plain GL call.
    let p = unsafe { glCreateProgram() };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
    assert_eq!(get_iv(p, GL_DELETE_STATUS), 0);
    assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 0);
    assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
    assert_eq!(info_log(p), "");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn create_program_out_of_handles_is_out_of_memory() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let handles: Vec<GLuint> = (1..MAX_PROGRAMS).map(|_| glCreateProgram()).collect();
        assert!(handles.iter().all(|h| *h != 0));
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(gl.logs().iter().all(|l| !l.contains("YAKOGL_MAX_PROGRAMS")), "no line while there is room");
        assert_eq!(glCreateProgram(), 0);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        /* the line names the limit and the build option that sets it */
        let want = format!(
            "all {} programs are in use (the build option YAKOGL_MAX_PROGRAMS is {};",
            MAX_PROGRAMS - 1,
            MAX_PROGRAMS
        );
        let logs = gl.logs();
        assert_eq!(logs.iter().filter(|l| l.contains(&want)).count(), 1, "{logs:?}");
        /* a deleted program makes room for one more, in its slot */
        let last = handles[handles.len() - 1];
        glDeleteProgram(last);
        assert_eq!(glCreateProgram(), last);
        assert_eq!(glCreateProgram(), 0);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn create_program_without_a_current_context_returns_zero() {
    let gl = fresh();
    // SAFETY: the context is made current again before any other GL call.
    unsafe {
        context::gl_context_set_current(core::ptr::null_mut());
        let p = glCreateProgram();
        context::gl_context_set_current(gl.ctx());
        assert_eq!(p, 0);
    }
}

#[test]
fn delete_program_zero_is_ignored_and_unknown_is_invalid_value() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDeleteProgram(3);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glDeleteProgram(GLuint::MAX);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        let p = glCreateProgram();
        glDeleteProgram(p);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(glIsProgram(p), GL_FALSE_B);
        glDeleteProgram(p);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}

#[test]
fn deleted_program_handle_is_reused_with_clean_state() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
    bind_attrib(p, 4, "a_color");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p); /* fails: v_uv is not written */
        assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
        glDeleteProgram(p);
        assert_eq!(glCreateProgram(), p);
    }
    assert_eq!(get_iv(p, GL_ATTACHED_SHADERS), 0);
    assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].num_attrib_binds, 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn delete_of_the_current_program_leaves_no_dangling_binding() {
    let gl = fresh();
    let p = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glDeleteProgram(p);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let c = gl.ctx();
        let cur = c.cur_program;
        assert!(cur == 0 || c.objs().programs[obj_index(cur)].used);
        glUseProgram(0);
        assert_eq!(glIsProgram(p), GL_FALSE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn delete_of_the_current_program_is_deferred() {
    let gl = fresh();
    let p = gl.program("passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(p);
        glDeleteProgram(p);
        assert_eq!(glIsProgram(p), GL_TRUE_B);
        assert_eq!(get_iv(p, GL_DELETE_STATUS), 1);
        glUniform4f(loc(p, "u_color"), 1.0, 2.0, 3.0, 4.0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glUseProgram(0);
        assert_eq!(glIsProgram(p), GL_FALSE_B);
    }
}

#[test]
fn delete_program_releases_its_gpu_allocations() {
    let gl = fresh();
    let p = gl.program("passthrough.vert", "uniform_color.frag");
    let verts: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    // SAFETY: plain GL calls; the client vertex array outlives the draw.
    unsafe {
        use crate::gl::{draw::glDrawArrays, vertex::*};
        glUseProgram(p);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let program_heap: Vec<u64> = gl
        .mem_events()
        .iter()
        .filter_map(|e| match e {
            MemEvent::Alloc { heap, gpu, .. } if *heap != crate::testutil::HEAP_DATA => Some(*gpu),
            _ => None,
        })
        .collect();
    assert!(!program_heap.is_empty(), "the draw uploaded the program's USC");
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(p);
        glUseProgram(0); /* the current program goes when it stops being current */
    }
    let freed: Vec<u64> = gl
        .mem_events()
        .iter()
        .filter_map(|e| match e {
            MemEvent::Free { gpu } => Some(*gpu),
            _ => None,
        })
        .collect();
    for gpu in program_heap {
        assert!(freed.contains(&gpu), "USC allocation {gpu:#x} is freed with the program");
    }
}
