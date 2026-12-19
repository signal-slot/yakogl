// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glGetRenderbufferParameteriv.

use super::*;

#[test]
fn renderbuffer_params_of_a_colour_renderbuffer() {
    let gl = TestGl::new(8, 8);
    rb_with_storage(GL_RGB565, 5, 3);
    assert_eq!(rb_param(GL_RENDERBUFFER_WIDTH), 5);
    assert_eq!(rb_param(GL_RENDERBUFFER_HEIGHT), 3);
    assert_eq!(rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_RGB565 as GLint);
    /* the storage is RGBA8888 whatever was asked for */
    for p in
        [GL_RENDERBUFFER_RED_SIZE, GL_RENDERBUFFER_GREEN_SIZE, GL_RENDERBUFFER_BLUE_SIZE, GL_RENDERBUFFER_ALPHA_SIZE]
    {
        assert_eq!(rb_param(p), 8, "0x{p:x}");
    }
    assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* ES 3.0's sample count (dEQP-GLES3 state_query.rbo.renderbuffer_samples) */
    if !crate::REPORT_ES2 {
        assert_eq!(rb_param(GL_RENDERBUFFER_SAMPLES), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}

#[test]
fn renderbuffer_params_of_depth16_and_stencil8() {
    let gl = TestGl::new(8, 8);
    rb_with_storage(GL_DEPTH_COMPONENT16, 4, 4);
    assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), 16);
    assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_RED_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_ALPHA_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_DEPTH_COMPONENT16 as GLint);
    rb_with_storage(GL_STENCIL_INDEX8, 4, 4);
    assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), 8);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn renderbuffer_params_depth_and_stencil_bits_of_the_es3_formats() {
    let gl = TestGl::new(8, 8);
    for (format, depth, stencil) in [
        (GL_DEPTH_COMPONENT24, 24, 0),
        (GL_DEPTH24_STENCIL8, 24, 8),
        (GL_DEPTH_COMPONENT32F, 32, 0),
        (GL_DEPTH32F_STENCIL8, 32, 8),
    ] {
        if !renderbuffer_format_advertised(format) {
            continue; /* refused in an ES 2.0 report (the float depth formats; GL_OES_depth24 is listed) */
        }
        rb_with_storage(format, 4, 4);
        assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), depth, "0x{format:x}");
        assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), stencil, "0x{format:x}");
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn renderbuffer_params_before_storage_are_the_initial_values() {
    /* GL ES 2.0 table 6.23: 0 x 0, GL_RGBA4, no bits */
    let gl = TestGl::new(8, 8);
    let rb = gen_rb();
    // SAFETY: plain GL call.
    unsafe { glBindRenderbuffer(GL_RENDERBUFFER, rb) };
    assert_eq!(rb_param(GL_RENDERBUFFER_WIDTH), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_HEIGHT), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_INTERNAL_FORMAT), GL_RGBA4 as GLint);
    assert_eq!(rb_param(GL_RENDERBUFFER_RED_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_DEPTH_SIZE), 0);
    assert_eq!(rb_param(GL_RENDERBUFFER_STENCIL_SIZE), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn renderbuffer_params_errors() {
    let gl = TestGl::new(8, 8);
    assert_eq!(rb_param(GL_RENDERBUFFER_WIDTH), -1);
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "no renderbuffer bound");

    rb_with_storage(GL_RGBA4, 4, 4);
    let mut v: GLint = -1;
    // SAFETY: `v` is writable; null params is tolerated.
    unsafe {
        glGetRenderbufferParameteriv(GL_FRAMEBUFFER, GL_RENDERBUFFER_WIDTH, &mut v);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "target");
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_WIDTH, core::ptr::null_mut());
        assert_eq!(gl.error(), GL_NO_ERROR, "null params");
    }
    assert_eq!(v, -1);
    assert_eq!(rb_param(GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE), -1);
    assert_eq!(gl.error(), GL_INVALID_ENUM, "pname");
}
