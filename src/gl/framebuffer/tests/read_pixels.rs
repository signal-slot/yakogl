// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glReadPixels.

use super::*;

#[test]
fn read_pixels_swaps_a_target_the_pixel_engine_wrote_as_bgra() {
    /* upstream 9ca8a45: a pixel engine with no RGBA8888 render format
     * writes a GL RGBA8888 target as A8R8G8B8, which is B,G,R,A in
     * memory. Sampling it is corrected by the texture descriptor; the
     * path that hands the bytes to the application is not, and every
     * colour an application read back had red and blue transposed. */
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let plain = read(0, 0, 4, 3);
    gl.backend_like_gc7000();
    let swapped = read(0, 0, 4, 3);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_ne!(plain, swapped);
    for (p, q) in plain.as_chunks::<4>().0.iter().zip(swapped.as_chunks::<4>().0.iter()) {
        /* red and blue transposed, and the alpha the application
         * rendered kept -- upstream forces it to 0xff here, which is
         * right for the X of XRGB8888 and wrong for an RGBA8888 target */
        assert_eq!(*q, [p[2], p[1], p[0], p[3]]);
        assert_ne!(p[3], 0xff, "the fixture's alpha is not opaque");
    }
}

/// A readback after GPU work that did not complete -- the GC7000 driver
/// resets the GPU on a fence timeout and reports -ECANCELED -- hands out
/// nothing: the rows stay as the caller left them, no GL error is made up
/// (ES 2.0/3.0 have none for it), and the loss is counted. It used to
/// read the target the lost kick never drew (color_clear on the i.MX8MP).
#[test]
fn read_pixels_after_lost_gpu_work_writes_no_row_and_counts_it() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let good = read(0, 0, 4, 3);
    assert!(good.iter().any(|b| *b != SENTINEL), "control: a completed readback writes its rows");

    for (what, flush_rc, finish_rc) in [("a wait the reset cancelled", 0, -125), ("a submit that failed", -5, 0)] {
        let before = crate::backend::gpu_work_lost();
        gl.set_flush_result(flush_rc);
        gl.set_finish_result(finish_rc);
        let lost = read(0, 0, 4, 3);
        gl.set_flush_result(0);
        gl.set_finish_result(0);
        assert!(lost.iter().all(|b| *b == SENTINEL), "{what}: no row is written");
        assert_eq!(gl.error(), GL_NO_ERROR, "{what}: no GL error is invented");
        /* sticky and process-wide: other threads may add to it, never take away */
        assert!(crate::backend::gpu_work_lost() > before, "{what}: the loss is counted");
    }
    assert_eq!(read(0, 0, 4, 3), good, "and the next completed readback is whole again");
}

/// dEQP's random-shader and shader-render cases draw, call glFlush, then
/// glReadPixels. The flush submits the job; when it is lost (the Pi 4's
/// MMU faults, 2026-09-25: struct.uniform case #30 passed with its own
/// job faulted), glFlush drops the error, the read's own flush and finish
/// find nothing to do, and the read handed out what the lost job left.
/// The read after such a loss hands out nothing, as one that met the loss
/// itself; the one after it reads again.
#[test]
fn a_loss_an_earlier_glflush_or_glfinish_dropped_withholds_the_next_read() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let good = read(0, 0, 4, 3);
    assert!(good.iter().any(|b| *b != SENTINEL), "control: a completed readback writes its rows");

    type Call = unsafe extern "C" fn();
    for (what, call, flush_rc, finish_rc) in [
        ("glFlush, the submit failed", glFlush as Call, -14, 0),
        ("glFinish, the wait failed", crate::gl::state::glFinish as Call, 0, -14),
    ] {
        gl.set_flush_result(flush_rc);
        gl.set_finish_result(finish_rc);
        // SAFETY: a plain GL call.
        unsafe { call() };
        gl.set_flush_result(0);
        gl.set_finish_result(0);
        assert_eq!(gl.error(), GL_NO_ERROR, "{what}: no GL error is invented");
        let lost = read(0, 0, 4, 3);
        assert!(lost.iter().all(|b| *b == SENTINEL), "{what}: the next read writes no row");
        assert_eq!(read(0, 0, 4, 3), good, "{what}: the read after it is whole again");
    }
}

