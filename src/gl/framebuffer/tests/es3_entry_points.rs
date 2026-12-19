// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! OpenGL ES 3.0 entry points.

use super::*;

/// More samples than GL_SAMPLES (1) is GL_INVALID_OPERATION and
/// allocates nothing (ES 3.0 4.4.2). Until 2026-09-24 this test pinned
/// the opposite: single-sampled storage handed out with a log line, so
/// an application that asked for four samples was told it had them
/// (dEQP-GLES3 negative_api.buffer.renderbuffer_storage_multisample).
#[test]
fn storage_multisample_with_more_than_one_sample_is_invalid_operation() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, 5, 3);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    let r = &gl.ctx().objs_ref().renderbuffers[rb as usize];
    assert_eq!((r.internalformat, r.width, r.height), (0, 0, 0), "nothing allocated");
    assert_eq!(gl.mem_events(), []);
}

/* ES 3.0 only: an ES 2.0 report refuses the command whole
 * (`storage_multisample_is_es3_only`) */
#[cfg(not(feature = "report-es2"))]
#[test]
fn storage_multisample_with_zero_or_one_sample_is_plain_storage() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: single-threaded (TestGl serialises); plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_DEPTH24_STENCIL8, 4, 4);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 1, GL_DEPTH24_STENCIL8, 4, 4);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_DEPTH24_STENCIL8 as GLint);
    assert!(gl.logs().iter().all(|l| !l.contains("single-sampled")));
}

/* ES 3.0 only: an ES 2.0 report refuses the command whole
 * (`storage_multisample_is_es3_only`) */
#[cfg(not(feature = "report-es2"))]
#[test]
fn storage_multisample_errors() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, -1, GL_RGBA8, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "samples");
        assert_eq!(gl.ctx().objs().renderbuffers[rb as usize].width, 0);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_LUMINANCE, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "format");
        glRenderbufferStorageMultisample(GL_FRAMEBUFFER, 0, GL_RGBA8, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA8, 4097, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "size");
    }
    assert!(gl.mem_events().is_empty());
}

