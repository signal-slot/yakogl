// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attachment queries.

use super::*;

#[test]
fn attachment_query_texture_attachment() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_TEXTURE as GLint);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), tex as GLint);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL), 0);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attachment_query_renderbuffer_attachment() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let rb = rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    attach_rb(GL_STENCIL_ATTACHMENT, rb);
    assert_eq!(fb_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_RENDERBUFFER as GLint);
    assert_eq!(fb_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), rb as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* the texture-only pnames are INVALID_ENUM for a renderbuffer */
    assert_eq!(fb_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!(fb_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn attachment_query_empty_point_reports_none_and_rejects_other_pnames() {
    /* An attachment point with nothing attached, where the two versions
     * genuinely differ (dEQP reaches this through
     * negative_api.state.get_framebuffer_attachment_parameteriv, which
     * asks glGetIntegerv(GL_MAJOR_VERSION) first and then expects one
     * answer or the other):
     *
     *   ES 2.0 4.4.5   only OBJECT_TYPE may be asked; the rest is
     *                  INVALID_ENUM.
     *   ES 3.0 6.1.13  OBJECT_NAME answers 0, and any other attachment
     *                  pname is INVALID_OPERATION -- the enum is valid,
     *                  the state is what cannot answer it.
     */
    let gl = TestGl::new(8, 8);
    bound_fb();
    assert_eq!(fb_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_NONE as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* one call, then its error: the first error wins and no further one
     * is recorded until glGetError is called, so reading them out of step
     * would test the previous call's error against this call's value */
    let name = fb_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME);
    if crate::REPORT_ES2 {
        assert_eq!((name, gl.error()), (-1, GL_INVALID_ENUM));
    } else {
        assert_eq!((name, gl.error()), (0, GL_NO_ERROR), "ES 3.0: the name of nothing is 0, not an error");
    }

    let level = fb_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL);
    let want = if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION };
    assert_eq!((level, gl.error()), (-1, want));

    /* not an attachment query at all: INVALID_ENUM under either version */
    assert_eq!(fb_param(GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM);
}

#[test]
fn attachment_query_errors() {
    let gl = TestGl::new(8, 8);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), -1);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "the default framebuffer");

    bound_fb();
    let mut v: GLint = -1;
    // SAFETY: `v` is writable; null params is tolerated.
    unsafe {
        glGetFramebufferAttachmentParameteriv(
            GL_RENDERBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,
            &mut v,
        );
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        glGetFramebufferAttachmentParameteriv(
            GL_FRAMEBUFFER,
            GL_COLOR_ATTACHMENT0,
            GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,
            core::ptr::null_mut(),
        );
        assert_eq!(gl.error(), GL_NO_ERROR, "null params");
    }
    assert_eq!(v, -1);
    /* every point below GL_MAX_COLOR_ATTACHMENTS exists (empty:
     * GL_NONE): ES 3.0, and ES 2.0 with GL_NV_fbo_color_attachments */
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT1, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_NONE as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR, "attachment 1 is a point");
    let past = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
    assert_eq!(fb_param(past, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "attachment");
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER_WIDTH), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "pname");
}

/// ES 3.0 6.1.13's image pnames (dEQP-GLES3 state_query.fbo.*, 12
/// cases that read an error until 2026-09-24): sizes, component type
/// and encoding of the attached image (0 for an image with no storage
/// yet), the layer of an array attachment, and the default
/// framebuffer's GL_BACK / GL_DEPTH / GL_STENCIL.
#[test]
fn attachment_query_answers_the_es3_image_pnames() {
    let gl = TestGl::new(8, 8);
    if crate::REPORT_ES2 {
        return;
    }
    let sizes = |att| {
        [
            GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE,
            GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE,
        ]
        .map(|p| fb_param(att, p))
    };
    assert_eq!(fb_param(GL_BACK, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_FRAMEBUFFER_DEFAULT as GLint);
    assert_eq!(sizes(GL_BACK), [8, 8, 8, 8, 0, 0]);
    assert_eq!(fb_param(GL_DEPTH, GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE), 24);
    assert_eq!(fb_param(GL_BACK, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "the default framebuffer has no object name");
    bound_fb();
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(sizes(GL_COLOR_ATTACHMENT0), [4, 4, 4, 4, 0, 0]);
    let srgb = rb_with_storage(GL_SRGB8_ALPHA8, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, srgb);
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_SRGB as GLint);
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    assert_eq!(sizes(GL_DEPTH_ATTACHMENT), [0, 0, 0, 0, 16, 0]);
    assert_eq!(fb_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING), GL_LINEAR as GLint);
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(sizes(GL_COLOR_ATTACHMENT0), [8, 8, 8, 8, 0, 0]);
    assert_eq!(
        fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE),
        GL_UNSIGNED_NORMALIZED as GLint
    );
    assert_eq!(fb_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER), 0);
    /* an image with no storage yet has 0 bits */
    let empty = gen_rb();
    // SAFETY: plain GL call.
    unsafe { glBindRenderbuffer(GL_RENDERBUFFER, empty) };
    attach_rb(GL_COLOR_ATTACHMENT0, empty);
    assert_eq!(sizes(GL_COLOR_ATTACHMENT0), [0; 6]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn attachment_query_depth_stencil_point() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let ds = rb_with_storage(GL_DEPTH24_STENCIL8, 4, 4);
    attach_rb(GL_DEPTH_STENCIL_ATTACHMENT, ds);
    assert_eq!(fb_param(GL_DEPTH_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), ds as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
