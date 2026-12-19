// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! read-back and the cache.

use super::*;

#[test]
fn read_pixels_invalidates_the_whole_target_after_the_kicks_completed() {
    let gl = TestGl::new(4, 3);
    let gpu = gl.ctx().default_surface.gpu;
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    fill_rgba(&gl.ctx().default_surface, 4, 4, 3);
    let out = read(1, 1, 2, 1);
    assert_eq!(gl.cache_ops(), [CacheOp::Invd { gpu, off: 0, len: 4 * 3 * 4 }]);
    assert!(!gl.kick_pending(1), "the clear kick completed before the read");
    assert_eq!(out, [px(1, 1), px(2, 1)].concat());
    /* the mock would have reported an invalidate of a target a kick still renders */
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn read_pixels_of_an_fbo_invalidates_the_attachment_at_its_pitch() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(5, 3);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let m = gl.ctx().objs().textures[tex as usize].mem;
    fill_rgba(&m, 6, 5, 3);
    gl.cache_ops(); /* the clear of the texture's fresh storage */
    read(0, 0, 1, 1);
    assert_eq!(gl.cache_ops(), [CacheOp::Invd { gpu: m.gpu, off: 0, len: 6 * 3 * 4 }]);
}

#[test]
fn read_pixels_without_a_cpu_view_reads_through_gpu_read() {
    let gl = TestGl::new(8, 8);
    gl.set_cpu_mapping(false);
    bound_fb();
    let tex = tex_with_storage(5, 3);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let m = gl.ctx().objs().textures[tex as usize].mem;
    assert!(m.cpu.is_null());
    fill_rgba(&m, 6, 5, 3);
    let out = read(-1, 1, 7, 2); /* clipped on both sides */
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = [SENTINEL; 4];
    assert_eq!(&out[..28], [s, px(0, 1), px(1, 1), px(2, 1), px(3, 1), px(4, 1), s].concat());
    assert_eq!(&out[28..], [s, px(0, 2), px(1, 2), px(2, 2), px(3, 2), px(4, 2), s].concat());
    assert!(gl.cache_ops().is_empty());
}

#[test]
fn read_pixels_starts_each_row_at_the_pack_alignment() {
    /* `dEQP-GLES2.functional.read_pixels.{rgba_ubyte_align_8,choose_align_8}`
     * from the 8b5428a sweep. GL_PACK_ALIGNMENT rounds the distance
     * between rows up (ES 2.0 4.3.1); the pixels themselves are never
     * padded. With RGBA/UNSIGNED_BYTE a row of w pixels is 4w bytes,
     * already a multiple of 1, 2 and 4 -- so alignment 8 with an ODD
     * width is the only combination that pads anything, which is why
     * those two cases fail alone and the align_1/2/4 ones pass. */
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 4, 3, 2);

    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_PACK_ALIGNMENT, 8) };
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* 3 RGBA pixels is 12 bytes, so each row occupies 16. */
    let mut out = std::vec![SENTINEL; 2 * 16];
    // SAFETY: two rows at the 16-byte stride.
    unsafe { glReadPixels(0, 0, 3, 2, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);

    for (j, row) in out.chunks(16).enumerate() {
        assert_eq!(&row[..12], [px(0, j), px(1, j), px(2, j)].concat(), "row {j}");
        assert_eq!(&row[12..], [SENTINEL; 4], "row {j}'s padding belongs to the caller");
    }

    /* and the default, 4, is still tight: no gap, nothing skipped */
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_PACK_ALIGNMENT, 4) };
    let tight = read(0, 0, 3, 2);
    assert_eq!(tight.len(), 24);
    assert_eq!(&tight[..12], [px(0, 0), px(1, 0), px(2, 0)].concat());
    assert_eq!(&tight[12..], [px(0, 1), px(1, 1), px(2, 1)].concat());
}