/// A loss from before a context existed is not that context's: its first
/// read reads.
#[test]
fn a_new_context_does_not_inherit_an_earlier_loss() {
    {
        let gl = TestGl::new(4, 3);
        gl.set_flush_result(-14);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        gl.set_flush_result(0);
    }
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    assert!(read(0, 0, 4, 3).iter().any(|b| *b != SENTINEL), "the first read of a new context reads");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn read_pixels_window_surface_rows_come_back_bottom_up() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let out = read(0, 0, 4, 3);
    assert_eq!(gl.error(), GL_NO_ERROR);
    for j in 0..3 {
        for x in 0..4 {
            /* GL row j (from the bottom) is stored row 2 - j (from the top) */
            assert_eq!(pixel(&out, 4, x, j), px(x, 2 - j), "x {x} row {j}");
        }
    }
}

#[test]
fn read_pixels_fbo_texture_rows_are_not_flipped() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(gl.ctx().objs().textures[tex as usize].level_off[0], 0);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 4, 4, 4);
    let out = read(0, 0, 4, 4);
    assert_eq!(gl.error(), GL_NO_ERROR);
    for j in 0..4 {
        for x in 0..4 {
            assert_eq!(pixel(&out, 4, x, j), px(x, j), "x {x} row {j}");
        }
    }
}

#[test]
fn read_pixels_fbo_renderbuffer() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let rb = rb_with_storage(GL_RGBA8, 2, 2);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    fill_rgba(&gl.ctx().objs_ref().renderbuffers[rb as usize].mem, 2, 2, 2);
    let out = read(0, 0, 2, 2);
    assert_eq!(out, [px(0, 0), px(1, 0), px(0, 1), px(1, 1)].concat());
}

#[test]
fn read_pixels_odd_width_target_uses_the_even_row_pitch() {
    /* a 5-texel-wide target stores its rows 6 texels apart */
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(5, 3);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 6, 5, 3);
    let out = read(0, 0, 5, 3);
    assert_eq!(gl.error(), GL_NO_ERROR);
    for j in 0..3 {
        for x in 0..5 {
            assert_eq!(pixel(&out, 5, x, j), px(x, j), "x {x} row {j}");
        }
    }
    /* the caller's rows are tightly packed: no padding texel shows up */
    assert!(!out.contains(&0xEE));
}

#[test]
/* a BUG test until upstream fixed it (7e76640) */
fn read_pixels_odd_width_default_surface_lies_inside_the_surface() {
    let gl = TestGl::new(5, 3);
    let c = gl.ctx();
    /* what glReadPixels(0, 0, 5, 3) touches: the last texel of the last row at the target's pitch */
    let end = ((c.target_h as usize - 1) * tex_pitch(c.target_w) as usize + c.target_w as usize) * 4;
    assert!(end <= c.default_surface.size, "reads up to byte {end} of {}", c.default_surface.size);
}

#[test]
fn read_pixels_sub_rectangle_of_the_window() {
    let gl = TestGl::new(4, 4);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 4);
    let out = read(1, 1, 2, 2);
    /* GL rows 1 and 2 are stored rows 2 and 1 */
    assert_eq!(out, [px(1, 2), px(2, 2), px(1, 1), px(2, 1)].concat());
}

