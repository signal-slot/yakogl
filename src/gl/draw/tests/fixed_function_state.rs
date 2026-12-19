// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! fixed-function state.

use super::*;

#[test]
fn default_state_draw() {
    let gl = Gl::new(64, 48);
    basic(&gl);
    let d = draw_tri(&gl).draw;
    assert_eq!(d.viewport, [0, 0, 64, 48]);
    assert_eq!(d.depth_range, [0.0, 1.0]);
    assert!(!d.depth_test);
    assert_eq!(d.depth_func, GLES_CMP_LESS);
    assert!(d.depth_write);
    assert!(!d.polygon_offset);
    assert_eq!((d.polygon_offset_factor, d.polygon_offset_units), (0.0, 0.0));
    assert!(!d.blend);
    assert_eq!(d.cull, GLES_CULL_NONE);
    assert!(!d.front_cw);
    assert_eq!(d.line_width, 1.0);
    assert!(!d.scissor);
    assert!(!d.stencil);
    assert_eq!((d.stencil_func, d.stencil_back_func), (GLES_CMP_ALWAYS, GLES_CMP_ALWAYS));
    assert_eq!((d.stencil_ref, d.stencil_back_ref), (0, 0));
    assert_eq!((d.stencil_cmp_mask, d.stencil_back_cmp_mask), (0xff, 0xff));
    assert_eq!((d.stencil_write_mask, d.stencil_back_write_mask), (0xff, 0xff));
    assert_eq!((d.stencil_sfail, d.stencil_dpfail, d.stencil_dppass), (GLES_SOP_KEEP, GLES_SOP_KEEP, GLES_SOP_KEEP));
    assert!(d.color_write);
    assert_eq!(d.index_count2, 0);
}

#[test]
fn viewport_scissor_depth_range_pass_through() {
    let gl = Gl::new(64, 64);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(-5, 7, 30, 20);
        glScissor(1, 2, 3, 4);
        glEnable(GL_SCISSOR_TEST);
        glDepthRangef(0.25, 0.75);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!(d.viewport, [-5, 7, 30, 20]);
    assert!(d.scissor);
    assert_eq!(d.scissor_rect, [1, 2, 3, 4]);
    assert_eq!(d.depth_range, [0.25, 0.75]);
}

#[test]
fn scissor_rect_passes_through_while_the_test_is_disabled() {
    let gl = Gl::new(64, 64);
    basic(&gl);
    // SAFETY: plain GL call.
    unsafe { glScissor(1, 2, 3, 4) };
    let d = draw_tri(&gl).draw;
    assert!(!d.scissor);
    assert_eq!(d.scissor_rect, [1, 2, 3, 4]);
}

#[test]
fn depth_state_passes_through() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_GEQUAL);
        glDepthMask(0);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.depth_test);
    assert_eq!(d.depth_func, GLES_CMP_GEQUAL);
    assert!(!d.depth_write);
}

#[test]
fn polygon_offset_and_line_width_pass_through() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_POLYGON_OFFSET_FILL);
        glPolygonOffset(-1.5, 4.0);
        glLineWidth(3.0);
        glDrawArrays(GL_LINE_LOOP, 0, 3);
    }
    let d = one(&gl).draw;
    assert!(d.polygon_offset);
    assert_eq!((d.polygon_offset_factor, d.polygon_offset_units), (-1.5, 4.0));
    assert_eq!(d.line_width, 3.0);
    assert_eq!(d.prim, GLES_PRIM_LINE_LOOP);
}

#[test]
fn cull_resolves_enable_mode_and_front_face_to_the_culled_winding() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    /* (cull mode, front face) -> winding of the culled faces */
    let table = [
        (GL_BACK, GL_CCW, GLES_CULL_CW), /* GL defaults: back faces are clockwise */
        (GL_BACK, GL_CW, GLES_CULL_CCW),
        (GL_FRONT, GL_CCW, GLES_CULL_CCW),
        (GL_FRONT, GL_CW, GLES_CULL_CW),
    ];
    for (mode, front, want) in table {
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_CULL_FACE);
            glCullFace(mode);
            glFrontFace(front);
        }
        let d = draw_tri(&gl).draw;
        assert_eq!(d.cull, want, "cull 0x{mode:x} front 0x{front:x}");
        assert_eq!(d.front_cw, front == GL_CW);
        // SAFETY: plain GL call.
        unsafe { glDisable(GL_CULL_FACE) };
        assert_eq!(draw_tri(&gl).draw.cull, GLES_CULL_NONE, "culling disabled");
    }
}

