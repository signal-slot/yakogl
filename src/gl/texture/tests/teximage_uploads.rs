// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexImage2D: uploads.

use super::*;

#[test]
fn tex_image_records_size_format_and_type() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 8, 2, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.format, t.type_), (8, 2, GL_RGB, GL_UNSIGNED_SHORT_5_6_5));
    assert_eq!(t.texfmt, GLES_TEXFMT_RGBA8);
    assert!(!t.external && !t.bgra);
}

#[test]
fn tex_image_allocates_from_the_data_heap() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 6, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    let gpu = gl.ctx().objs().textures[name as usize].mem.gpu;
    assert_eq!(gl.mem_events(), [MemEvent::Alloc { heap: HEAP_DATA, size: 6 * 4 * 4, gpu }]);
}

#[test]
fn tex_image_rgba_ubyte_is_stored_verbatim() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(4));
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(&storage(&gl, name)[..16], &ramp(4)[..]);
}

#[test]
fn tex_image_rgb565_expands_to_rgba8() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 1, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, &u16_bytes(&[0xF800, 0x8410]));
    assert_eq!(&storage(&gl, name)[..8], [255, 0, 0, 255, 132, 130, 132, 255]);
}

#[test]
fn tex_image_rgba4444_and_5551_expand_to_rgba8() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 2, 1, GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, &u16_bytes(&[0x1234, 0xF00F]));
    assert_eq!(&storage(&gl, name)[..8], [17, 34, 51, 68, 255, 0, 0, 255]);
    tex_image(0, 2, 1, GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1, &u16_bytes(&[0xF801, 0x07C0]));
    assert_eq!(&storage(&gl, name)[..8], [255, 0, 0, 255, 0, 255, 0, 0]);
}

#[test]
#[cfg(not(feature = "report-es2"))]
fn tex_image_unsized_float_is_invalid_operation() {
    /* An unsized GL_FLOAT upload is GL_OES_texture_float's, which this GL
     * does not claim: table 3.3 of ES 3.0.6 has no such pair. (The ES 2.0
     * surface has no GL_FLOAT at all: the test below.) */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 1, 1, GL_RGBA, GL_FLOAT, &f32_bytes(&[0.0, 0.5, 1.0, 2.0]));
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert!(!gl.ctx().objs().textures[name as usize].has_image(), "nothing was defined");
}

#[test]
#[cfg(feature = "report-es2")]
fn the_es2_surface_refuses_an_unsized_float_upload() {
    /* GL_OES_texture_float is not advertised, and ES 3.0's own
     * GL_HALF_FLOAT (0x140B) is not a type this surface has -- the one it
     * has is GL_HALF_FLOAT_OES (0x8D61), from the extension it does
     * advertise. Taking the first two made a framebuffer built on such a
     * texture COMPLETE, where dEQP's fbo.completeness requires it not to
     * be (texture.color0.rgb_float, .rgba_float). */
    let gl = TestGl::new(4, 4);
    let _t = bind_new(GL_TEXTURE_2D);
    for (format, type_) in [(GL_RGBA, GL_FLOAT), (GL_RGB, GL_FLOAT), (GL_RGBA, GL_HALF_FLOAT)] {
        // SAFETY: null pixels only allocate.
        unsafe {
            glTexImage2D(GL_TEXTURE_2D, 0, format as GLint, 2, 2, 0, format, type_, core::ptr::null());
        }
        /* not a type of this surface (`es3_only_pixel_type`); the
         * INVALID_OPERATION of the (unsized, float) pair it gave until
         * issue #128 is the same refusal under the ES 2.0 error */
        assert_eq!(gl.error(), GL_INVALID_ENUM, "0x{format:x} with type 0x{type_:x}");
    }
    /* the type the advertised extension does define is taken */
    // SAFETY: as above.
    unsafe {
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_HALF_FLOAT_OES, core::ptr::null());
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/* The V3D stores L8/A8/LA8 narrow and tiled for its TMU (board cases
 * 132 narrowla and 135 texnarrow PASS), so its storage bytes are not
 * these. The GC7000 stores them narrow and linear (`narrow_la_texels`),
 * the PowerVR test build expanded into RGBA8: both are checked. */
#[cfg(not(feature = "gpu-v3d"))]
#[test]
fn tex_image_half_float_luminance_alpha() {
    /* GL_HALF_FLOAT_OES, not ES 3.0's GL_HALF_FLOAT: the conversion is
     * the same one and this type is valid on both surfaces (the ES 2.0
     * one advertises GL_OES_texture_half_float and not ES 3.0). */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 1, 1, GL_LUMINANCE_ALPHA, GL_HALF_FLOAT_OES, &u16_bytes(&[0x3C00, 0x3800]));
    assert_eq!(gl.error(), GL_NO_ERROR);
    if crate::backend::narrow_la_texels() {
        assert_eq!(&storage(&gl, name)[..2], [255, 128]);
    } else {
        assert_eq!(&storage(&gl, name)[..4], [255, 255, 255, 128]);
    }
}

