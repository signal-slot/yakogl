// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glTexStorage2D.

use super::*;

#[test]
fn tex_storage_allocates_the_whole_chain_with_every_level_defined() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, 4, 4) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.height, t.levels, t.chain_levels), (4, 4, 3, 3));
    assert_eq!((t.format, t.type_), (GL_RGBA, GL_UNSIGNED_BYTE));
    assert_eq!(t.level_off[..3], [0, 64, 80]);
    /* so a sub-image upload into a level needs no glTexImage2D first */
    tex_sub_image(2, 0, 0, 1, 1, GL_RGBA, &[5, 6, 7, 8]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(storage(&gl, name)[80..84], [5, 6, 7, 8]);
}

#[test]
fn tex_storage_fewer_levels_than_the_chain() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 8) };
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (1, 4));
    tex_sub_image(1, 0, 0, 1, 1, GL_RGBA, &[5, 6, 7, 8]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
}

#[test]
fn tex_storage_npot_holds_the_chain_where_the_backend_does() {
    /* ES 3.0 3.8.4: every level of glTexStorage2D exists. A 2D NPOT
     * texture gets room for its chain (the PowerVR's as its power-of-two
     * extent's); es3_level_tests covers the arrays and cubes a backend
     * keeps one level of. */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 3, GL_RGBA8, 6, 5) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.levels, t.chain_levels), (3, 3));
    assert!(t.mem.size > 6 * 5 * 4);
}

#[test]
fn tex_storage_sized_formats_map_to_their_unpack_pair() {
    let gl = TestGl::new(4, 4);
    let cases = [
        (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE),
        (GL_SRGB8_ALPHA8, GL_RGBA, GL_UNSIGNED_BYTE),
        (GL_RGBA4, GL_RGBA, GL_UNSIGNED_BYTE),
        (GL_RGB5_A1, GL_RGBA, GL_UNSIGNED_BYTE),
        (GL_RGB8, GL_RGB, GL_UNSIGNED_BYTE),
        (GL_RGB565, GL_RGB, GL_UNSIGNED_BYTE),
        (GL_SRGB8, GL_RGB, GL_UNSIGNED_BYTE),
        (GL_R8, GL_RED, GL_UNSIGNED_BYTE),
        (GL_RG8, GL_RG, GL_UNSIGNED_BYTE),
        (GL_RGBA16F, GL_RGBA, GL_HALF_FLOAT),
        (GL_RGBA32F, GL_RGBA, GL_FLOAT),
        (GL_R16F, GL_RED, GL_HALF_FLOAT),
        (GL_R32F, GL_RED, GL_FLOAT),
        (GL_RG16F, GL_RG, GL_HALF_FLOAT),
        (GL_ALPHA, GL_ALPHA, GL_UNSIGNED_BYTE),
        (GL_LUMINANCE, GL_LUMINANCE, GL_UNSIGNED_BYTE),
        (GL_LUMINANCE_ALPHA, GL_LUMINANCE_ALPHA, GL_UNSIGNED_BYTE),
    ];
    for (internal, format, type_) in cases {
        /* one texture per case: glTexStorage2D storage is immutable */
        let name = new_tex();
        // SAFETY: plain GL call.
        unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, internal, 2, 2) };
        assert_eq!(gl.error(), GL_NO_ERROR, "0x{internal:x}");
        let t = &gl.ctx().objs_ref().textures[name as usize];
        assert_eq!((t.format, t.type_), (format, type_), "0x{internal:x}");
        /* the store is RGBA8 for all but the float formats (RGBA32F and
         * RG16F are kept as four halves, RGBA32F as four floats where
         * the back end opts in, `rgba32f_own_class`) and the sRGB pair
         * (the same bytes, sampled decoded; RGBA8 under the ES 2.0
         * report) */
        let (texfmt, bpp) = match internal {
            GL_RGBA32F if rgba32f_own_class() => (GLES_TEXFMT_RGBA32F, 16),
            GL_RGBA16F | GL_RGBA32F | GL_RG16F => (GLES_TEXFMT_RGBA16F, 8),
            GL_R16F => (GLES_TEXFMT_R16F, 2),
            GL_R32F => (GLES_TEXFMT_R32F, 4),
            GL_SRGB8_ALPHA8 | GL_SRGB8 if !crate::REPORT_ES2 => (GLES_TEXFMT_SRGB8_A8, 4),
            /* narrow where the back end samples the class */
            GL_R8 if narrow_rg_here() => (GLES_TEXFMT_R8, 1),
            GL_RG8 if narrow_rg_here() => (GLES_TEXFMT_RG8, 2),
            _ => (GLES_TEXFMT_RGBA8, 4),
        };
        assert_eq!((t.texfmt, t.bpp), (texfmt, bpp), "0x{internal:x}");
        /* 2x2 then the 1x1 level at its pair-padded pitch of 2 */
        assert_eq!(t.level_off[1], 2 * 2 * bpp as u32, "0x{internal:x}");
    }
}

