// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attachments.

use super::*;

#[test]
fn framebuffer_texture_2d_records_the_attachment() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let a = gl.ctx().framebuffers[fb as usize].color;
    assert_eq!((a.type_, a.name, a.level), (GL_TEXTURE, tex, 0));
}

#[test]
fn framebuffer_texture_2d_on_the_default_framebuffer_is_invalid_operation() {
    let gl = TestGl::new(8, 8);
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn framebuffer_texture_2d_invalid_enums() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_RENDERBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        let past = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
        glFramebufferTexture2D(GL_FRAMEBUFFER, past, GL_TEXTURE_2D, tex, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "attachment past the cap");
        /* the cube map target itself is not a face */
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP, tex, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "textarget");
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D_ARRAY, tex, 0);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "textarget");
    }
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
}

#[test]
fn framebuffer_texture_2d_unknown_texture_is_invalid_operation() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, 42);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
}

#[test]
fn framebuffer_texture_2d_level_outside_the_mip_range_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, CAP_MIP_LEVELS as GLint);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
}

#[test]
fn framebuffer_texture_2d_name_zero_detaches() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: plain GL call; the level is ignored when detaching.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, 0, 5) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let a = gl.ctx().framebuffers[fb as usize].color;
    assert_eq!((a.type_, a.name), (GL_NONE, 0));
}

#[test]
fn framebuffer_renderbuffer_records_the_attachment_per_point() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let color = rb_with_storage(GL_RGBA4, 4, 4);
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    let stencil = rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, color);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    attach_rb(GL_STENCIL_ATTACHMENT, stencil);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.color.type_, f.color.name), (GL_RENDERBUFFER, color));
    assert_eq!((f.depth.type_, f.depth.name), (GL_RENDERBUFFER, depth));
    assert_eq!((f.stencil.type_, f.stencil.name), (GL_RENDERBUFFER, stencil));
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn framebuffer_renderbuffer_depth_stencil_point_sets_depth_and_stencil() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let ds = rb_with_storage(GL_DEPTH24_STENCIL8, 4, 4);
    attach_rb(GL_DEPTH_STENCIL_ATTACHMENT, ds);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.depth.type_, f.depth.name), (GL_RENDERBUFFER, ds));
    assert_eq!((f.stencil.type_, f.stencil.name), (GL_RENDERBUFFER, ds));
    attach_rb(GL_DEPTH_STENCIL_ATTACHMENT, 0);
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.depth.type_, f.stencil.type_), (GL_NONE, GL_NONE));
}

#[test]
fn framebuffer_renderbuffer_errors() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "the default framebuffer has no attachment points");

    let fb = bound_fb();
    // SAFETY: plain GL calls.
    unsafe {
        glFramebufferRenderbuffer(GL_TEXTURE_2D, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, rb);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "renderbuffertarget");
        let past = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, past, GL_RENDERBUFFER, rb);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "attachment past the cap");
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb + 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "not a renderbuffer");
    }
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
}
