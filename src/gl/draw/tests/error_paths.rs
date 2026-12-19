// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! error paths.

use super::*;

#[test]
fn draw_without_a_program_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: `idx` outlives the calls.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn draw_with_a_program_whose_relink_failed_is_invalid_operation() {
    let gl = Gl::new(16, 16);
    let vs = gl.shader(GL_VERTEX_SHADER, "passthrough.vert");
    let fs = gl.shader(GL_FRAGMENT_SHADER, "uniform_color.frag");
    // SAFETY: plain GL calls; TRI is a static.
    unsafe {
        let prog = glCreateProgram();
        glAttachShader(prog, vs);
        glAttachShader(prog, fs);
        glLinkProgram(prog);
        glUseProgram(prog);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDetachShader(prog, fs);
        glLinkProgram(prog); /* fails: the current program is now unlinked */
        let mut ok: GLint = 1;
        glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 0);
        gl.error();
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(gl.draws().is_empty());
}

#[test]
fn negative_count_or_first_is_invalid_value() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: `idx` outlives the calls.
    unsafe {
        glDrawArrays(GL_TRIANGLES, 0, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glDrawArrays(GL_TRIANGLES, -1, 3);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glDrawElements(GL_TRIANGLES, -3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn bad_mode_is_invalid_enum() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: `idx` outlives the calls.
    unsafe {
        glDrawArrays(0x0007, 0, 3);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glDrawElements(GL_TRIANGLES + 100, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    assert!(gl.draws().is_empty());
}

#[test]
fn zero_count_draws_nothing_without_an_error() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 0);
        glDrawElements(GL_TRIANGLES, 0, GL_UNSIGNED_SHORT, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.draws().is_empty());
    assert!(draw_tri(&gl).draw.do_clear, "the pending clear waits for a real draw");
}

#[test]
fn every_primitive_mode_reaches_the_backend() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let table = [
        (GL_POINTS, GLES_PRIM_POINTS),
        (GL_LINES, GLES_PRIM_LINES),
        (GL_LINE_LOOP, GLES_PRIM_LINE_LOOP),
        (GL_LINE_STRIP, GLES_PRIM_LINE_STRIP),
        (GL_TRIANGLES, GLES_PRIM_TRIANGLES),
        (GL_TRIANGLE_STRIP, GLES_PRIM_TRI_STRIP),
        (GL_TRIANGLE_FAN, GLES_PRIM_TRI_FAN),
    ];
    for (mode, prim) in table {
        // SAFETY: plain GL call; TRI holds the 3 vertices.
        unsafe { glDrawArrays(mode, 0, 3) };
        let d = one(&gl).draw;
        assert_eq!(d.prim, prim);
        assert_eq!(d.index_count, 3);
        assert_eq!(d.index_buf_gpu, 0, "non-indexed: sequential");
        assert!(d.index_cpu.is_null());
    }
}

#[test]
fn backend_draw_failure_is_out_of_memory_and_logged() {
    /* The backend reports a draw it could not record (arena overflow, a
     * count beyond its index path) with a negative result: the draw is
     * handed over once, the clear is consumed, and the loss is an error
     * with one log line per draw while the budget lasts. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.set_draw_result(-5);
    gl.logs();
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.draws().len(), 1);
    assert!(!pending_clear().color);
    // SAFETY: plain GL calls; the index array outlives the call.
    unsafe {
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, [0u16, 1, 2].as_ptr() as *const c_void);
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        assert_eq!(gl.error(), GL_OUT_OF_MEMORY, "a failed clear-only kick too");
    }
    let logs = gl.logs();
    assert_eq!(
        logs.iter().filter(|l| l.contains("was not recorded (-5); the frame is missing it")).count(),
        3,
        "{logs:?}"
    );
    gl.set_draw_result(0);
    gl.draws();
    draw_tri(&gl);
}

#[test]
fn a_draw_the_backend_cannot_index_is_out_of_memory() {
    /* the real backend refuses more than 65535 vertices (-EINVAL):
     * the mock stands in with its result */
    let gl = Gl::new(16, 16);
    basic(&gl);
    gl.set_draw_result(-22);
    // SAFETY: plain GL call; TRI is only read for the vertices staged.
    unsafe { glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 70000) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    gl.set_draw_result(0);
}

#[test]
fn draw_without_a_current_context_is_ignored() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let idx: [u16; 3] = [0, 1, 2];
    // SAFETY: the context is made current again before the guard needs it.
    unsafe {
        context::gl_context_set_current(core::ptr::null_mut());
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glDrawArrays(GL_TRIANGLES, 0, -1);
        glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, 2);
        gl_flush_pending_clear();
        gl_draw_invalidate_program(1);
        assert!(gl_draw_debug_usc(1, 0).is_null());
        context::gl_context_set_current(gl.ctx());
    }
    assert!(gl.draws().is_empty());
    assert_eq!(gl.error(), GL_NO_ERROR, "nothing was recorded in the (non-current) context");
}
