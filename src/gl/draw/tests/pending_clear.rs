// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pending clear.

use super::*;

#[test]
fn take_pending_ds_clears_moves_values_and_resets_the_flags() {
    let mut pc = PendingClear {
        color: true,
        rgba: [0.5; 4],
        depth: true,
        depth_value: 0.25,
        stencil: true,
        stencil_value: 7,
        fb: 0,
        state: ClearState::CLEAR_ALL,
    };
    let mut d = GlesDraw::ZERO;
    take_pending_ds_clears(&mut d, &mut pc, (true, true));
    assert!(d.do_clear_depth && d.do_clear_stencil);
    assert_eq!((d.clear_depth, d.clear_stencil), (0.25, 7));
    assert!(!pc.depth && !pc.stencil);
    assert!(pc.color, "the colour clear is not this helper's");
}

#[test]
fn take_pending_ds_clears_without_a_clear_reports_the_gl_defaults() {
    let mut pc = PendingClear {
        color: false,
        rgba: [0.0; 4],
        depth: false,
        depth_value: 0.25,
        stencil: false,
        stencil_value: 7,
        fb: 0,
        state: ClearState::CLEAR_ALL,
    };
    let mut d = GlesDraw::ZERO;
    take_pending_ds_clears(&mut d, &mut pc, (true, true));
    assert!(!d.do_clear_depth && !d.do_clear_stencil);
    assert_eq!((d.clear_depth, d.clear_stencil), (1.0, 0));
}

#[test]
fn clear_then_draw_fuses_the_clear_into_the_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert!(gl.draws().is_empty(), "glClear alone only records");
    let d = draw_tri(&gl);
    assert!(d.draw.do_clear);
    assert_eq!(d.draw.clear_rgba, [0.25, 0.5, 0.75, 1.0]);
    assert!(!d.draw.do_clear_depth && !d.draw.do_clear_stencil);
    assert_eq!(d.draw.index_count, 3);
}

#[test]
fn second_draw_after_a_clear_does_not_clear_again() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT) };
    let first = draw_tri(&gl);
    assert!(first.draw.do_clear && first.draw.do_clear_depth && first.draw.do_clear_stencil);
    let second = draw_tri(&gl);
    assert!(!second.draw.do_clear && !second.draw.do_clear_depth && !second.draw.do_clear_stencil);
}

#[test]
fn draw_without_a_clear_has_no_clear_and_default_clear_values() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let d = draw_tri(&gl);
    assert!(!d.draw.do_clear && !d.draw.do_clear_depth && !d.draw.do_clear_stencil);
    assert_eq!(d.draw.clear_depth, 1.0);
    assert_eq!(d.draw.clear_stencil, 0);
}

#[test]
fn clear_colour_is_captured_at_glclear_time() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glClearColor(0.0, 1.0, 0.0, 1.0);
    }
    assert_eq!(draw_tri(&gl).draw.clear_rgba, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn depth_and_stencil_clear_values_reach_the_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(0.25);
        glClearStencil(0x1a5); /* masked to the 8 stencil bits */
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glClearDepthf(0.75); /* after the clear: not this clear's value */
    }
    let d = draw_tri(&gl);
    assert!(!d.draw.do_clear, "no colour clear was asked for");
    assert!(d.draw.do_clear_depth && d.draw.do_clear_stencil);
    assert_eq!(d.draw.clear_depth, 0.25);
    assert_eq!(d.draw.clear_stencil, 0xa5);
}

#[test]
fn depth_only_clear_leaves_stencil_alone() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe { glClear(GL_DEPTH_BUFFER_BIT) };
    let d = draw_tri(&gl);
    assert!(d.draw.do_clear_depth);
    assert!(!d.draw.do_clear_stencil && !d.draw.do_clear);
    assert_eq!(d.draw.clear_depth, 1.0);
}

#[test]
fn flush_emits_a_clear_only_draw_for_a_clear_nothing_followed() {
    let gl = Gl::new(32, 16);
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(1, 2, 3, 4);
        glClearColor(0.0, 0.0, 1.0, 0.5);
        glClearDepthf(0.5);
        glClearStencil(3);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.flushes(), 1);
    let d = one(&gl).draw;
    assert!(d.do_clear);
    assert_eq!(d.clear_rgba, [0.0, 0.0, 1.0, 0.5]);
    assert!(d.do_clear_depth && d.do_clear_stencil);
    assert_eq!((d.clear_depth, d.clear_stencil), (0.5, 3));
    assert_eq!(d.index_count, 0, "clear-only kick: no geometry");
    assert_eq!(d.prim, GLES_PRIM_TRIANGLES);
    assert!(d.vs.is_null() && d.fs.is_null());
    assert_eq!(d.num_attribs, 0);
    assert!(d.color_write);
    assert!(d.flip_y);
    assert_eq!(d.viewport, [1, 2, 3, 4]);
    assert_eq!(d.target_gpu, gl.ctx().default_surface.gpu);
    assert_eq!((d.target_w, d.target_h), (32, 16));
    assert!(d.ds_persist);
}