/// (The default framebuffer's attachments are GL_COLOR and GL_DEPTH, as
/// ES 3.0 4.5.1 names them; this pinned GL_COLOR_ATTACHMENT0 accepted
/// there until 2026-09-24, see `invalidate_framebuffer_names_its_attachments`.)
#[test]
fn invalidate_framebuffer_validates_and_does_nothing() {
    let gl = TestGl::new(8, 8);
    let atts = [GL_COLOR, GL_DEPTH];
    // SAFETY: two readable enums.
    unsafe {
        for target in [GL_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER, GL_READ_FRAMEBUFFER] {
            glInvalidateFramebuffer(target, 2, atts.as_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR);
        }
        glInvalidateFramebuffer(GL_RENDERBUFFER, 2, atts.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glInvalidateFramebuffer(GL_FRAMEBUFFER, -1, atts.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    assert!(gl.draws().is_empty() && gl.mem_events().is_empty());
    assert_eq!(gl.flushes(), 0);
}

/// (GL_COLOR, the default framebuffer's name for its colour buffer; see
/// `invalidate_framebuffer_names_its_attachments`.)
#[test]
fn invalidate_sub_framebuffer_validates_its_rectangle_too() {
    let gl = TestGl::new(8, 8);
    let atts = [GL_COLOR];
    // SAFETY: one readable enum.
    unsafe {
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, 1, atts.as_ptr(), 0, 0, 4, 4);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, 1, atts.as_ptr(), 0, 0, -1, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, 1, atts.as_ptr(), 0, 0, 4, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glInvalidateSubFramebuffer(GL_TEXTURE_2D, 1, atts.as_ptr(), 0, 0, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glInvalidateSubFramebuffer(GL_FRAMEBUFFER, -1, atts.as_ptr(), 0, 0, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}

#[test]
fn draw_buffers_on_the_default_framebuffer_accepts_back_or_none() {
    let gl = TestGl::new(8, 8);
    // SAFETY: one readable enum per call.
    unsafe {
        glDrawBuffers(1, [GL_BACK].as_ptr());
        glDrawBuffers(1, [GL_NONE].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        /* ES 3.0 4.2.1: the window with n other than 1, 0 included */
        glDrawBuffers(0, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn draw_buffers_on_an_fbo_accepts_color_attachment0_or_none() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    // SAFETY: one readable enum per call.
    unsafe {
        glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr());
        glDrawBuffers(1, [GL_NONE].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawBuffers(1, [GL_BACK].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glDrawBuffers(1, [GL_COLOR_ATTACHMENT1].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn draw_buffers_count_past_the_attachments_is_invalid_value() {
    /* GL_MAX_DRAW_BUFFERS, per GPU (context::max_draw_buffers()) */
    let gl = TestGl::new(8, 8);
    let bufs = [GL_NONE; 8];
    // SAFETY: eight readable enums.
    unsafe {
        glDrawBuffers(-1, bufs.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        /* the window has one buffer whatever the cap is: n other than
         * 1 is its own error, before the count's */
        glDrawBuffers(context::max_draw_buffers() as GLsizei + 1, bufs.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        bound_fb();
        glDrawBuffers(context::max_draw_buffers() as GLsizei + 1, bufs.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}

/// GL_DRAW_BUFFERi of the bound draw framebuffer, read from the context:
/// the glGetIntegerv query is ES 3.0's and an ES 2.0 report refuses it
/// (state.rs), while the draw buffers are state in both.
fn draw_buffer_q(i: GLenum) -> GLenum {
    draw_buffer(context::current().expect("a context"), i as usize)
}

/// n > 0 with no array, and n < 0 (review R-22): GL_INVALID_VALUE, and
/// the draw buffers stay as they were. The window accepted (1, NULL) and
/// an object took (n, NULL) as "every output GL_NONE".
#[test]
fn draw_buffers_with_no_array_or_a_negative_count_changes_nothing() {
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL calls; every non-null array holds n enums.
    unsafe {
        glDrawBuffers(1, [GL_NONE].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawBuffers(1, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "the window, n = 1, no array");
        assert_eq!(draw_buffer_q(0), GL_NONE, "unchanged");
        glDrawBuffers(-1, [GL_BACK].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(draw_buffer_q(0), GL_NONE, "unchanged");
        glDrawBuffers(0, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the window with n = 0: no array needed");

        /* an object: buffer 0 writes attachment 0, which is what the
         * old reading of (n, NULL) -- every output GL_NONE -- changed */
        bound_fb();
        glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glDrawBuffers(1, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_VALUE, "an object, n = 1, no array");
        glDrawBuffers(-3, [GL_NONE; 3].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(draw_buffer_q(0), GL_COLOR_ATTACHMENT0, "unchanged");
    }
}

/// ES 3.0 4.2.1: "Calling DrawBuffers with 0 as the value of n is
/// equivalent to setting all the draw buffers to NONE." It read as "never
/// called" (then output i to attachment i), so every attachment was
/// written. A new object's draw buffers are GL_COLOR_ATTACHMENT0 and then
/// GL_NONE (the same section).
#[test]
fn draw_buffers_with_n_zero_sets_every_draw_buffer_to_none() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    attach_tex(GL_COLOR_ATTACHMENT0, tex_with_storage(8, 8));
    attach_tex(GL_COLOR_ATTACHMENT1, tex_with_storage(8, 8));
    /* GL_DRAW_BUFFER1 exists where GL_MAX_DRAW_BUFFERS is 2 or more
     * (every GPU here) */
    let two = context::max_draw_buffers() >= 2;
    assert_eq!(draw_buffer_q(0), GL_COLOR_ATTACHMENT0);
    assert!(fb_target_n(gl.ctx(), 1).is_none(), "never set: output 1 writes nothing");
    if two {
        assert_eq!(draw_buffer_q(1), GL_NONE, "the initial state past buffer 0");
    }
    // SAFETY: two readable enums.
    unsafe { glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1].as_ptr()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(draw_buffer_q(0), GL_COLOR_ATTACHMENT0);
    assert!(fb_target_n(gl.ctx(), 1).is_some(), "named: output 1 writes attachment 1");
    if two {
        assert_eq!(draw_buffer_q(1), GL_COLOR_ATTACHMENT1);
    }
    // SAFETY: n = 0 reads nothing.
    unsafe { glDrawBuffers(0, core::ptr::null()) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(draw_buffer_q(0), GL_NONE);
    assert!(fb_target_n(gl.ctx(), 1).is_none(), "attachment 1 is not written");
    if two {
        assert_eq!(draw_buffer_q(1), GL_NONE);
    }
    /* fewer than the maximum: the rest are GL_NONE */
    // SAFETY: one readable enum.
    unsafe { glDrawBuffers(1, [GL_COLOR_ATTACHMENT0].as_ptr()) };
    assert_eq!(draw_buffer_q(0), GL_COLOR_ATTACHMENT0);
    assert!(fb_target_n(gl.ctx(), 1).is_none());
    if two {
        assert_eq!(draw_buffer_q(1), GL_NONE);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// The default framebuffer's draw buffer is state (ES 3.0 4.2.1): GL_NONE
/// is answered by GL_DRAW_BUFFER0 and kept per context.
#[test]
fn the_default_framebuffer_keeps_its_draw_buffer() {
    let gl = TestGl::new(8, 8);
    assert_eq!(draw_buffer_q(0), GL_BACK);
    // SAFETY: one readable enum per call.
    unsafe { glDrawBuffers(1, [GL_NONE].as_ptr()) };
    assert_eq!(draw_buffer_q(0), GL_NONE);
    assert!(colour_writes_off(gl.ctx()));
    /* an object bound over it has its own; the window's comes back */
    let fb = bound_fb();
    assert_eq!(draw_buffer_q(0), GL_COLOR_ATTACHMENT0);
    assert!(!colour_writes_off(gl.ctx()));
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(draw_buffer_q(0), GL_NONE);
        glDrawBuffers(1, [GL_BACK].as_ptr());
        assert_eq!(draw_buffer_q(0), GL_BACK);
        glDeleteFramebuffers(1, &fb);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// dEQP-GLES3 negative_api.buffer.draw_buffers checks a value that is no
/// draw buffer at all before the count: {COLOR_ATTACHMENT0,
/// DEPTH_ATTACHMENT} on an object is GL_INVALID_ENUM however many draw
/// buffers there are, and the window given two buffers is
/// GL_INVALID_OPERATION. Both were GL_INVALID_VALUE (n past a cap of 1)
/// until 2026-09-24.
#[test]
fn draw_buffers_checks_the_enums_before_the_count() {
    let gl = TestGl::new(8, 8);
    // SAFETY: two readable enums per call.
    unsafe {
        glDrawBuffers(2, [GL_NONE, GL_BACK].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the window, n = 2");
        bound_fb();
        glDrawBuffers(2, [GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glDrawBuffers(1, [GL_BACK].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "BACK on an object");
    }
}

/// glInvalidateFramebuffer names its attachments (ES 3.0 4.5.1): the
/// default framebuffer takes GL_COLOR/DEPTH/STENCIL, an object the
/// attachment points, and GL_COLOR_ATTACHMENTm at or past
/// GL_MAX_COLOR_ATTACHMENTS is GL_INVALID_OPERATION (dEQP-GLES3
/// negative_api.buffer.invalidate_framebuffer). Nothing was checked
/// until 2026-09-24.
#[test]
fn invalidate_framebuffer_names_its_attachments() {
    let gl = TestGl::new(8, 8);
    let too_far = GL_COLOR_ATTACHMENT0 + context::max_color_attachments() as GLenum;
    // SAFETY: plain GL calls; each list is one enum.
    unsafe {
        glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [GL_COLOR].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [GL_COLOR_ATTACHMENT0].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not an attachment of the default framebuffer");
        glInvalidateFramebuffer(GL_FRAMEBUFFER, -1, [GL_COLOR].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
    bound_fb();
    // SAFETY: as above.
    unsafe {
        glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [GL_COLOR_ATTACHMENT0].as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [too_far].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glInvalidateFramebuffer(GL_FRAMEBUFFER, 1, [GL_COLOR].as_ptr());
        assert_eq!(gl.error(), GL_INVALID_ENUM, "not an attachment point");
    }
}

/// glFramebufferTextureLayer takes a 3D or a 2D array texture (ES 3.0
/// 4.4.2; dEQP-GLES3 negative_api.buffer.framebuffer_texture_layer
/// hands a 2D one and expects GL_INVALID_OPERATION); a layer past the
/// limit is GL_INVALID_VALUE.
#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn framebuffer_texture_layer_takes_3d_and_array_textures_only() {
    let gl = TestGl::new(8, 8);
    bound_fb();
    let tex2d = tex_with_storage(4, 4);
    let mut arr: GLuint = 0;
    // SAFETY: plain GL calls; `arr` is one name.
    unsafe {
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, tex2d, 0, 0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "a 2D texture has no layers");
        glGenTextures(1, &mut arr);
        glBindTexture(GL_TEXTURE_2D_ARRAY, arr);
        crate::gl::texture::glTexImage3D(
            GL_TEXTURE_2D_ARRAY,
            0,
            GL_RGBA as GLint,
            4,
            4,
            2,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            core::ptr::null(),
        );
        assert_eq!(gl.error(), GL_NO_ERROR);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 1);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, arr, 0, 256);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}

/// glRenderbufferStorageMultisample (ES 3.0 4.4.2), in dEQP's order
/// (negative_api.buffer.renderbuffer_storage_multisample): the format
/// before the sample count, and a count past the format's GL_SAMPLES (1)
/// is GL_INVALID_OPERATION, not single-sampled storage handed out as if
/// it were multisampled (until 2026-09-24).
/* ES 3.0 only: an ES 2.0 report refuses the command whole
 * (`storage_multisample_is_es3_only`) */
#[cfg(not(feature = "report-es2"))]
#[test]
fn renderbuffer_storage_multisample_refuses_more_samples_than_one() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL calls.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 2, 0x1234, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "the format first");
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 2, GL_RGBA4, 1, 1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "two samples");
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 1, GL_RGBA4, -1, 1);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 1, GL_RGBA4, 4, 4);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
    assert_eq!(rb_param(GL_RENDERBUFFER_WIDTH), 4);
}

/// glGetInternalformativ's argument rules (ES 3.0 6.1.15; dEQP-GLES3
/// negative_api.state.get_internalformativ): GL_RENDERBUFFER only, a
/// renderable format, the two pnames, a non-negative bufSize; one sample
/// count, 1. Only the pname was checked until 2026-09-24.
#[test]
fn get_internalformativ_checks_its_arguments() {
    let gl = TestGl::new(8, 8);
    let mut v: GLint = -1;
    // SAFETY: plain GL calls; `v` is one GLint.
    unsafe {
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_NUM_SAMPLE_COUNTS, -1, &mut v);
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, 0xffff_ffff, 1, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glGetInternalformativ(GL_TEXTURE_2D, GL_RGBA8, GL_NUM_SAMPLE_COUNTS, 1, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glGetInternalformativ(GL_RENDERBUFFER, GL_COMPRESSED_RGB8_ETC2, GL_NUM_SAMPLE_COUNTS, 1, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_SAMPLES, 1, &mut v);
        assert_eq!((v, gl.error()), (1, GL_NO_ERROR));
    }
}

#[test]
fn read_buffer_follows_the_bound_framebuffer() {
    let gl = TestGl::new(8, 8);
    // SAFETY: plain GL calls.
    unsafe {
        glReadBuffer(GL_BACK);
        glReadBuffer(GL_NONE);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    bound_fb();
    // SAFETY: plain GL calls.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0);
        glReadBuffer(GL_NONE);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glReadBuffer(GL_BACK);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

/// The ES 2.0 report has no glBlitFramebuffer: every call is
/// GL_INVALID_OPERATION, said once in the log. The ES 3.0 one carries it
/// out (gl::blit's tests); the window surface onto itself is the same
/// buffer, GL_INVALID_OPERATION by the spec's rule and not the ES 2.0
/// line.
#[test]
fn blit_framebuffer_is_es3_only() {
    let gl = TestGl::new(8, 8);
    // SAFETY: single-threaded (TestGl serialises); plain GL calls.
    unsafe {
        WARNED.get().blit = false;
        gl.logs();
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
        glBlitFramebuffer(0, 0, 8, 8, 0, 0, 8, 8, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
    let logs = gl.logs();
    let said = logs.iter().filter(|l| l.contains("glBlitFramebuffer: not an ES 2.0 command")).count();
    assert_eq!(said, crate::REPORT_ES2 as usize, "{logs:?}");
    assert!(gl.draws().is_empty());
}

/// glRenderbufferStorageMultisample is ES 3.0 too: in an ES 2.0 report
/// every call is GL_INVALID_OPERATION before its arguments are looked at
/// (a bad target included), nothing is stored, and the log says why once.
/// The ES 3.0 one stores (the tests above).
#[test]
fn storage_multisample_is_es3_only() {
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: single-threaded (TestGl serialises); plain GL calls.
    unsafe {
        WARNED.get().storage_multisample = false;
        gl.logs();
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 0, GL_RGBA4, 4, 4);
        let first = gl.error();
        glRenderbufferStorageMultisample(GL_FRAMEBUFFER, 4, GL_RGBA4, 4, 4);
        let second = gl.error();
        if crate::REPORT_ES2 {
            assert_eq!((first, second), (GL_INVALID_OPERATION, GL_INVALID_OPERATION));
            assert_eq!(gl.ctx().objs().renderbuffers[rb as usize].width, 0, "nothing stored");
        } else {
            assert_eq!((first, second), (GL_NO_ERROR, GL_INVALID_ENUM));
        }
    }
    let logs = gl.logs();
    let said = logs.iter().filter(|l| l.contains("glRenderbufferStorageMultisample: not an ES 2.0 command")).count();
    assert_eq!(said, crate::REPORT_ES2 as usize, "{logs:?}");
}

#[test]
fn get_internalformat_reports_one_sample_count_of_one() {
    let gl = TestGl::new(8, 8);
    let mut v: [GLint; 2] = [-1, -1];
    // SAFETY: `v` has room for bufSize values.
    unsafe {
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_NUM_SAMPLE_COUNTS, 2, v.as_mut_ptr());
        assert_eq!(v, [1, -1]);
        v = [-1, -1];
        glGetInternalformativ(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, GL_SAMPLES, 1, v.as_mut_ptr());
        assert_eq!(v, [1, -1]);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn get_internalformat_bad_pname_and_empty_buffer() {
    let gl = TestGl::new(8, 8);
    let mut v: GLint = -1;
    // SAFETY: `v` is writable; bufSize 0 and null write nothing.
    unsafe {
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_SAMPLES, 0, &mut v);
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_SAMPLES, 1, core::ptr::null_mut());
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(v, -1);
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_RENDERBUFFER_WIDTH, 1, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
    }
    assert_eq!(v, -1);
}
