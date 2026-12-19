// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! framebuffer objects: gen / bind / delete / is.

use super::*;

#[test]
fn gen_framebuffers_returns_distinct_nonzero_names() {
    let gl = TestGl::new(8, 8);
    let mut names = [0 as GLuint; 3];
    // SAFETY: room for three names.
    unsafe { glGenFramebuffers(3, names.as_mut_ptr()) };
    assert!(names.iter().all(|&n| n != 0));
    assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn gen_framebuffers_negative_count_is_invalid_value() {
    let gl = TestGl::new(8, 8);
    let mut n: GLuint = 99;
    // SAFETY: a negative count writes nothing.
    unsafe { glGenFramebuffers(-1, &mut n) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(n, 99);
}

#[test]
fn gen_framebuffers_null_and_zero_count_are_no_ops() {
    let gl = TestGl::new(8, 8);
    let mut n: GLuint = 99;
    // SAFETY: null is tolerated; a zero count writes nothing.
    unsafe {
        glGenFramebuffers(2, core::ptr::null_mut());
        glGenFramebuffers(0, &mut n);
    }
    assert_eq!(n, 99);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(gl.ctx().framebuffers.iter().all(|f| !f.used));
}

#[test]
fn gen_framebuffers_past_the_table_returns_zero_names() {
    /* the table holds MAX_FRAMEBUFFERS - 1 objects (name 0 is the window);
     * names that do not fit come back as 0 */
    let gl = TestGl::new(8, 8);
    let mut names = [77 as GLuint; MAX_FRAMEBUFFERS + 3];
    // SAFETY: room for every name asked for.
    unsafe { glGenFramebuffers(names.len() as GLsizei, names.as_mut_ptr()) };
    assert!(names[..MAX_FRAMEBUFFERS - 1].iter().all(|&n| n != 0 && (n as usize) < MAX_FRAMEBUFFERS));
    assert!(names[MAX_FRAMEBUFFERS - 1..].iter().all(|&n| n == 0));
    /* an exhausted pool says so: a client that took 0 for a name would
     * bind the default framebuffer instead (upstream 7219228) */
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
}

#[test]
fn deleted_framebuffer_name_is_reused_and_comes_back_empty() {
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    // SAFETY: one valid name.
    unsafe { glDeleteFramebuffers(1, &fb) };
    assert_eq!(gen_fb(), fb, "the lowest free name is handed out again");
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn attaching_a_generated_but_unbound_name_is_invalid_operation() {
    /* dEQP fbo.api.attach_names. A name glGen* handed out is not an
     * object until it has been bound (ES 2.0 2.1), and attaching one is
     * GL_INVALID_OPERATION (4.4.3), not a silent attachment of nothing. */
    let gl = TestGl::new(8, 8);
    let _fb = bound_fb();
    let tex = gen_tex();
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        assert_eq!(glIsTexture(tex), GL_FALSE_B);
        assert_eq!(glIsRenderbuffer(rb), GL_FALSE_B);

        attach_tex(GL_COLOR_ATTACHMENT0, tex);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_NEGATIVE_X, tex, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        attach_rb(GL_COLOR_ATTACHMENT0, rb);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    // nothing was attached
    let fb = gl.ctx().bound_framebuffer;
    assert_eq!(gl.ctx().framebuffers[fb as usize].color.type_, GL_NONE);
}

#[test]
fn deleting_an_object_leaves_a_not_bound_framebuffer_attached() {
    /* dEQP fbo.api.delete_{tex_2d,tex_cube,rbo}_attached_to_not_bound_fbo.
     * ES 2.0 3.7.13 / 4.4.3: the attachment is broken in the framebuffer
     * that is bound, and in no other. The query still answers with the
     * deleted name, and fbo.render.recreate_*.no_rebind_* renders through
     * the surviving attachment after re-creating the object. */
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let tex = tex_with_storage(4, 4);
    let rb = rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    attach_tex(GL_COLOR_ATTACHMENT0, tex);
    attach_rb(GL_STENCIL_ATTACHMENT, rb);

    // SAFETY: plain GL calls, one valid name each.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteTextures(1, &tex);
        glDeleteRenderbuffers(1, &rb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_TEXTURE as GLint);
    assert_eq!(attachment_param(GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), tex as GLint);
    assert_eq!(
        attachment_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE),
        GL_RENDERBUFFER as GLint
    );
    assert_eq!(attachment_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), rb as GLint);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