#[test]
fn flushed_clear_is_not_repeated_by_a_second_flush_or_the_next_draw() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(gl.draws().len(), 1);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    assert!(gl.draws().is_empty(), "nothing pending any more");
    let d = draw_tri(&gl);
    assert!(!d.draw.do_clear && !d.draw.do_clear_depth);
}

#[test]
fn flush_without_a_pending_clear_draws_nothing() {
    let gl = Gl::new(16, 16);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    assert!(gl.draws().is_empty());
    assert_eq!(gl.flushes(), 1);
}

#[test]
fn finish_emits_the_pending_clear_then_flushes_and_waits() {
    let gl = Gl::new(16, 16);
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    let d = one(&gl).draw;
    assert!(d.do_clear);
    assert_eq!(d.index_count, 0);
    assert_eq!((gl.flushes(), gl.finishes()), (1, 1));
}

#[test]
fn a_depth_only_clear_with_nothing_behind_it_is_carried_out_by_the_flush() {
    /* upstream 3864915: `glClear(GL_DEPTH_BUFFER_BIT); glFinish();` is a
     * complete request. Gating the flush on the colour clear left it
     * pending, to be applied to whatever draw came next however much
     * later -- or never. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glClearDepthf(0.5);
        glClear(GL_DEPTH_BUFFER_BIT);
        glFlush();
    }
    let d = one(&gl).draw;
    assert!(d.do_clear_depth);
    assert_eq!(d.clear_depth, 0.5);
    assert_eq!(d.index_count, 0, "a clear-only kick, no geometry");
    /* and it leaves the colour buffer alone */
    assert!(!d.do_clear);
    assert!(!d.color_write);
    assert_eq!(d.color_mask, 0x0);
    /* the next draw does not clear depth again */
    assert!(!draw_tri(&gl).draw.do_clear_depth);
}

#[test]
fn a_clear_only_kick_carries_the_depth_range() {
    /* upstream ea4d2f1: a backend that clears with a quad puts it through
     * the viewport transform, and a zeroed range is a range of no width,
     * not the default. The Vivante backend derived scale_z = far - near =
     * 0 from it and wrote depth 0 whatever value the clear asked for. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    // SAFETY: plain GL calls.
    unsafe {
        glDepthRangef(0.25, 0.75);
        glClearDepthf(0.5);
        glClear(GL_DEPTH_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(one(&gl).draw.depth_range, [0.25, 0.75]);
}

#[test]
fn c_entry_point_flushes_the_pending_clear() {
    let gl = Gl::new(16, 16);
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        gl_flush_pending_clear();
    }
    assert!(one(&gl).draw.do_clear);
    assert_eq!(gl.flushes(), 0, "the clear is recorded, not submitted");
}

#[test]
fn flushing_a_clear_of_an_incomplete_framebuffer_is_an_error_and_drops_it() {
    let gl = Gl::new(16, 16);
    let mut fbo: GLuint = 0;
    // SAFETY: valid out pointer, plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo); /* no attachments */
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert!(gl.draws().is_empty());
    assert!(!pending_clear().color, "the clear is dropped, not retried for ever");
}

#[test]
fn clear_only_draw_targets_the_bound_fbo() {
    let gl = Gl::new(16, 16);
    let (_fbo, tex) = fbo_8x8();
    // SAFETY: plain GL calls.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    let d = one(&gl).draw;
    assert_eq!(d.target_gpu, gl.ctx().objs().textures[tex as usize].mem.gpu);
    assert_eq!((d.target_w, d.target_h), (8, 8));
    assert!(!d.flip_y);
    assert_eq!(d.target_format, GLES_SURF_RGBA8888);
    assert_eq!(d.samples, 1);
    assert!(!d.ds_persist);
}