#[test]
#[cfg(not(feature = "report-es2"))] /* an ES 3.0 target, entry point or type */
fn tex_storage_rgba16f_then_half_float_sub_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: four half floats = one RGBA texel.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 2, GL_RGBA16F, 2, 2);
        let px = [0x3C00u16, 0x3800, 0x0000, 0x3C00];
        glTexSubImage2D(GL_TEXTURE_2D, 1, 0, 0, 1, 1, GL_RGBA, GL_HALF_FLOAT, ptr(&px));
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    /* half-float texels: level 1 follows the 2x2 base level of 8-byte texels */
    assert_eq!(gl.ctx().objs().textures[name as usize].level_off[1], 32);
    assert_eq!(storage(&gl, name)[32..40], [0x00, 0x3C, 0x00, 0x38, 0x00, 0x00, 0x00, 0x3C]);
}

#[test]
fn tex_storage_r8_then_red_sub_image() {
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_R8, 2, 1);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    }
    tex_sub_image(0, 0, 0, 2, 1, GL_RED, &[7, 9]);
    assert_eq!(gl.error(), GL_NO_ERROR);
    if narrow_rg_here() {
        assert_eq!(storage(&gl, name)[..2], [7, 9]);
    } else {
        assert_eq!(storage(&gl, name)[..8], [7, 0, 0, 255, 9, 0, 0, 255]);
    }
}

#[test]
fn tex_storage_errors() {
    let gl = TestGl::new(4, 4);
    // SAFETY: plain GL calls.
    unsafe {
        /* Nothing bound is the default texture object (ES 3.0 3.8), and
         * 3.8.4 refuses immutable storage for it. This pinned the
         * opposite (accepted, and the default texture made immutable)
         * until 2026-09-24, which ended dEQP-GLES3 runs at
         * negative_api.texture.texstorage2d_invalid_binding.
         * Revert check: drop the name-0 check in glTexStorage2D/3D. */
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the default texture");
        assert!(!gl.ctx().objs().textures[MAX_TEXTURES].immutable);
        glTexStorage3D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the default 3D texture");
        let name = new_tex();
        glTexStorage2D(GL_TEXTURE_3D, 1, GL_RGBA8, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM);
        glTexStorage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "levels < 1");
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 0, 4);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "width < 1");
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 4, -1);
        assert_eq!(gl.error(), GL_INVALID_VALUE, "height < 1");
        /* known quirk (upstream): the unsized RGBA/RGB are accepted as
         * storage formats (they share the sized-format table) */
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA, 4, 4);
        assert_eq!(gl.error(), GL_NO_ERROR, "unsized RGBA accepted");
        glDeleteTextures(1, &name);
        let name = new_tex();
        /* upstream 6a1c6df: a depth texture is a sized format, stored in
         * the same RGBA8-sized memory (a render writes its depth through
         * the ISP's own buffer) */
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH_COMPONENT16, 4, 4);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert!(!gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
        let name = new_tex();
        /* (GL_RGB10_A2 was the example until es3_formats took it) */
        glTexStorage2D(GL_TEXTURE_2D, 1, 0x1234, 4, 4);
        assert_eq!(gl.error(), GL_INVALID_ENUM, "an internal format the table has not");
        assert!(gl.ctx().objs().textures[name as usize].mem.impl_.is_null());
    }
}

#[test]
fn tex_storage_out_of_memory() {
    let gl = TestGl::new(4, 4);
    new_tex();
    /* a pool with no room: one refused gpu_alloc alone is asked again after
     * the wait for held frees (`alloc_image_storage`) and given */
    gl.set_pool_budget(Some(0));
    // SAFETY: plain GL call.
    unsafe { glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 4, 4) };
    assert_eq!(gl.error(), GL_OUT_OF_MEMORY);
    assert_eq!(gl.live_allocs(), 1);
}

#[test]
fn tex_storage_makes_the_texture_immutable() {
    /* ES 3.0 3.8.4: TEXTURE_IMMUTABLE_FORMAT is set; glTexStorage2D and glTexImage2D then fail */
    let gl = TestGl::new(4, 4);
    let name = new_tex();
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 4, 4);
        glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, 8, 8);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    tex_image(0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
    assert_eq!(gl.error(), GL_INVALID_OPERATION);
    assert_eq!(gl.ctx().objs().textures[name as usize].width, 4);
}