/* Every GPU stores L8/A8/LA8 narrow, one or two bytes a texel; these are
 * the bytes of the RGBA8 store, the PowerVR's test-knobs arm
 * (pvr_debug_set_narrow_la(0), gl_test 132). */
#[cfg(all(feature = "gpu-powervr", feature = "test-knobs"))]
#[test]
fn tex_image_alpha_and_luminance_rows() {
    let gl = TestGl::new(4, 4);
    crate::gl::hooks::stand_in::set_narrow_la(false);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    tex_image(0, 2, 2, GL_ALPHA, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(&storage(&gl, name)[..16], [0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4]);
    tex_image(0, 2, 2, GL_LUMINANCE, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(&storage(&gl, name)[..16], [1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255]);
}

/* L8/A8/LA8 stored narrow, as the PowerVR stores them */
#[cfg(feature = "gpu-powervr")]
#[test]
fn narrow_luminance_alpha_uploads_are_packed_one_or_two_bytes_a_texel() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    for (format, texfmt, data, want) in [
        (GL_LUMINANCE, GLES_TEXFMT_L8, &[1u8, 2, 3, 4][..], &[1u8, 2, 3, 4][..]),
        (GL_ALPHA, GLES_TEXFMT_A8, &[5, 6, 7, 8][..], &[5, 6, 7, 8][..]),
        (GL_LUMINANCE_ALPHA, GLES_TEXFMT_LA8, &[1, 9, 2, 8, 3, 7, 4, 6][..], &[1, 9, 2, 8, 3, 7, 4, 6][..]),
    ] {
        let name = new_tex();
        tex_image(0, 2, 2, format, GL_UNSIGNED_BYTE, data);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let t = &gl.ctx().objs_ref().textures[name as usize];
        assert_eq!((t.texfmt, t.bpp as u32), (texfmt, gles_texfmt_bytes(texfmt)), "0x{format:x}");
        assert_eq!(&storage(&gl, name)[..want.len()], want, "0x{format:x}");
    }
    /* a sub-image lands at its narrow offset: L8 2x2, texel (1,1) is byte 3 */
    let name = new_tex();
    tex_image(0, 2, 2, GL_LUMINANCE, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    tex_sub_image(0, 1, 1, 1, 1, GL_LUMINANCE, &[77]);
    assert_eq!(&storage(&gl, name)[..4], [1, 2, 3, 77]);
}

/* the GC7000 stores them narrow, packed as the PowerVR does */
#[cfg(feature = "gpu-vivante")]
#[test]
fn the_gc7000_stores_luminance_alpha_uploads_narrow() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    for (format, texfmt, data) in [
        (GL_LUMINANCE, GLES_TEXFMT_L8, &[1u8, 2, 3, 4][..]),
        (GL_ALPHA, GLES_TEXFMT_A8, &[5, 6, 7, 8][..]),
        (GL_LUMINANCE_ALPHA, GLES_TEXFMT_LA8, &[1, 9, 2, 8, 3, 7, 4, 6][..]),
    ] {
        let name = new_tex();
        tex_image(0, 2, 2, format, GL_UNSIGNED_BYTE, data);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(gl.ctx().objs_ref().textures[name as usize].texfmt, texfmt, "0x{format:x}");
        assert_eq!(&storage(&gl, name)[..data.len()], data, "0x{format:x}");
    }
}

/* the GC7000's test knob (gc_debug_narrow_la 0, gl_test 132's other arm):
 * the RGBA8 store again */
#[cfg(all(feature = "gpu-vivante", feature = "test-knobs"))]
#[test]
fn the_gc7000_narrow_la_knob_selects_the_rgba8_store() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    assert!(crate::backend::narrow_la_texels(), "narrow by default");
    crate::gl::hooks::stand_in::set_narrow_la(false);
    let name = new_tex();
    tex_image(0, 2, 2, GL_LUMINANCE, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    crate::gl::hooks::stand_in::set_narrow_la(true);
    assert_eq!(gl.ctx().objs_ref().textures[name as usize].texfmt, GLES_TEXFMT_RGBA8, "0: expanded");
    assert_eq!(&storage(&gl, name)[..16], [1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255]);
}

/* the PowerVR's RGBA8 arm, a test knob (pvr_debug_set_narrow_la(0),
 * gl_test 132) */
#[cfg(all(feature = "gpu-powervr", feature = "test-knobs"))]
#[test]
fn narrow_off_keeps_luminance_in_rgba8() {
    let gl = TestGl::new(4, 4);
    crate::gl::hooks::stand_in::set_narrow_la(false);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    tex_image(0, 2, 2, GL_LUMINANCE, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(gl.ctx().objs_ref().textures[name as usize].texfmt, GLES_TEXFMT_RGBA8);
    assert_eq!(&storage(&gl, name)[..8], [1, 1, 1, 255, 2, 2, 2, 255]);
}

#[cfg(feature = "gpu-powervr")]
#[test]
fn generate_mipmap_of_a_narrow_la8_texture_averages_each_channel() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* 2x2 LA8: L {10, 20, 30, 41}, A {200, 100, 0, 101} */
    tex_image(0, 2, 2, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE, &[10, 200, 20, 100, 30, 0, 41, 101]);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let l1 = t.level_off[1] as usize;
    /* L (10+20+30+41)/4 = 25.25 -> 25, A (200+100+0+101)/4 = 100.25 -> 100 */
    assert_eq!(&storage(&gl, name)[l1..l1 + 2], [25, 100]);
}

#[test]
fn tex_image_null_pixels_allocates_without_writing() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert!(!t.mem.impl_.is_null());
    assert!(t.mem.size >= 64);
}

