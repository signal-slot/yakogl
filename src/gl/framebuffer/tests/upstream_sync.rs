// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the sync to upstream e6c449c.

use super::*;

#[test]
fn colour_attachments_one_and_two_are_their_own_slots() {
    /* upstream e471a73: a G-buffer pass writes three attachments. */
    let gl = TestGl::new(8, 8);
    let fb = bound_fb();
    let (t0, t1, t2) = (tex_with_storage(8, 8), tex_with_storage(8, 8), tex_with_storage(8, 8));

    attach_tex(GL_COLOR_ATTACHMENT0, t0);
    attach_tex(GL_COLOR_ATTACHMENT1, t1);
    attach_tex(GL_COLOR_ATTACHMENT2, t2);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let f = &gl.ctx().framebuffers[fb as usize];
    assert_eq!((f.color.name, f.color_n[0].name, f.color_n[1].name), (t0, t1, t2));
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    /* a new object draws to attachment 0 alone (ES 3.0 4.2.1) */
    assert!(fb_target_n(gl.ctx(), 1).is_none() && fb_target_n(gl.ctx(), 2).is_none());
    let all = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
    // SAFETY: three readable enums.
    unsafe { glDrawBuffers(3, all.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let c = gl.ctx();
    assert_eq!(fb_target_n(c, 1).map(|t| (t.1, t.2, t.3)), Some((8, 8, GLES_SURF_RGBA8888)));
    assert_eq!(fb_target_n(c, 2).map(|t| (t.1, t.2, t.3)), Some((8, 8, GLES_SURF_RGBA8888)));
    assert!(fb_target_n(c, 0).is_none() && fb_target_n(c, 3).is_none());
}

/// The V3D and the GC7000 write every colour attachment a draw names
/// (the V3D's MRT steps 1-3, docs/online-shaderc/v3d-backend.md; the
/// GC7000's 8-RT bank, vivante/backend.rs `mrt_targets`): every draw buffer
/// up to GL_MAX_DRAW_BUFFERS (`backend::DRAW_TARGETS`: 4 on the V3D and the
/// GC7000 in the ES 3.0 report and 3 in their ES 2.0 report) is taken, and
/// one more is past it.
#[cfg(any(feature = "gpu-v3d", feature = "gpu-vivante"))]
#[test]
fn the_v3d_and_the_gc7000_take_every_draw_buffer() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let n = crate::backend::DRAW_TARGETS;
    let atts = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
    for &a in &atts[..n] {
        attach_tex(a, tex_with_storage(8, 8));
    }
    // SAFETY: n readable enums.
    unsafe { glDrawBuffers(n as GLsizei, atts.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR, "{n} draw buffers");
    /* one more: n is checked first, whatever the last names */
    let mut more = [GL_NONE; 5];
    more[..n].copy_from_slice(&atts[..n]);
    // SAFETY: n + 1 readable enums.
    unsafe { glDrawBuffers(n as GLsizei + 1, more.as_ptr()) };
    assert_eq!(gl.error(), GL_INVALID_VALUE, "past GL_MAX_DRAW_BUFFERS = {n}");
}

/// Where more than one output is written (PowerVR); the GC7000 writes one
/// until multiple render targets land, and refuses a second below.
#[cfg(feature = "gpu-powervr")]
#[test]
fn draw_buffers_says_which_attachment_an_output_writes() {
    /* upstream 6a1c6df: output n goes to the attachment glDrawBuffers
     * named for it; GL_NONE drops it. */
    let gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(8, 8));
    attach_tex(GL_COLOR_ATTACHMENT1, tex_with_storage(8, 8));
    let bufs = [GL_COLOR_ATTACHMENT0, GL_NONE];
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(fb_target_n(gl.ctx(), 1).is_none(), "output 1 writes nothing");
    let bufs = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert!(fb_target_n(gl.ctx(), 1).is_some());
    /* buffer i must name attachment i */
    let bufs = [GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT0];
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, bufs.as_ptr()) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn a_depth_texture_may_be_the_depth_attachment() {
    /* upstream 6a1c6df. */
    let gl = TestGl::new(8, 8);
    bound_fb();
    let mut dt: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut dt);
        glBindTexture(GL_TEXTURE_2D, dt);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            DEPTH24_TEX as GLint,
            8,
            8,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(8, 8));
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, dt, 0) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    /* a colour texture is still not a depth attachment */
    // SAFETY: plain GL call.
    unsafe { glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex_with_storage(8, 8), 0) };
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
}

