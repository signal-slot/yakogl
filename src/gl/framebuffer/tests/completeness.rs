// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! completeness.

use super::*;

#[test]
fn status_of_the_default_framebuffer_is_complete() {
    let gl = TestGl::new(8, 8);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn status_bad_target_is_invalid_enum_and_returns_zero() {
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_RENDERBUFFER) }, 0);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn status_accepts_the_es3_draw_and_read_targets() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glCheckFramebufferStatus(GL_DRAW_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        assert_eq!(glCheckFramebufferStatus(GL_READ_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn status_without_attachments_is_missing_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT);
}

#[test]
fn status_complete_with_a_texture_colour_attachment() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn status_complete_with_colour_renderbuffer_and_packed_depth_stencil() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let color = rb_with_storage(GL_RGBA8, 6, 3);
    let ds = rb_with_storage(GL_DEPTH24_STENCIL8, 6, 3);
    attach_rb(GL_COLOR_ATTACHMENT0, color);
    attach_rb(GL_DEPTH_STENCIL_ATTACHMENT, ds);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
}

#[test]
fn status_complete_with_separate_depth_and_stencil_renderbuffers() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    let stencil = rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    attach_rb(GL_STENCIL_ATTACHMENT, stencil);
    /* ES 3.0 4.4.4.2: depth and stencil are one image, else unsupported;
     * ES 2.0 allows two where the GPU renders them */
    let want = if crate::REPORT_ES2 && crate::backend::SEPARATE_DEPTH_STENCIL {
        GL_FRAMEBUFFER_COMPLETE
    } else {
        GL_FRAMEBUFFER_UNSUPPORTED
    };
    assert_eq!(status(), want);
}

#[test]
fn status_texture_without_storage_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let mut tex: GLuint = 0;
    // SAFETY: room for one name.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
    }
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_renderbuffer_without_storage_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let rb = gen_rb();
    /* bound, so the object exists; attaching a name that was only
     * generated is GL_INVALID_OPERATION and attaches nothing. */
    // SAFETY: plain GL call.
    unsafe { glBindRenderbuffer(GL_RENDERBUFFER, rb) };
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_zero_sized_colour_renderbuffer_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let rb = rb_with_storage(GL_RGBA4, 0, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_depth_renderbuffer_as_colour_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let rb = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_colour_renderbuffer_as_depth_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_texture_as_depth_is_incomplete_attachment() {
    /* textures are RGBA8888 storage: not depth renderable */
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let color = tex_with_storage(4, 4);
    let depth = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, color);
    attach_tex(GL_DEPTH_ATTACHMENT, depth);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_depth_only_format_as_stencil_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_STENCIL_ATTACHMENT, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_stencil_only_format_as_depth_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

#[test]
fn status_depth_size_mismatch_is_incomplete_dimensions() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 8);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    /* ES 3.0 has no size rule (tests/es3_fbo_fragops.rs, size.distinct) */
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want);
}

#[test]
fn status_stencil_size_mismatch_is_incomplete_dimensions() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_STENCIL_INDEX8, 2, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_STENCIL_ATTACHMENT, rb);
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want);
}

#[test]
fn status_depth_and_stencil_of_different_sizes_without_colour_is_incomplete_dimensions() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    let stencil = rb_with_storage(GL_STENCIL_INDEX8, 8, 8);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    attach_rb(GL_STENCIL_ATTACHMENT, stencil);
    /* ES 3.0 has no size rule, but with no colour 0 two images on depth
     * and stencil are unsupported there */
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_UNSUPPORTED };
    assert_eq!(status(), want);
}

/// The status of a depth-only framebuffer: complete where the backend
/// draws with no colour target (backend::DEPTH_ONLY_TARGETS, the
/// GC7000), unsupported where every kick renders into a colour buffer
/// (ES 2.0 4.4.5 lets an implementation say so). Colour only on an
/// attachment past 0 stays unsupported everywhere.
#[test]
fn status_depth_only_framebuffer_is_complete_where_the_backend_draws_without_colour() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    let want = if crate::backend::DEPTH_ONLY_TARGETS { GL_FRAMEBUFFER_COMPLETE } else { GL_FRAMEBUFFER_UNSUPPORTED };
    assert_eq!(status(), want);
}

#[test]
fn status_follows_the_texture_storage_being_respecified() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    // SAFETY: null pixels only allocate; the texture is still bound.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
    }
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want);
}