#[test]
fn cull_is_in_gl_winding_terms_for_either_target_orientation() {
    /* flip_y tells the backend to mirror the winding; the resolver
     * reports the GL-space winding for a window and an FBO alike. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glEnable(GL_CULL_FACE) };
    let window = draw_tri(&gl).draw;
    fbo_8x8();
    let fbo = draw_tri(&gl).draw;
    assert!(window.flip_y && !fbo.flip_y);
    assert_eq!(window.cull, GLES_CULL_CW);
    assert_eq!(fbo.cull, GLES_CULL_CW);
}

#[test]
fn cull_front_and_back_drops_polygons_and_keeps_points_and_lines() {
    /* ES 3.0 3.6.1: FRONT_AND_BACK culls every polygon; points and lines
     * are never culled. (The ignored test this replaces expected the
     * triangles to be drawn unculled, which misreads the spec.) */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_CULL_FACE);
        glCullFace(GL_FRONT_AND_BACK);
        glClear(GL_COLOR_BUFFER_BIT);
        for mode in [GL_TRIANGLES, GL_TRIANGLE_STRIP, GL_TRIANGLE_FAN] {
            glDrawArrays(mode, 0, 3);
            glDrawElements(mode, 3, GL_UNSIGNED_SHORT, [0u16, 1, 2].as_ptr() as *const c_void);
        }
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.draws().is_empty());
    assert!(pending_clear().color, "the clear waits for a draw that is recorded");
    for mode in [GL_POINTS, GL_LINES, GL_LINE_STRIP, GL_LINE_LOOP] {
        // SAFETY: plain GL call.
        unsafe { glDrawArrays(mode, 0, 3) };
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(one(&gl).draw.cull, GLES_CULL_NONE);
    }
    /* an incomplete framebuffer is still an error for a culled draw */
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
}

#[test]
fn stencil_front_and_back_state_are_resolved_separately() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_STENCIL_TEST);
        glStencilFuncSeparate(GL_FRONT, GL_LESS, 3, 0x0f);
        glStencilFuncSeparate(GL_BACK, GL_NOTEQUAL, 200, 0xf0);
        glStencilOpSeparate(GL_FRONT, GL_ZERO, GL_INCR, GL_REPLACE);
        glStencilOpSeparate(GL_BACK, GL_INVERT, GL_DECR_WRAP, GL_INCR_WRAP);
        glStencilMaskSeparate(GL_FRONT, 0x3c);
        glStencilMaskSeparate(GL_BACK, 0xc3);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.stencil);
    assert_eq!((d.stencil_func, d.stencil_ref, d.stencil_cmp_mask), (GLES_CMP_LESS, 3, 0x0f));
    assert_eq!((d.stencil_back_func, d.stencil_back_ref, d.stencil_back_cmp_mask), (GLES_CMP_NOTEQUAL, 200, 0xf0));
    assert_eq!(
        (d.stencil_sfail, d.stencil_dpfail, d.stencil_dppass),
        (GLES_SOP_ZERO, GLES_SOP_INCR_SAT, GLES_SOP_REPLACE)
    );
    assert_eq!(
        (d.stencil_back_sfail, d.stencil_back_dpfail, d.stencil_back_dppass),
        (GLES_SOP_INVERT, GLES_SOP_DECR_WRAP, GLES_SOP_INCR_WRAP)
    );
    assert_eq!((d.stencil_write_mask, d.stencil_back_write_mask), (0x3c, 0xc3));
}

#[test]
fn stencil_masks_are_truncated_to_the_8_stencil_bits() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glStencilFunc(GL_EQUAL, 1, 0xffff_ff0f);
        glStencilMask(0xffff_fff0);
    }
    let d = draw_tri(&gl).draw;
    assert_eq!((d.stencil_cmp_mask, d.stencil_back_cmp_mask), (0x0f, 0x0f));
    assert_eq!((d.stencil_write_mask, d.stencil_back_write_mask), (0xf0, 0xf0));
    assert!(!d.stencil, "state is resolved even with the test disabled");
    assert_eq!(d.stencil_func, GLES_CMP_EQUAL);
}