/// The attachment kinds dEQP-GLES2 fbo.completeness.attachment_combinations
/// builds once GL_OES_depth_texture and GL_OES_packed_depth_stencil are
/// claimed (glsFboCompletenessTests.cpp makeDepthAndStencil: the stencil
/// image first, from the first STENCIL_RENDERABLE | TEXTURE_VALID format,
/// (GL_DEPTH_STENCIL, GL_UNSIGNED_INT_24_8); then the depth one, a
/// (GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT) texture or a DEPTH_COMPONENT16
/// renderbuffer; separate images even when both are textures). Each one
/// with a colour attachment is complete; a depth-stencil texture is a
/// depth attachment, a stencil attachment and both, and not a colour one;
/// a depth-only texture is no stencil attachment.
#[test]
fn depth_and_depth_stencil_textures_complete_the_framebuffer_as_the_extensions_say() {
    let gl = TestGl::new(8, 8);
    let colour = tex_with_storage(8, 8);
    let ds = depth_tex(GL_DEPTH_STENCIL, 8, 8);
    let ds2 = depth_tex(GL_DEPTH_STENCIL, 8, 8);
    let d = depth_tex(GL_DEPTH_COMPONENT, 8, 8);
    assert_eq!(gl.error(), GL_NO_ERROR, "both formats are texture images");
    let d16 = rb_with_storage(GL_DEPTH_COMPONENT16, 8, 8);
    let s8 = rb_with_storage(GL_STENCIL_INDEX8, 8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, colour);
    /* (depth kind, stencil kind): none / rbo / tex on each point */
    let cases: [(GLenum, GLuint, GLenum, GLuint, &str); 7] = [
        (GL_NONE, 0, GL_TEXTURE, ds, "a depth-stencil texture on the stencil point alone"),
        (GL_RENDERBUFFER, d16, GL_TEXTURE, ds, "a depth renderbuffer and a depth-stencil texture's stencil"),
        (GL_TEXTURE, d, GL_TEXTURE, ds, "a depth texture and another texture's stencil"),
        (GL_TEXTURE, ds2, GL_TEXTURE, ds, "two depth-stencil textures, one on each point"),
        (GL_TEXTURE, ds, GL_TEXTURE, ds, "one depth-stencil texture on both points"),
        (GL_TEXTURE, d, GL_RENDERBUFFER, s8, "a depth texture and a stencil renderbuffer"),
        (GL_TEXTURE, ds, GL_NONE, 0, "a depth-stencil texture on the depth point alone"),
    ];
    for (dk, dn, sk, sn, what) in cases {
        for (point, kind, name) in [(GL_DEPTH_ATTACHMENT, dk, dn), (GL_STENCIL_ATTACHMENT, sk, sn)] {
            match kind {
                GL_TEXTURE => attach_tex(point, name),
                GL_RENDERBUFFER => attach_rb(point, name),
                _ => attach_tex(point, 0),
            }
        }
        assert_eq!(gl.error(), GL_NO_ERROR, "{what}");
        /* ES 3.0 4.4.4.2: two attached depth and stencil images must be one;
         * ES 2.0 allows two where the GPU renders them */
        let separate = dk != GL_NONE && sk != GL_NONE && (dk, dn) != (sk, sn);
        let renders_separate = crate::REPORT_ES2 && crate::backend::SEPARATE_DEPTH_STENCIL;
        let want = if separate && !renders_separate { GL_FRAMEBUFFER_UNSUPPORTED } else { GL_FRAMEBUFFER_COMPLETE };
        assert_eq!(status(), want, "{what}");
    }
    /* a depth-only texture has no stencil */
    attach_tex(GL_DEPTH_ATTACHMENT, 0);
    attach_tex(GL_STENCIL_ATTACHMENT, d);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "a depth texture on the stencil point");
    /* neither kind is a colour image */
    attach_tex(GL_STENCIL_ATTACHMENT, 0);
    attach_tex(GL_COLOR_ATTACHMENT0, ds);
    assert_eq!(status(), GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT, "a depth-stencil texture as colour");
    /* without colour: complete where the backend draws with no colour
     * target, else nothing for the PBE to write, which ES 2.0 lets an
     * implementation call unsupported (4.4.5) */
    attach_tex(GL_COLOR_ATTACHMENT0, 0);
    attach_tex(GL_DEPTH_ATTACHMENT, ds);
    attach_tex(GL_STENCIL_ATTACHMENT, ds);
    let want = if crate::backend::DEPTH_ONLY_TARGETS { GL_FRAMEBUFFER_COMPLETE } else { GL_FRAMEBUFFER_UNSUPPORTED };
    assert_eq!(status(), want);
    /* another size is another size, texture or not (ES 2.0 4.4.5; ES 3.0
     * has no size rule) */
    attach_tex(GL_COLOR_ATTACHMENT0, colour);
    attach_tex(GL_STENCIL_ATTACHMENT, depth_tex(GL_DEPTH_STENCIL, 4, 4));
    let want = if crate::REPORT_ES2 { GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS } else { GL_FRAMEBUFFER_UNSUPPORTED };
    assert_eq!(status(), want);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// The attachment queries name a depth-stencil texture on the stencil
