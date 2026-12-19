// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the orphan rule: dEQP-GLES2 lifetime.attach.deleted_{input,output}.*.

use super::*;

/// dEQP lifetime.attach.deleted_input.renderbuffer_framebuffer and
/// deleted_output.renderbuffer_framebuffer, as dEQP drives them: a
/// renderbuffer attached to a framebuffer that is then unbound, deleted,
/// a new renderbuffer generated and given storage. The framebuffer must
/// keep rendering into (input) and reading from (output) the deleted
/// renderbuffer's image, not the new object's: the new object gets a
/// name of its own and storage of its own. All four cases failed on the
/// i.MX8MP (2026-09-24): the delete freed the slot, glGen* handed the
/// same name out again and the framebuffer read the new object.
#[test]
fn a_deleted_renderbuffer_held_by_an_unbound_framebuffer_keeps_its_image() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let old_gpu = target_gpu(&gl);
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(1, &rb);
    }
    assert_eq!(unsafe { glIsRenderbuffer(rb) }, GL_FALSE_B, "the name is gone");
    let new_rb = rb_with_storage(GL_RGBA4, 4, 4);
    assert_ne!(new_rb, rb, "the deleted name is not handed out again while a framebuffer holds it");
    assert_eq!(unsafe { glIsRenderbuffer(new_rb) }, GL_TRUE_B);
    let new_gpu = gl.ctx().objs().renderbuffers[new_rb as usize].mem.gpu;
    assert_ne!(new_gpu, old_gpu, "the new object has storage of its own");
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    assert_eq!(attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), rb as GLint);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "the deleted object's image is still there");
    assert_eq!(target_gpu(&gl), old_gpu, "the framebuffer still renders into the deleted object's image");
    /* attaching the deleted name is refused, as any unknown name */
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    /* letting go of it frees the slot: the next glGen* may reuse the name */
    attach_rb(GL_COLOR_ATTACHMENT0, new_rb);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(!gl.ctx().objs().renderbuffers[rb as usize].used, "the orphan is freed with its last attachment");
    assert_eq!(target_gpu(&gl), new_gpu);
}

/// The texture halves of the two dEQP cases above (deleted_input /
/// deleted_output.texture_framebuffer), and the delete of the
/// framebuffer as the other way an orphan is let go of.
#[test]
fn a_deleted_texture_held_by_an_unbound_framebuffer_keeps_its_image() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let old_gpu = target_gpu(&gl);
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteTextures(1, &tex);
    }
    assert_eq!(unsafe { glIsTexture(tex) }, GL_FALSE_B, "the name is gone");
    let new_tex = tex_with_storage(4, 4);
    assert_ne!(new_tex, tex, "the deleted name is not handed out again while a framebuffer holds it");
    let new_gpu = gl.ctx().objs().textures[new_tex as usize].mem.gpu;
    assert_ne!(new_gpu, old_gpu, "the new object has storage of its own");
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fb) };
    assert_eq!(attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), tex as GLint);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "the deleted object's image is still there");
    assert_eq!(target_gpu(&gl), old_gpu, "the framebuffer still renders into the deleted object's image");
    attach_tex(GL_DEPTH_ATTACHMENT, tex);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "the deleted name cannot be attached again");
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(!gl.ctx().objs().textures[tex as usize].used, "the orphan is freed with the framebuffer that held it");
}

