// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the backend learns when depth/stencil contents are gone.

use super::*;

/// The id the backend keeps renderbuffer `rb`'s depth/stencil under.
fn rb_ds_id(gl: &TestGl, rb: GLuint) -> u32 {
    context::ds_object_id(gl.ctx().objs().renderbuffers[rb as usize].serial, false)
}

/// A depth renderbuffer's contents are gone when it is freed -- deleted
/// while nothing else holds it -- and not before: held by a framebuffer
/// that is not bound it is an orphan whose image the framebuffer still
/// uses (ES 2.0 4.4.3), and the backend hears of it only when the last
/// framebuffer lets go. `backend::attachment_gone` names it once.
#[test]
fn a_depth_renderbuffer_is_gone_for_the_backend_when_it_is_freed() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    let id = rb_ds_id(&gl, depth);
    gl.gones();
    // SAFETY: plain GL calls with one readable name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(1, &depth);
    }
    assert_eq!(gl.gones(), Vec::<u32>::new(), "an orphan the unbound framebuffer still renders with");
    // SAFETY: as above.
    unsafe { glDeleteFramebuffers(1, &fb) };
    assert_eq!(gl.gones(), [id], "the last holder let go: the contents are gone");
    let lone = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    let lone_id = rb_ds_id(&gl, lone);
    gl.gones();
    // SAFETY: as above.
    unsafe { glDeleteRenderbuffers(1, &lone) };
    assert_eq!(gl.gones(), [lone_id], "deleted and held by nothing: gone at once");
}

/// Specifying a renderbuffer's storage again undefines its contents: the
/// backend is told before the new storage is used, under the object's
/// id (its serial, which the orphan rule and a respecification keep).
#[test]
fn respecifying_a_renderbuffer_tells_the_backend_its_contents_are_gone() {
    let gl = TestGl::new(8, 8);
    let rb = rb_with_storage(GL_DEPTH24_STENCIL8_OES, 4, 4);
    let id = rb_ds_id(&gl, rb);
    gl.gones();
    // SAFETY: plain GL call on the bound renderbuffer.
    unsafe { glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES, 8, 8) };
    assert_eq!(gl.gones(), [id]);
    assert_eq!(rb_ds_id(&gl, rb), id, "the same object, new storage");
}

/// A depth texture's contents are gone for the backend when the texture
/// is freed, under the id with the texture bit (`GlesDraw::depth_id`).
#[test]
fn a_deleted_texture_is_gone_for_the_backend_with_the_texture_bit() {
    let gl = TestGl::new(8, 8);
    let tex = tex_with_storage(4, 4);
    let id = context::ds_object_id(gl.ctx().objs().textures[tex as usize].serial, true);
    assert_ne!(id & 0x4000_0000, 0);
    gl.gones();
    // SAFETY: one readable name.
    unsafe { glDeleteTextures(1, &tex) };
    assert_eq!(gl.gones(), [id]);
}