#[test]
fn read_pixels_clips_left_and_bottom_leaving_outside_pixels_untouched() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let out = read(-1, -1, 3, 3);
    let s = [SENTINEL; 4];
    /* row 0 is below the window; column 0 is left of it */
    assert_eq!(&out[..12], [s, s, s].concat());
    assert_eq!(&out[12..24], [s, px(0, 2), px(1, 2)].concat());
    assert_eq!(&out[24..], [s, px(0, 1), px(1, 1)].concat());
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn read_pixels_clips_right_and_top_leaving_outside_pixels_untouched() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let out = read(2, 1, 4, 3);
    let s = [SENTINEL; 4];
    assert_eq!(&out[..16], [px(2, 1), px(3, 1), s, s].concat());
    assert_eq!(&out[16..32], [px(2, 0), px(3, 0), s, s].concat());
    assert_eq!(&out[32..], [s; 4].concat(), "above the window");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn read_pixels_entirely_outside_touches_nothing() {
    let gl = TestGl::new(4, 3);
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    for (x, y) in [(4, 0), (-2, 0), (0, 3), (0, -2), (GLint::MAX, 0), (0, GLint::MAX)] {
        let out = read(x, y, 2, 2);
        assert!(out.iter().all(|&b| b == SENTINEL), "({x}, {y})");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn read_pixels_clips_against_the_fbo_attachment_not_the_window() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(2, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 2, 2, 2);
    let out = read(1, 1, 3, 3);
    let s = [SENTINEL; 4];
    assert_eq!(&out[..12], [px(1, 1), s, s].concat());
    assert!(out[12..].iter().all(|&b| b == SENTINEL));
}

#[test]
fn read_pixels_rgb565_window_expands_to_rgba8_by_bit_replication() {
    let gl = TestGl::new(8, 8);
    {
        let s = SurfaceCtx::new(&gl, 2, 2, GLES_SURF_RGB565, 2 * 2 * 2);
        /* stored top-down, little-endian R5G6B5:
         *   top:    pure red 0xF800, pure green 0x07E0
         *   bottom: 0x1234 (r5 2, g6 17, b5 20), white 0xFFFF */
        let words: [u16; 4] = [0xF800, 0x07E0, 0x1234, 0xFFFF];
        for (i, w) in words.iter().enumerate() {
            s.render(i * 2, &w.to_le_bytes());
        }
        let out = read(0, 0, 2, 2);
        // SAFETY: plain GL call on the (current) extra context.
        assert_eq!(unsafe { glGetError() }, GL_NO_ERROR);
        /* bottom row first; 2 -> 16, 17 -> 69, 20 -> 165 */
        assert_eq!(&out[..8], [[16, 69, 165, 255], [255, 255, 255, 255]].concat());
        assert_eq!(&out[8..], [[255, 0, 0, 255], [0, 255, 0, 255]].concat());
    }
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn read_pixels_rgb565_window_clipped_read_keeps_outside_pixels() {
    let gl = TestGl::new(8, 8);
    let s = SurfaceCtx::new(&gl, 2, 1, GLES_SURF_RGB565, 2 * 2);
    s.render(0, &[0x1F, 0x00, 0x00, 0xF8]); /* blue, red */
    let out = read(1, 0, 2, 1);
    assert_eq!(out, [[255, 0, 0, 255], [SENTINEL; 4]].concat());
}

#[test]
fn read_pixels_xrgb8888_window_swaps_to_rgba_and_forces_alpha() {
    let gl = TestGl::new(8, 8);
    let s = SurfaceCtx::new(&gl, 2, 2, GLES_SURF_XRGB8888, 2 * 2 * 4);
    /* memory order B,G,R,X; top row then bottom row */
    s.render(0, &[1, 2, 3, 0, 4, 5, 6, 0x55, 7, 8, 9, 0, 10, 11, 12, 0xAA]);
    let out = read(0, 0, 2, 2);
    // SAFETY: plain GL call on the (current) extra context.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR);
    assert_eq!(&out[..8], [[9, 8, 7, 255], [12, 11, 10, 255]].concat(), "the bottom row comes first");
    assert_eq!(&out[8..], [[3, 2, 1, 255], [6, 5, 4, 255]].concat());
}

#[test]
fn read_pixels_fbo_on_an_xrgb_window_context_reads_plain_rgba() {
    /* the window's format only applies to framebuffer 0 */
    let gl = TestGl::new(8, 8);
    let _s = SurfaceCtx::new(&gl, 2, 2, GLES_SURF_XRGB8888, 2 * 2 * 4);
    bound_fb();
    let tex = tex_with_storage(2, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: a by-value read of the current-context pointer; the context is live.
    let mem = unsafe { (*context::gl_ctx).objs().textures[tex as usize].mem };
    fill_rgba(&mem, 2, 2, 2);
    let out = read(0, 0, 2, 2);
    assert_eq!(out, [px(0, 0), px(1, 0), px(0, 1), px(1, 1)].concat());
    // SAFETY: the texture is the extra context's; delete it before that context goes.
    unsafe { glDeleteTextures(1, &tex) };
}

#[test]
fn read_pixels_flushes_and_finishes_before_reading() {
    let gl = TestGl::new(4, 4);
    let out = read(0, 0, 1, 1);
    assert_eq!(out.len(), 4);
    assert_eq!((gl.flushes(), gl.finishes()), (1, 1));
    assert!(gl.draws().is_empty(), "no clear was pending");
}

#[test]
fn read_pixels_emits_a_pending_clear_first() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert!(gl.draws().is_empty(), "the clear waits for a draw");
    read(0, 0, 1, 1);
    let draws = gl.draws();
    assert_eq!(draws.len(), 1);
    let d = &draws[0].draw;
    assert!(d.do_clear);
    assert_eq!(d.clear_rgba, [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(d.index_count, 0, "a clear-only kick");
    assert_eq!(d.target_gpu, gl.ctx().default_surface.gpu);
    assert_eq!((gl.flushes(), gl.finishes()), (1, 1));
    /* the clear is consumed */
    read(0, 0, 1, 1);
    assert!(gl.draws().is_empty());
}

#[test]
fn read_pixels_negative_size_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    let mut out = [SENTINEL; 16];
    // SAFETY: nothing is written on error.
    unsafe {
        glReadPixels(0, 0, -1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glReadPixels(0, 0, 1, -1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert!(out.iter().all(|&b| b == SENTINEL));
    assert_eq!(gl.flushes(), 0);
}

#[test]
fn read_pixels_unknown_format_or_type_is_invalid_enum() {
    let gl = TestGl::new(4, 4);
    let mut out = [SENTINEL; 16];
    // SAFETY: nothing is written on error.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_DEPTH_COMPONENT16, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_TEXTURE_2D, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    assert!(out.iter().all(|&b| b == SENTINEL));
    assert_eq!(gl.flushes(), 0);
}

#[test]
fn read_pixels_unsupported_format_type_pair_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    let mut out = [SENTINEL; 16];
    // SAFETY: nothing is written on error.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_RGB, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_SHORT_5_6_5, out.as_mut_ptr() as *mut c_void);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    assert!(out.iter().all(|&b| b == SENTINEL));
}

#[test]
fn read_pixels_null_or_empty_is_a_no_op_without_a_flush() {
    let gl = TestGl::new(4, 4);
    let mut out = [SENTINEL; 4];
    // SAFETY: null is tolerated; an empty rectangle writes nothing.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null_mut());
        glReadPixels(0, 0, 0, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
        glReadPixels(0, 0, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(out, [SENTINEL; 4]);
    assert_eq!((gl.flushes(), gl.finishes()), (0, 0));
}

#[test]
fn read_pixels_incomplete_framebuffer_is_invalid_framebuffer_operation() {
    let gl = TestGl::new(4, 4);
    bound_fb();
    let out = read(0, 0, 1, 1);
    assert_eq!(gl.error(), GL_INVALID_FRAMEBUFFER_OPERATION);
    assert_eq!(out, [SENTINEL; 4]);
    assert_eq!(gl.flushes(), 0);
}
