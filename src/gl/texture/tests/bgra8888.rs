// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GL_EXT_texture_format_BGRA8888.

use super::*;

/// The upload swaps red and blue once, so the stored texel is the colour
/// the application meant and everything downstream is ordinary RGBA8.
#[test]
fn a_bgra_upload_is_stored_as_the_colour_it_names() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    /* one texel, B=1 G=2 R=3 A=4 */
    let px: [u8; 4] = [1, 2, 3, 4];
    // SAFETY: `px` holds the 1x1 BGRA image.
    unsafe { glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT as GLint, 1, 1, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, ptr(&px)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..4], [3, 2, 1, 4], "R,G,B,A: red and blue swapped");

    /* glTexSubImage2D takes it too, and swaps the same way */
    let px2: [u8; 4] = [9, 8, 7, 6];
    // SAFETY: `px2` holds the 1x1 BGRA image.
    unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_BGRA_EXT, GL_UNSIGNED_BYTE, ptr(&px2)) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..4], [7, 8, 9, 6]);
}

/// The errors GL ES 2.0 names still apply to it: an unsized internal
/// format must equal the format, and the extension defines BGRA with
/// GL_UNSIGNED_BYTE only.
#[test]
fn bgra_keeps_the_internalformat_and_type_rules() {
    let gl = TestGl::new(8, 8);
    new_tex();
    // SAFETY: plain GL calls, null image.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 1, 1, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "internalformat must match the format");
        glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT as GLint, 1, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "and the other way round");
        glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT as GLint, 1, 1, 0, GL_BGRA_EXT, GL_FLOAT, core::ptr::null());
        /* the ES 2.0 surface has no GL_FLOAT type at all (`es3_only_pixel_type`) */
        let want = if crate::REPORT_ES2 { GL_INVALID_ENUM } else { GL_INVALID_OPERATION };
        assert_eq!(gl.error(), want, "the extension has no float BGRA");
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_BGRA_EXT as GLint,
            1,
            1,
            0,
            GL_BGRA_EXT,
            GL_UNSIGNED_SHORT_4_4_4_4,
            core::ptr::null(),
        );
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "nor a packed one");
        glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT as GLint, 1, 1, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_NO_ERROR, "the pair the extension defines");
    }
}

/// A BGRA texture is a colour attachment like any other: its store is
/// RGBA8, so the framebuffer is complete and the PBE writes it natively.
#[test]
fn a_bgra_texture_is_a_complete_colour_attachment() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    let px = std::vec![0u8; 4 * 4 * 4];
    let mut fb: GLuint = 0;
    // SAFETY: room for one name; `px` holds the 4x4 BGRA image.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT as GLint, 4, 4, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, ptr(&px));
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: plain GL call.
    let status = unsafe { crate::gl::framebuffer::glCheckFramebufferStatus(GL_FRAMEBUFFER) };
    assert_eq!(status, GL_FRAMEBUFFER_COMPLETE, "a BGRA texture is renderable");
}
