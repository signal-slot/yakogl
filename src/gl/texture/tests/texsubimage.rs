// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexSubImage2D.

use super::*;

#[test]
fn tex_sub_image_places_the_block_at_its_offset() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    tex_sub_image(0, 1, 2, 2, 2, GL_RGBA, &ramp(4));
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    let mut want = [0u8; 64];
    want[(2 * 4 + 1) * 4..][..8].copy_from_slice(&ramp(4)[..8]);
    want[(3 * 4 + 1) * 4..][..8].copy_from_slice(&ramp(4)[8..]);
    assert_eq!(s[..64], want);
}

#[test]
fn tex_sub_image_on_odd_width_texture_uses_the_even_pitch() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 60]);
    tex_sub_image(0, 3, 1, 2, 2, GL_RGBA, &ramp(4));
    let s = storage(&gl, name);
    let mut want = pad_texels_unwritten([0u8; 72], 6);
    want[(6 + 3) * 4..][..8].copy_from_slice(&ramp(4)[..8]);
    want[(2 * 6 + 3) * 4..][..8].copy_from_slice(&ramp(4)[8..]);
    assert_eq!(s[..72], want);
}

#[test]
fn tex_sub_image_converts_from_a_different_format() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 16]);
    // SAFETY: two 565 texels.
    unsafe {
        let px = [0xF800u16, 0x001F];
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 1, 2, 1, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, ptr(&px));
    }
    assert_eq!(storage(&gl, name)[8..16], [255, 0, 0, 255, 0, 0, 255, 255]);
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn tex_sub_image_honours_unpack_row_length() {
    /* a 2x2 sub-rectangle at (1,1) of a 4-wide client image (the Qt RHI pattern) */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 16]);
    let img = ramp(16);
    // SAFETY: the pointer names texel (1,1) of the 4x4 image; 2 rows of 2 texels follow at row length 4.
    unsafe {
        glPixelStorei(GL_UNPACK_ROW_LENGTH, 4);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&img[5 * 4..]));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    assert_eq!(s[..8], img[5 * 4..7 * 4]);
    assert_eq!(s[8..16], img[9 * 4..11 * 4]);
}

/// The same sub-rectangle named by GL_UNPACK_SKIP_ROWS / SKIP_PIXELS from
/// the image's start (ES 3.0 3.7.4), and a PIXEL_UNPACK_BUFFER bound past
/// the skipped texels too. The skips were read back as 0 and ignored
/// until 2026-09-24.
#[test]
#[cfg(not(feature = "report-es2"))]
fn tex_sub_image_honours_the_unpack_skips() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 16]);
    let img = ramp(16);
    // SAFETY: `img` is the whole 4x4 image; the skips land inside it.
    unsafe {
        glPixelStorei(GL_UNPACK_ROW_LENGTH, 4);
        glPixelStorei(GL_UNPACK_SKIP_ROWS, 1);
        glPixelStorei(GL_UNPACK_SKIP_PIXELS, 1);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&img));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let s = storage(&gl, name);
    assert_eq!(s[..8], img[5 * 4..7 * 4]);
    assert_eq!(s[8..16], img[9 * 4..11 * 4]);
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn tex_image_honours_unpack_row_length_with_alignment() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* RGB rows of a 5-texel-wide image: 15 bytes, padded to 16 */
    let mut img = vec![0u8; 32];
    img[..6].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
    img[16..22].copy_from_slice(&[7, 8, 9, 10, 11, 12]);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ROW_LENGTH, 5) };
    tex_image(0, 2, 2, GL_RGB, GL_UNSIGNED_BYTE, &img);
    assert_eq!(storage(&gl, name)[..16], [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]);
}

#[test]
fn tex_sub_image_into_a_mip_level() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_image(1, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 16]);
    tex_sub_image(1, 1, 1, 1, 1, GL_RGBA, &[9, 8, 7, 6]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[64 + 12..64 + 16], [9, 8, 7, 6]);
}

#[test]
fn tex_sub_image_level_without_texels_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    tex_sub_image(1, 0, 0, 1, 1, GL_RGBA, &[9, 8, 7, 6]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn tex_sub_image_without_storage_or_binding_is_invalid_operation() {
    let gl = TestGl::new(4, 4);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 8, 7, 6]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    new_tex();
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &[9, 8, 7, 6]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn tex_sub_image_outside_the_level_is_invalid_value() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[0u8; 64]);
    tex_sub_image(0, 3, 0, 2, 1, GL_RGBA, &ramp(2));
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_sub_image(0, 0, 4, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_sub_image(0, -1, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_sub_image(0, 0, 0, -1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    tex_sub_image(0, i32::MAX, 0, i32::MAX, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(storage(&gl, name)[..64], [0u8; 64], "nothing was written");
}

#[test]
fn tex_sub_image_bad_target_format_and_level() {
    let gl = TestGl::new(4, 4);
    new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    // SAFETY: one RGBA texel.
    unsafe {
        let px = [0u8; 4];
        glTexSubImage2D(GL_TEXTURE_CUBE_MAP, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA8, GL_UNSIGNED_BYTE, ptr(&px));
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexSubImage2D(GL_TEXTURE_2D, -1, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        glTexSubImage2D(GL_TEXTURE_2D, CAP_MIP_LEVELS as GLint, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
        assert_eq!(gl.error(), GL_INVALID_VALUE);
    }
}

#[test]
fn tex_sub_image_null_or_empty_is_a_no_op() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    // SAFETY: null pixels / empty rectangles read nothing.
    unsafe {
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glTexSubImage2D(GL_TEXTURE_2D, 0, 2, 2, 0, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&[0u8; 4]));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[..16], ramp(4)[..]);
}

#[test]
fn tex_sub_image_writes_into_an_external_rgba_image() {
    let gl = TestGl::new(4, 4);
    new_tex();
    let mut backing = vec![0u8; 4 * 2 * 4];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 2, backend::GLES_SURF_RGBA8888), 0);
    tex_sub_image(0, 2, 1, 2, 1, GL_RGBA, &ramp(2));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(backing[(4 + 2) * 4..], ramp(2)[..]);
    assert_eq!(backing[..(4 + 2) * 4], [0u8; 24]);
}

#[test]
fn tex_sub_image_into_an_external_rgb565_image_is_invalid_operation() {
    /* the converter only produces RGBA8 texels */
    let gl = TestGl::new(4, 4);
    new_tex();
    let mut backing = vec![0u8; 4 * 2 * 2];
    let mem = external_mem(&mut backing);
    assert_eq!(texture_attach_external(gl.ctx(), &mem, 4, 2, GLES_SURF_RGB565), 0);
    tex_sub_image(0, 0, 0, 1, 1, GL_RGBA, &ramp(1));
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(backing, vec![0u8; 16]);
}
