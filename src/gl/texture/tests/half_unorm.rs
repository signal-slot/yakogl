// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure: half_to_float / unorm8.

use super::*;

#[test]
fn half_to_float_decodes_normal_values() {
    assert_eq!(half_to_float(0x3C00), 1.0);
    assert_eq!(half_to_float(0x3800), 0.5);
    assert_eq!(half_to_float(0xC000), -2.0);
    assert_eq!(half_to_float(0x7BFF), 65504.0); /* largest finite half */
    assert_eq!(half_to_float(0x0400), 6.103_515_6e-5); /* smallest normal: 2^-14 */
    assert_eq!(half_to_float(0x3555), 0.333_251_95); /* nearest half to 1/3 */
}

#[test]
fn half_to_float_zero_keeps_its_sign() {
    assert_eq!(half_to_float(0x0000).to_bits(), 0.0f32.to_bits());
    assert_eq!(half_to_float(0x8000).to_bits(), (-0.0f32).to_bits());
}

#[test]
fn half_to_float_subnormals_flush_to_zero() {
    /* documented: a subnormal (< 2^-14, far below 1/255) is treated as 0 */
    assert_eq!(half_to_float(0x0001), 0.0);
    assert_eq!(half_to_float(0x03FF), 0.0);
    assert_eq!(half_to_float(0x83FF), 0.0);
}

#[test]
fn half_to_float_infinity_and_nan() {
    assert_eq!(half_to_float(0x7C00), f32::INFINITY);
    assert_eq!(half_to_float(0xFC00), f32::NEG_INFINITY);
    assert!(half_to_float(0x7E00).is_nan());
    assert!(half_to_float(0xFC01).is_nan());
}

#[test]
fn unorm8_clamps_to_0_1() {
    assert_eq!(unorm8(0.0), 0);
    assert_eq!(unorm8(-0.0), 0);
    assert_eq!(unorm8(-3.5), 0);
    assert_eq!(unorm8(1.0), 255);
    assert_eq!(unorm8(1.5), 255);
    assert_eq!(unorm8(f32::INFINITY), 255);
    assert_eq!(unorm8(f32::NEG_INFINITY), 0);
}

#[test]
fn ext_texture_rg_takes_its_unsized_names() {
    /* GL_EXT_texture_rg is advertised, so glTexImage2D has to take
     * GL_RED and GL_RG as internal formats, with GL_UNSIGNED_BYTE and
     * with GL_HALF_FLOAT_OES (dEQP fbo.completeness.renderable.texture.
     * *.{red,rg}_{unsigned_byte,half_float_oes}). They are stored RGBA8,
     * reading (r, 0, 0, 1) and (r, g, 0, 1). */
    const GL_HALF_FLOAT_OES: GLenum = 0x8D61;
    let gl = TestGl::new(8, 8);
    let mut tex: GLuint = 0;
    // SAFETY: room for one name; null pixels only allocate.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        for (format, type_) in [
            (GL_RED, GL_UNSIGNED_BYTE),
            (GL_RG, GL_UNSIGNED_BYTE),
            (GL_RED, GL_HALF_FLOAT_OES),
            (GL_RG, GL_HALF_FLOAT_OES),
        ] {
            glTexImage2D(GL_TEXTURE_2D, 0, format as GLint, 4, 4, 0, format, type_, core::ptr::null());
            assert_eq!(gl.error(), GL_NO_ERROR, "glTexImage2D(0x{format:x}, 0x{type_:x})");
        }
        /* and the "internalformat must equal format" rule still holds */
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RED as GLint, 4, 4, 0, GL_RG, GL_UNSIGNED_BYTE, core::ptr::null());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn a_red_texel_reads_r_zero_zero_one() {
    let gl = TestGl::new(8, 8);
    let mut tex: GLuint = 0;
    let px: [u8; 4] = [0x11, 0x22, 0x33, 0x44];
    // SAFETY: room for one name; `px` holds 4 GL_RED texels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RED as GLint, 4, 1, 0, GL_RED, GL_UNSIGNED_BYTE, px.as_ptr().cast());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs().textures[tex as usize];
    let mem = t.mem;
    if narrow_rg_here() {
        /* one byte a texel, the swizzle supplies (0, 0, 1) */
        assert_eq!(t.texfmt, GLES_TEXFMT_R8);
        assert_eq!(gl.gpu_bytes(mem.gpu, 4), [0x11, 0x22, 0x33, 0x44]);
    } else {
        let store = gl.gpu_bytes(mem.gpu, 4 * 4);
        assert_eq!(&store[..8], &[0x11, 0, 0, 255, 0x22, 0, 0, 255]);
    }
}

#[test]
fn unorm8_nan_is_zero() {
    assert_eq!(unorm8(f32::NAN), 0);
}

#[test]
fn unorm8_rounds_to_nearest() {
    assert_eq!(unorm8(0.5), 128); /* 127.5 rounds up */
    assert_eq!(unorm8(0.0019), 0); /* 0.4845 */
    assert_eq!(unorm8(0.002), 1); /* 0.51 */
    assert_eq!(unorm8(0.998), 254); /* 254.49 */
    assert_eq!(unorm8(0.9985), 255); /* 254.6 */
}

#[test]
fn unorm8_is_exact_for_every_k_over_255() {
    for k in 0..=255u32 {
        assert_eq!(unorm8(k as f32 / 255.0) as u32, k);
    }
}