/// point as the texture it is, level 0.
#[test]
fn a_depth_stencil_texture_on_the_stencil_point_is_queried_as_a_texture() {
    let _gl = TestGl::new(8, 8);
    let ds = depth_tex(GL_DEPTH_STENCIL, 8, 8);
    bound_fb();
    attach_tex(GL_STENCIL_ATTACHMENT, ds);
    assert_eq!(attachment_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), GL_TEXTURE as GLint);
    assert_eq!(attachment_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME), ds as GLint);
    assert_eq!(attachment_param(GL_STENCIL_ATTACHMENT, GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL), 0);
}

/// GL_DEPTH24_STENCIL8_OES (the same token as ES 3.0's) is renderbuffer
/// storage on both surfaces and completes the depth and stencil points
/// as one image.
#[test]
fn a_depth24_stencil8_renderbuffer_is_depth_and_stencil() {
    let gl = TestGl::new(8, 8);
    let colour = tex_with_storage(8, 8);
    let rb = rb_with_storage(GL_DEPTH24_STENCIL8, 8, 8);
    assert_eq!(gl.error(), GL_NO_ERROR);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, colour);
    attach_rb(GL_STENCIL_ATTACHMENT, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "stencil alone");
    attach_rb(GL_DEPTH_ATTACHMENT, rb);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "both points");
}

#[test]
fn a_depth_texture_is_not_a_colour_attachment() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let mut dt: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut dt);
        glBindTexture(GL_TEXTURE_2D, dt);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            DEPTH24_TEX as GLint,
            8,
            8,
            0,
            GL_DEPTH_COMPONENT,
            GL_UNSIGNED_INT,
            core::ptr::null(),
        );
    }
    attach_tex(GL_COLOR_ATTACHMENT0, dt);
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT);
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(8, 8));
    attach_tex(GL_COLOR_ATTACHMENT1, dt);
    /* a draw buffer, so the depth format is what keeps the slot back */
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr()) };
    assert_eq!(draw_buffer(gl.ctx(), 1), GL_COLOR_ATTACHMENT1);
    assert!(fb_target_n(gl.ctx(), 1).is_none(), "attachment 1 is not a colour surface either");
}

#[test]
fn a_framebuffer_to_texture_copy_syncs_once() {
    /* upstream 8c7a67e / 6b584b9: through glReadPixels every chunk
     * submitted the frame, waited for the fence and invalidated the
     * whole surface again. */
    let gl = TestGl::new(64, 4);
    let dst = tex_with_storage(64, 4);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(1.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindTexture(GL_TEXTURE_2D, dst);
    }
    let _ = gl.cache_ops(); /* drain what the clear left */
    // SAFETY: plain GL call.
    unsafe { crate::gl::texture::glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 0, 0, 64, 4) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let ops = gl.cache_ops();
    let invds = ops.iter().filter(|o| matches!(o, CacheOp::Invd { .. })).count();
    assert_eq!(invds, 1, "one invalidate for the whole copy, not one per chunk: {ops:?}");
}