#[test]
fn tex_image_zero_size_is_legal_and_allocates_nothing() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 0, 0, GL_RGBA, GL_UNSIGNED_BYTE, &[1, 2, 3, 4]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.mem_events(), []);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.chain_levels, t.levels), (0, 0, 1, 1));
}

#[test]
fn tex_image_default_unpack_alignment_pads_rgb_rows_to_4() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    /* 3 RGB texels = 9 bytes, the next row starts at byte 12 */
    let mut src = vec![0xEEu8; 24];
    src[..9].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
    src[12..21].copy_from_slice(&[11, 12, 13, 14, 15, 16, 17, 18, 19]);
    tex_image(0, 3, 2, GL_RGB, GL_UNSIGNED_BYTE, &src);
    let s = storage(&gl, name);
    /* odd width: rows sit at the even pitch of 4 texels */
    assert_eq!(&s[..12], [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255]);
    assert_eq!(&s[16..28], [11, 12, 13, 255, 14, 15, 16, 255, 17, 18, 19, 255]);
}

#[test]
fn tex_image_unpack_alignment_1_reads_tight_rows() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 1) };
    let src: Vec<u8> = (1..=18).collect();
    tex_image(0, 3, 2, GL_RGB, GL_UNSIGNED_BYTE, &src);
    let s = storage(&gl, name);
    assert_eq!(&s[..12], [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255]);
    assert_eq!(&s[16..28], [10, 11, 12, 255, 13, 14, 15, 255, 16, 17, 18, 255]);
}

#[test]
fn tex_image_unpack_alignment_8() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glPixelStorei(GL_UNPACK_ALIGNMENT, 8) };
    /* 3 RGBA texels = 12 bytes, rows 16 bytes apart */
    let mut src = vec![0xEEu8; 32];
    src[..12].copy_from_slice(&ramp(3));
    src[16..28].copy_from_slice(&[101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112]);
    tex_image(0, 3, 2, GL_RGBA, GL_UNSIGNED_BYTE, &src);
    let s = storage(&gl, name);
    assert_eq!(s[..12], ramp(3)[..]);
    assert_eq!(s[16..28], src[16..28]);
}

#[test]
fn tex_image_odd_width_uses_even_row_pitch_and_leaves_the_pad_texel() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 5, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(15));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!(t.mem.size, 6 * 3 * 4, "tex_pitch(5) = 6 texels a row");
    let s = storage(&gl, name);
    let src = ramp(15);
    for row in 0..3 {
        assert_eq!(s[row * 24..row * 24 + 20], src[row * 20..row * 20 + 20], "row {row}");
        assert_eq!(s[row * 24 + 20..row * 24 + 24], [0; 4], "pad texel of row {row} (cleared, never written)");
    }
}

#[test]
fn tex_image_width_1_rows_are_a_texel_pair_apart() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    tex_image(0, 1, 3, GL_RGBA, GL_UNSIGNED_BYTE, &ramp(3));
    let s = storage(&gl, name);
    assert_eq!(&s[0..4], [1, 2, 3, 4]);
    assert_eq!(&s[8..12], [5, 6, 7, 8]);
    assert_eq!(&s[16..20], [9, 10, 11, 12]);
}
