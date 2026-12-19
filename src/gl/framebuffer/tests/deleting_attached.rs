// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! deleting attached objects.

use super::*;

#[test]
fn deleting_an_attached_texture_detaches_it_from_the_bound_framebuffer_only() {
    /* ES 2.0 3.7.13: the attachment is broken where the texture is
     * attached to the framebuffer that is bound, and nowhere else. */
    let gl = TestGl::new(8, 8);
    let tex = tex_with_storage(4, 4);
    let other = tex_with_storage(4, 4);
    let a = bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let b = bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let keep = bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, other);
    // SAFETY: one readable name.
    unsafe { glDeleteTextures(1, &tex) };
    let c = gl.ctx();
    assert_eq!(c.framebuffers[a as usize].color.name, tex, "framebuffer a was not bound: it keeps the name");
    assert_eq!(c.framebuffers[b as usize].color.name, tex, "framebuffer b was not bound either");
    assert_eq!(c.framebuffers[keep as usize].color.name, other, "other textures stay attached");
    assert_eq!(gl.error(), GL_NO_ERROR);

    /* and the bound one does lose it */
    // SAFETY: plain GL calls; `other` is a live name.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, keep);
        glDeleteTextures(1, &other);
    }
    assert_eq!(gl.ctx().framebuffers[keep as usize].color.type_, GL_NONE);
    assert_eq!(gl.ctx().framebuffers[keep as usize].color.name, 0);
}

#[test]
fn deleting_an_attached_renderbuffer_detaches_every_point_it_was_on() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    let ds = rb_with_storage(GL_DEPTH24_STENCIL8, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_STENCIL_ATTACHMENT, ds);
    // SAFETY: one readable name.
    unsafe { glDeleteRenderbuffers(1, &ds) };
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.depth.type_, f.stencil.type_), (GL_NONE, GL_NONE));
    assert_eq!((f.color.type_, f.color.name), (GL_TEXTURE, tex));
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
}

#[test]
fn a_texture_and_a_renderbuffer_of_the_same_name_are_told_apart_on_delete() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    assert_eq!(tex, rb, "both tables hand out name 1 first");
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    // SAFETY: one readable name.
    unsafe { glDeleteRenderbuffers(1, &rb) };
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!(f.depth.type_, GL_NONE);
    assert_eq!((f.color.type_, f.color.name), (GL_TEXTURE, tex));
}

#[test]
fn c_abi_deleted_hooks_detach_on_the_current_context() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    // SAFETY: plain calls on the current context.
    unsafe {
        gl_fb_texture_deleted(tex);
        gl_fb_renderbuffer_deleted(rb);
    }
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.color.type_, f.depth.type_), (GL_NONE, GL_NONE));
}