/// ES 3.0 4.4.1: glReadPixels reads the READ framebuffer while the DRAW
/// one is another; the read framebuffer's attachments and status answer
/// through GL_READ_FRAMEBUFFER, and glReadBuffer(GL_NONE) is recorded
/// per framebuffer. dEQP-GLES3 state_query.integers.framebuffer_binding /
/// read_buffer read one binding and a fixed read buffer until 2026-09-24.
#[cfg(not(feature = "report-es2"))]
#[test]
fn the_read_framebuffer_is_its_own_binding() {
    let gl = TestGl::new(8, 8);
    let src = bound_fb();
    let tex = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 4, 3, 2);
    let dst = bound_fb(); /* the draw framebuffer now, empty */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src);
        assert_eq!(glCheckFramebufferStatus(GL_READ_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_ne!(glCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(read(0, 0, 3, 1), [px(0, 0), px(1, 0), px(2, 0)].concat(), "read from the read framebuffer");
    assert_eq!(gl.ctx().bound_framebuffer, dst, "the draw binding is where it was");
    let mut v: GLint = -1;
    // SAFETY: one writable GLint.
    unsafe {
        glGetFramebufferAttachmentParameteriv(
            GL_READ_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,
            &mut v,
        );
        glReadBuffer(GL_NONE);
    }
    assert_eq!((gl.error(), v), (GL_NO_ERROR, tex as GLint));
    assert!(gl.ctx().framebuffers[src as usize].read_none, "recorded on the read framebuffer");
    read(0, 0, 1, 1);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "no read buffer to read");
    assert!(!gl.ctx().framebuffers[dst as usize].read_none);
}

/// glReadBuffer(GL_COLOR_ATTACHMENTn) makes glReadPixels read attachment
/// n (gl_test 106 mrt3 read attachment 0 for every n: the call was
/// refused), and the ES 3.0 4.3.1 errors hold (dEQP-GLES3
/// negative_api.buffer.read_buffer).
#[test]
fn read_buffer_selects_the_attachment_read() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let n = context::max_color_attachments() as GLenum - 1;
    let first = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, first);
    let last = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0 + n, last);
    fill_rgba(&gl.ctx().objs_ref().textures[last as usize].mem, 4, 3, 2);
    // SAFETY: plain GL calls.
    unsafe { glReadBuffer(GL_COLOR_ATTACHMENT0 + n) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(read(0, 0, 3, 1), [px(0, 0), px(1, 0), px(2, 0)].concat(), "attachment n's pixels");
    assert_eq!(gl.ctx().framebuffers[gl.ctx().bound_framebuffer as usize].color.name, first, "put back");
    // SAFETY: plain GL calls.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "past GL_MAX_COLOR_ATTACHMENTS");
        glReadBuffer(GL_BACK);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "GL_BACK on an object");
        glReadBuffer(GL_DEPTH_ATTACHMENT);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "an attachment on the window");
    }
}

/// ES 3.0 4.3.2: GL_PACK_ROW_LENGTH spaces the rows and the skips move
/// the first pixel written; both were read back as 0 and ignored until
/// 2026-09-24.
#[test]
#[cfg(not(feature = "report-es2"))]
fn read_pixels_honours_the_pack_row_length_and_skips() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 4, 3, 2);
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_PACK_ROW_LENGTH, 5);
        glPixelStorei(GL_PACK_SKIP_ROWS, 1);
        glPixelStorei(GL_PACK_SKIP_PIXELS, 2);
    }
    /* rows 5 pixels (20 bytes) apart, the first written at row 1, pixel 2 */
    let mut out = std::vec![SENTINEL; 3 * 20];
    // SAFETY: the skips and two rows of 3 fit in three rows of 5 pixels.
    unsafe { glReadPixels(0, 0, 3, 2, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(&out[..28], [SENTINEL; 28], "the skipped row and pixels are the caller's");
    assert_eq!(&out[28..40], [px(0, 0), px(1, 0), px(2, 0)].concat());
    assert_eq!(&out[48..60], [px(0, 1), px(1, 1), px(2, 1)].concat());
}

#[test]
fn a_gl_to_gl_copy_ignores_the_pack_alignment() {
    /* The pack state describes transfers into the application's memory.
     * glCopyTexSubImage2D reads the framebuffer through the same helper
     * but into a buffer of ours, so it passes 1: an alignment left set by
     * the application must not shift the texels it writes. */
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_PACK_ALIGNMENT, 8) };
    bound_fb();
    let src = tex_with_storage(3, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, src);
    fill_rgba(&gl.ctx().objs_ref().textures[src as usize].mem, 4, 3, 2);

    let dst = tex_with_storage(3, 2);
    // SAFETY: plain GL calls; the destination level exists at 3x2.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, dst);
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 3, 2);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let m = gl.ctx().objs().textures[dst as usize].mem;
    let got = gl.gpu_bytes(m.gpu, 4 * 2 * 4);
    for j in 0..2 {
        let row = &got[j * 16..j * 16 + 12];
        assert_eq!(row, [px(0, j), px(1, j), px(2, j)].concat(), "row {j} lands at the texture pitch");
    }
}

#[test]
fn read_pixels_of_an_rgb565_window_without_a_cpu_view() {
    let gl = TestGl::new(8, 8);
    gl.set_cpu_mapping(false);
    let s = SurfaceCtx::new(&gl, 2, 1, GLES_SURF_RGB565, 2 * 2);
    s.render(0, &[0x1F, 0x00, 0x00, 0xF8]); /* blue, red */
    let out = read(0, 0, 2, 1);
    assert_eq!(out, [[0, 0, 255, 255], [255, 0, 0, 255]].concat());
}

#[test]
fn a_failing_read_back_is_reported() {
    let gl = TestGl::new(8, 8);
    gl.set_cpu_mapping(false);
    bound_fb();
    let tex = tex_with_storage(2, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    fill_rgba(&gl.ctx().objs_ref().textures[tex as usize].mem, 2, 2, 2);
    gl.fail_gpu_read_in(1);
    read(0, 0, 2, 2);
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}

#[test]
fn a_draw_into_an_fbo_texture_uploaded_just_before_sees_the_upload() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(2, 2);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let texels = [9u8; 16];
    // SAFETY: plain GL calls; `texels` holds the 2x2 image.
    unsafe {
        crate::gl::texture::glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            0,
            2,
            2,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr() as *const c_void,
        );
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
    }
    /* the kick loads the target: the mock checked the upload was flushed */
    assert_eq!(gl.draws().len(), 1);
    assert_eq!(gl.gpu_bytes(gl.ctx().objs().textures[tex as usize].mem.gpu, 16), [9; 16]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
