// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure helpers.

use super::*;

#[test]
fn attachment_points_accepted_are_the_three_colours_depth_stencil_and_depth_stencil() {
    /* upstream e471a73: a G-buffer pass writes attachments 0..2 */
    for a in [
        GL_COLOR_ATTACHMENT0,
        GL_COLOR_ATTACHMENT1,
        GL_COLOR_ATTACHMENT2,
        GL_DEPTH_ATTACHMENT,
        GL_STENCIL_ATTACHMENT,
        GL_DEPTH_STENCIL_ATTACHMENT,
    ] {
        assert!(is_attachment_point(a), "0x{a:x}");
    }
    /* the first point past what this build's back end draws (3) */
    let past = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
    for a in [past, GL_NONE, GL_TEXTURE, GL_FRAMEBUFFER, GL_DEPTH_STENCIL] {
        assert!(!is_attachment_point(a), "0x{a:x}");
    }
}

#[test]
fn framebuffer_targets_are_the_three_es3_binding_points() {
    assert!(is_fb_target(GL_FRAMEBUFFER) && is_fb_target(GL_DRAW_FRAMEBUFFER) && is_fb_target(GL_READ_FRAMEBUFFER));
    assert!(!is_fb_target(GL_RENDERBUFFER) && !is_fb_target(0) && !is_fb_target(GL_TEXTURE_2D));
}

#[test]
fn set_attachment_depth_stencil_sets_both_points_and_name_zero_clears() {
    let mut fb = FRAMEBUFFER_ZERO;
    set_attachment(&mut fb, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 3, 0, 0);
    assert_eq!((fb.depth.type_, fb.depth.name), (GL_RENDERBUFFER, 3));
    assert_eq!((fb.stencil.type_, fb.stencil.name), (GL_RENDERBUFFER, 3));
    assert_eq!(fb.color.type_, GL_NONE);

    set_attachment(&mut fb, GL_COLOR_ATTACHMENT0, GL_TEXTURE, 7, 0, 0);
    assert_eq!((fb.color.type_, fb.color.name, fb.color.level), (GL_TEXTURE, 7, 0));

    /* name 0 detaches whatever type is passed */
    set_attachment(&mut fb, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, 0, 0, 0);
    assert_eq!((fb.depth.type_, fb.depth.name), (GL_NONE, 0));
    assert_eq!((fb.stencil.type_, fb.stencil.name), (GL_NONE, 0));
    assert_eq!(fb.color.name, 7, "the colour point is untouched");

    /* an unknown point changes nothing */
    set_attachment(&mut fb, GL_COLOR_ATTACHMENT1, GL_TEXTURE, 9, 0, 0);
    assert_eq!(fb.color.name, 7);
}

#[test]
fn format_classes_colour_depth_stencil() {
    for f in [GL_RGBA4, GL_RGB5_A1, GL_RGB565, GL_RGBA8, GL_RGB8, GL_SRGB8_ALPHA8, GL_R8, GL_RG8, GL_RGBA16F] {
        assert!(is_color_format(f) && !is_depth_format(f) && !is_stencil_format(f), "0x{f:x}");
    }
    for f in [GL_DEPTH_COMPONENT16, GL_DEPTH_COMPONENT24, GL_DEPTH_COMPONENT32F] {
        assert!(is_depth_format(f) && !is_color_format(f) && !is_stencil_format(f), "0x{f:x}");
    }
    assert!(is_stencil_format(GL_STENCIL_INDEX8) && !is_depth_format(GL_STENCIL_INDEX8));
    /* the packed formats are both */
    for f in [GL_DEPTH24_STENCIL8, GL_DEPTH32F_STENCIL8] {
        assert!(is_depth_format(f) && is_stencil_format(f) && !is_color_format(f), "0x{f:x}");
    }
    /* unsized / unrelated enums are none of them */
    for f in [GL_DEPTH_COMPONENT, GL_DEPTH_STENCIL, GL_LUMINANCE, 0] {
        assert!(!is_color_format(f) && !is_depth_format(f) && !is_stencil_format(f), "0x{f:x}");
    }
}