/// dEQP-GLES2 lifetime.attach.deleted_{input,output}.texture_framebuffer
/// as dEQP drives them on ES 2.0, where binding needs no glGen*: the
/// deleted texture's NAME is reused for the new object
/// (glsLifetimeTests.cpp replaceName). The framebuffer, unbound at the
/// delete, must keep showing (input) and writing (output) the deleted
/// image, never the new object's. The orphan moves to a free slot and
/// the attachment follows it; detaching it frees that slot.
#[test]
fn a_deleted_texture_whose_name_is_bound_again_stays_the_framebuffers_image() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let old_gpu = target_gpu(&gl);
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteTextures(1, &tex);
        glBindTexture(GL_TEXTURE_2D, tex); /* a new texture under the old name */
        assert_eq!(glIsTexture(tex), GL_TRUE_B);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let new_gpu = gl.ctx().objs().textures[tex as usize].mem.gpu;
    assert_ne!(new_gpu, old_gpu, "a new texture, new storage");
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    assert_eq!(target_gpu(&gl), old_gpu, "the framebuffer shows and writes the deleted image, not the new one");
    let held = attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) as usize;
    assert_ne!(held, tex as usize, "the orphan moved out of the name's slot");
    assert!(gl.ctx().objs().textures[held].orphan && gl.ctx().objs().textures[held].used);
    /* dEQP's detach: the last attachment lets go, the slot is freed */
    attach_tex(GL_COLOR_ATTACHMENT0, 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(!gl.ctx().objs().textures[held].used);
    assert!(gl.ctx().objs().textures[tex as usize].used, "the new object is untouched");
}

/// The renderbuffer halves (lifetime.attach.deleted_{input,output}.
/// renderbuffer_framebuffer), and dEQP-GLES2 fbo.render.
/// recreate_colorbuffer.no_rebind_rbo_rgba4: delete, bind the same name,
/// give it storage, bind the framebuffer without attaching again. The
/// framebuffer stays complete on the kept image; dEQP clears the
/// recreated buffer before it draws, so its picture is the reference's.
/// 62fc61fa detached the name here and the 28 recreate_colorbuffer
/// no_rebind cases failed on the i.MX8MP (7c12d1bd).
#[test]
fn a_deleted_colour_renderbuffer_whose_name_is_bound_again_stays_the_framebuffers_image() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let rb = rb_with_storage(GL_RGBA4, 4, 4);
    attach_rb(GL_COLOR_ATTACHMENT0, rb);
    let old_gpu = target_gpu(&gl);
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(1, &rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        assert_eq!(glIsRenderbuffer(rb), GL_TRUE_B);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA4, 4, 4);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let new_gpu = gl.ctx().objs().renderbuffers[rb as usize].mem.gpu;
    assert_ne!(new_gpu, old_gpu, "a new renderbuffer, new storage");
    assert_eq!(target_gpu(&gl), old_gpu, "the framebuffer writes the deleted image, not the new one");
    assert_eq!(attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_RENDERBUFFER as GLint);
    // SAFETY: plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT) };
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// fbo.render.recreate_colorbuffer.no_rebind_tex2d_rgba_depth_component16
/// and recreate_depthbuffer.no_rebind_*: a texture colour and a depth
/// renderbuffer both recreated under their names; the framebuffer keeps
/// both images, complete. (The depth and stencil no_rebind cases passed
/// on the board even detached: a missing depth or stencil buffer passes
/// their tests like the freshly cleared one would.)
#[test]
fn recreating_colour_and_depth_under_their_names_keeps_the_framebuffer_complete() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    let depth = rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    attach_rb(GL_DEPTH_ATTACHMENT, depth);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let old_gpu = target_gpu(&gl);
    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteTextures(1, &tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glDeleteRenderbuffers(1, &depth);
        glBindRenderbuffer(GL_RENDERBUFFER, depth);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, 4, 4);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "both kept images");
    assert_eq!(target_gpu(&gl), old_gpu);
    assert_eq!(attachment_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_RENDERBUFFER as GLint);
    let held = attachment_param(GL_DEPTH_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME) as usize;
    assert!(gl.ctx().objs().renderbuffers[held].orphan, "the deleted depth buffer, moved");
    assert!(!gl.ctx().objs().renderbuffers[depth as usize].orphan, "the new object under the name");
    // SAFETY: plain GL call.
    unsafe { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* deleting the framebuffer lets both orphans go */
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    assert!(!gl.ctx().objs().renderbuffers[held].used);
}

#[test]
fn is_framebuffer_false_until_first_bound() {
    /* GL ES 2.0 4.4.1 / glIsFramebuffer: a name returned by
     * glGenFramebuffers but not yet bound is not a framebuffer object. */
    let _gl = TestGl::new(8, 8);
    let fb = gen_fb();
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsFramebuffer(fb), GL_FALSE_B);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        assert_eq!(glIsFramebuffer(fb), GL_TRUE_B);
    }
}

