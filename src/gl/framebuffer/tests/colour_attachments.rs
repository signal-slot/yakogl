// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! colour attachments 1.. (ES 2.0.25 4.4.5, ES 3.0.6 4.4.4).

use super::*;

/// Attachment 1 of another size than attachment 0: on the ES 2.0 surface
/// GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS ("All attached images have the
/// same width and height"); ES 3.0 cannot generate that token (4.4.4.2),
/// so there it is complete. Before, attachment 1 was never checked.
#[test]
fn status_colour_attachment_1_of_another_size() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(4, 4));
    attach_tex(GL_COLOR_ATTACHMENT1, tex_with_storage(8, 4));
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want);
}

/// Attachment 1 without a colour-renderable format (a depth
/// renderbuffer): GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, on both surfaces.
#[test]
fn status_colour_attachment_1_with_a_depth_format_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(4, 4));
    attach_rb(GL_COLOR_ATTACHMENT1, rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4));
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

/// Attachment 1 a texture with no image: GL_FRAMEBUFFER_INCOMPLETE_
/// ATTACHMENT ("The width and height of image must be non-zero").
#[test]
fn status_colour_attachment_1_with_no_image_is_incomplete_attachment() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(4, 4));
    let t = gen_tex();
    // SAFETY: a plain GL call.
    unsafe { glBindTexture(GL_TEXTURE_2D, t) };
    attach_tex(GL_COLOR_ATTACHMENT1, t);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

/// Three colour attachments of one size, and a depth renderbuffer of that
/// size: complete.
#[test]
fn status_three_colour_attachments_of_one_size_are_complete() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    for a in [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2] {
        attach_tex(a, tex_with_storage(4, 4));
    }
    attach_rb(GL_DEPTH_ATTACHMENT, rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4));
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
}

/// Attachment 1 alone, attachment 0 empty: an image is attached, so not
/// INCOMPLETE_MISSING_ATTACHMENT (which it read while attachment 1 went
/// unchecked); every render writes attachment 0 here, so UNSUPPORTED, the
/// implementation-dependent restriction ES 2.0 4.4.5 allows. ES 3.0 4.4.4.2
/// asks nothing of attachment 0: complete (dEQP
/// fbo.completeness.attachment_combinations.none_tex_*).
#[test]
fn status_colour_attachment_1_alone_is_unsupported() {
    let _gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT1, tex_with_storage(4, 4));
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_UNSUPPORTED } else { GL_FRAMEBUFFER_COMPLETE };
    assert_eq!(status(), want);
}