#[test]
fn a_scissored_stencil_only_clear_carries_the_whole_box() {
    /* dEQP's fbo.render.recreate_* and .shared_colorbuffer clear the
     * stencil inside a box and then draw with GL_EQUAL against it, so the
     * box has to reach the backend whole. A colour clear of the same box
     * is gl_test case 58; this is the stencil-only one, which has no
     * colour write to carry the rectangle. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (_fbo, _tex) = fbo_8x8();
    let ds = renderbuffer_8x8(GL_DEPTH24_STENCIL8);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
        glEnable(GL_SCISSOR_TEST);
        glScissor(2, 3, 4, 5);
        glClearStencil(1);
        glClear(GL_STENCIL_BUFFER_BIT);
        glFlush();
    }
    let d = one(&gl).draw;
    assert!(d.clear_quad, "a scissored clear is a quad, not the background object");
    assert!(d.do_clear_stencil && !d.do_clear && !d.do_clear_depth);
    assert_eq!(d.clear_stencil, 1);
    assert!(d.scissor);
    assert_eq!(d.scissor_rect, [2, 3, 4, 5], "x and y, width and height");
    assert!(!d.color_write, "a stencil-only clear writes no colour");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn a_framebuffer_without_depth_or_stencil_does_not_test_or_clear_them() {
    /* ES 2.0 4.1.4 / 4.1.6: with no stencil buffer the stencil test
     * always passes and nothing is written; with no depth buffer the
     * depth test always passes. The backend keeps a depth/stencil buffer
     * for the target regardless, so an FBO with neither attached must be
     * told, or GL_DEPTH_TEST would test against a buffer GL says is not
     * there -- which is what dEQP's fbo.render.stencil counts on when its
     * configuration has a stencil buffer and no depth one. */
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (_fbo, _tex) = fbo_8x8(); /* colour only */
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, 1, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_INCR);
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
    let d = draw_tri(&gl).draw;
    assert!(!d.depth_test, "no depth attachment: the depth test always passes");
    assert!(!d.depth_write);
    assert!(!d.stencil, "no stencil attachment: the stencil test always passes");
    assert_eq!(d.stencil_write_mask, 0);
    assert_eq!(d.stencil_back_write_mask, 0);
    assert!(!d.do_clear_depth, "a buffer that is not there is not cleared");
    assert!(!d.do_clear_stencil);

    /* attach both and the state comes back */
    let ds = renderbuffer_8x8(GL_DEPTH24_STENCIL8);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
    }
    let d = draw_tri(&gl).draw;
    assert!(d.depth_test && d.stencil);
    assert_eq!(d.stencil_write_mask, 0xff);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn a_clear_into_a_target_with_no_alpha_writes_one() {
    /* GL_RGB565 has no alpha and GL_RGB5_A1 has one bit, so the clear
     * colour the backend gets is what the format can hold -- not the
     * application's 0.3, which dEQP's reference would never produce. */
    for (format, alpha, want) in
        [(GL_RGB565, 0.3f32, 1.0f32), (GL_RGB5_A1, 0.3, 0.0), (GL_RGB5_A1, 0.7, 1.0), (GL_RGBA8, 0.3, 0.3)]
    {
        let gl = Gl::new(16, 16);
        let mut fbo: GLuint = 0;
        let rb = renderbuffer_8x8(format);
        // SAFETY: valid out pointer, plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glClearColor(0.25, 0.5, 0.75, alpha);
            glClear(GL_COLOR_BUFFER_BIT);
            glFlush();
        }
        let d = one(&gl).draw;
        assert!(d.do_clear);
        assert_eq!(d.clear_rgba[3], want, "0x{format:x} with alpha {alpha}");
        assert_eq!(&d.clear_rgba[..3], &[0.25, 0.5, 0.75], "the colour channels are left alone");
    }
}

#[test]
fn clear_applies_to_the_framebuffer_bound_at_glclear_time() {
    let gl = Gl::new(16, 16);
    basic(&gl);
    let (fbo, _tex) = fbo_8x8();
    let surface = gl.ctx().default_surface.gpu;
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT); /* clears the window surface ... */
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glDrawArrays(GL_TRIANGLES, 0, 3); /* ... not the FBO this draw renders to */
    }
    let draws = gl.draws();
    let fbo_draw = draws.iter().find(|d| d.draw.index_count == 3).expect("the FBO draw");
    assert!(!fbo_draw.draw.do_clear, "the FBO was never cleared by the application");
    /* a full clear waits on the window while the FBO is bound
     * (park_pending_clear) and goes out when nothing follows it */
    assert!(!draws.iter().any(|d| d.draw.do_clear), "the window's full clear is not emitted at the bind");
    // SAFETY: plain GL call.
    unsafe { glFlush() };
    assert!(
        gl.draws().iter().any(|d| d.draw.do_clear && d.draw.target_gpu == surface),
        "the clear must reach the window surface"
    );
}