#[test]
fn is_framebuffer_for_bound_deleted_zero_and_out_of_range_names() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsFramebuffer(fb), GL_TRUE_B);
        assert_eq!(glIsFramebuffer(0), GL_FALSE_B);
        assert_eq!(glIsFramebuffer(fb + 1), GL_FALSE_B);
        assert_eq!(glIsFramebuffer(MAX_FRAMEBUFFERS as GLuint), GL_FALSE_B);
        assert_eq!(glIsFramebuffer(GLuint::MAX), GL_FALSE_B);
        glDeleteFramebuffers(1, &fb);
        assert_eq!(glIsFramebuffer(fb), GL_FALSE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn bind_framebuffer_records_the_binding_for_every_target() {
    let gl = TestGl::new(8, 8);
    let a = gen_fb();
    let b = gen_fb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, a);
        assert_eq!((gl.ctx().bound_framebuffer, read_framebuffer(gl.ctx())), (a, a));
        /* ES 3.0 4.4.1: the draw and read bindings are separate (they
         * were one binding until 2026-09-24) */
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, b);
        assert_eq!((gl.ctx().bound_framebuffer, read_framebuffer(gl.ctx())), (b, a));
        glBindFramebuffer(GL_READ_FRAMEBUFFER, b);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, a);
        assert_eq!((gl.ctx().bound_framebuffer, read_framebuffer(gl.ctx())), (a, b));
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!((gl.ctx().bound_framebuffer, read_framebuffer(gl.ctx())), (0, 0));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_framebuffer_bad_target_is_invalid_enum_and_keeps_the_binding() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_RENDERBUFFER, 0) };
    assert_eq!(gl.error(), GL_INVALID_ENUM);
    assert_eq!(gl.ctx().bound_framebuffer, fb);
}

#[test]
fn bind_framebuffer_creates_a_name_not_from_gen() {
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsFramebuffer(9), GL_FALSE_B);
        glBindFramebuffer(GL_FRAMEBUFFER, 9);
        assert_eq!(glIsFramebuffer(9), GL_TRUE_B);
    }
    assert_eq!(gl.ctx().bound_framebuffer, 9);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn bind_framebuffer_name_beyond_the_table_is_a_far_name() {
    /* ES 2.0 binds names nobody generated (gl/names.rs) */
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, MAX_FRAMEBUFFERS as GLuint);
        assert_eq!(glIsFramebuffer(MAX_FRAMEBUFFERS as GLuint), GL_TRUE_B);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.ctx().bound_framebuffer, (MAX_FRAMEBUFFERS - 1) as GLuint);
}

#[test]
fn delete_bound_framebuffer_rebinds_the_default() {
    let gl = TestGl::new(8, 8);
    let keep = gen_fb();
    let fb = bound_fb();
    // SAFETY: two readable names.
    unsafe { glDeleteFramebuffers(2, [fb, 0].as_ptr()) };
    assert_eq!(gl.ctx().bound_framebuffer, 0);
    assert!(gl.ctx().framebuffers[keep as usize].used);
    assert_eq!(gl.error(), GL_NO_ERROR, "name 0 and unused names are silently ignored");
}

#[test]
fn delete_unbound_framebuffer_keeps_the_binding() {
    let gl = TestGl::new(8, 8);
    let other = gen_fb();
    let fb = bound_fb();
    // SAFETY: one readable name.
    unsafe { glDeleteFramebuffers(1, &other) };
    assert_eq!(gl.ctx().bound_framebuffer, fb);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn delete_framebuffers_negative_count_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    // SAFETY: a negative count reads nothing.
    unsafe { glDeleteFramebuffers(-1, &fb) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert!(gl.ctx().framebuffers[fb as usize].used);
}

#[test]
fn delete_framebuffers_ignores_stale_and_out_of_range_names() {
    let gl = TestGl::new(8, 8);
    let names = [5 as GLuint, MAX_FRAMEBUFFERS as GLuint, GLuint::MAX];
    // SAFETY: three readable names; null is tolerated.
    unsafe {
        glDeleteFramebuffers(3, names.as_ptr());
        glDeleteFramebuffers(1, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}
